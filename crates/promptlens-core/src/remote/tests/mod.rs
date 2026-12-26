//! Casos portados de `KT/sources` e do login do `GitHubFlowTest`, contra servidor local em 127.0.0.1.

mod clients;
mod drive_journey;
mod github_journey;
mod storage;

use super::device::Pace;
use super::github::GitHubEndpoints;
use super::http::BoxFuture;
use super::lock;
use super::oauth::GoogleEndpoints;
use super::sources::Environment;
use super::testing::{CountingRandom, MemoryVault, Request, Response, Server, XorCipher};
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const DOC: &str = "application/vnd.google-apps.document";
const C1: &str = "c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1";
const C2: &str = "c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2";
const C3: &str = "c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3";
const T1: &str = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1";
const B1: &str = "b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1";
const B2: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";
const B3: &str = "b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3";
const B4: &str = "b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4b4";

struct Doc {
    version: u32,
    text: String,
    mime: String,
}

fn doc(version: u32, text: &str) -> Doc {
    Doc {
        version,
        text: text.into(),
        mime: DOC.into(),
    }
}

/// Google de mentira, com permissão por token.
struct Google {
    docs: BTreeMap<String, Doc>,
    valid: BTreeSet<String>,
    user: String,
    issued: u32,
    /// Erro que a renovação devolve.
    renewal: Option<(u16, &'static str)>,
    /// A conexão cai sem resposta.
    cut: bool,
    scope: &'static str,
}

impl Google {
    fn new() -> Self {
        Self {
            docs: BTreeMap::from([(
                "docA".into(),
                doc(12, "Primeiro parágrafo.\n\nSegundo parágrafo."),
            )]),
            valid: BTreeSet::new(),
            user: "conta-1".into(),
            issued: 0,
            renewal: None,
            cut: false,
            scope: "https://www.googleapis.com/auth/drive.file",
        }
    }

    /// Revogado no site do Google.
    fn revoke(&mut self) {
        self.valid.clear();
        self.renewal = Some((400, "invalid_grant"));
    }

    fn answer(&mut self, request: &Request) -> Response {
        if request.path == "/token" {
            let code = request.body.contains("grant_type=authorization_code");
            if let (false, Some((status, error))) = (code, self.renewal) {
                return Response::status(status, format!(r#"{{"error":"{error}"}}"#));
            }
            if code {
                self.renewal = None;
            }
            self.issued += 1;
            let access = format!("SEGREDO-acesso-{}", self.issued);
            self.valid.insert(access.clone());
            let refresh = if code {
                r#""refresh_token":"SEGREDO-renovacao","#
            } else {
                ""
            };
            return Response::ok(format!(
                r#"{{"access_token":"{access}",{refresh}"expires_in":3600,"scope":"{}"}}"#,
                self.scope
            ));
        }
        if request.path == "/revoke" {
            self.revoke();
            return Response::ok("{}");
        }
        if self.cut {
            return Response::hang_up();
        }
        if !self.valid.contains(&request.bearer()) {
            return Response::status(401, "");
        }
        if request.path.ends_with("/about") {
            return Response::ok(format!(
                r#"{{"user":{{"permissionId":"{}","displayName":"Trabalho","emailAddress":"teste@example.com"}}}}"#,
                self.user
            ));
        }
        let rest = request.path.trim_start_matches("/drive/v3/files/");
        let id = rest.trim_end_matches("/export");
        let Some(doc) = self.docs.get(id) else {
            return Response::status(404, "");
        };
        if rest.ends_with("/export") || request.query.contains("alt=media") {
            return Response::ok(doc.text.clone());
        }
        Response::ok(format!(
            r#"{{"id":"{id}","name":"Doc {id}","mimeType":"{}","version":"{}","capabilities":{{"canDownload":true}}}}"#,
            doc.mime, doc.version
        ))
    }
}

/// Quem avisa da chegada e quem espera a liberação.
type Hold = (Sender<()>, Arc<Mutex<Receiver<()>>>);

/// GitHub de mentira: um repositório com branches, árvores e blobs, e uma conta por token.
struct Hub {
    users: BTreeMap<String, (u64, String)>,
    allowed_users: BTreeSet<u64>,
    heads: BTreeMap<String, String>,
    trees: BTreeMap<String, String>,
    recursive_trees: BTreeMap<String, String>,
    blobs: BTreeMap<String, String>,
    full_name: String,
    failure: Option<Response>,
    /// Respostas da espera do fluxo de dispositivo, na ordem.
    polls: Vec<Response>,
    /// Avisa que o download começou e espera a liberação.
    hold: Option<Hold>,
    /// Atraso simulado por requisição, aplicado fora do mutex para permitir concorrência real.
    delay: Option<Duration>,
}

impl Hub {
    fn new() -> Self {
        let owned = |pairs: &[(&str, String)]| {
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), value.clone()))
                .collect()
        };
        Self {
            users: BTreeMap::from([
                ("SEGREDO-equipe".into(), (7, "equipe-atlas".into())),
                ("SEGREDO-outra".into(), (8, "outra".into())),
            ]),
            allowed_users: BTreeSet::from([7]),
            heads: owned(&[("main", C1.into())]),
            trees: owned(&[
                (C1, tree(&[("README.md", B1), ("src", T1), (".env", B2)])),
                (T1, tree(&[("Main.kt", B2), ("logo.txt", B3)])),
            ]),
            recursive_trees: BTreeMap::new(),
            blobs: owned(&[
                (B1, "# Atlas\n\nLeia primeiro.".into()),
                (B2, "fun main() {}".into()),
                (B3, "a\0b".into()),
            ]),
            full_name: "atlas/mobile".into(),
            failure: None,
            polls: vec![Response::ok(r#"{"access_token":"SEGREDO-equipe"}"#)],
            hold: None,
            delay: None,
        }
    }

    fn expand_tree(&self, sha: &str) -> Option<String> {
        let raw = self.trees.get(sha)?;
        let Ok(root) = serde_json::from_str::<serde_json::Value>(raw) else {
            return Some(raw.clone());
        };
        if root
            .get("tree")
            .and_then(serde_json::Value::as_array)
            .is_none()
        {
            return Some(raw.clone());
        }
        let mut out = Vec::new();
        let mut truncated = false;
        self.collect_tree_entries(sha, "", &mut out, &mut truncated);
        Some(serde_json::json!({ "truncated": truncated, "tree": out }).to_string())
    }

    fn collect_tree_entries(
        &self,
        sha: &str,
        prefix: &str,
        out: &mut Vec<serde_json::Value>,
        truncated: &mut bool,
    ) {
        let Some(raw) = self.trees.get(sha) else {
            return;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
            return;
        };
        if value.get("truncated").and_then(serde_json::Value::as_bool) == Some(true) {
            *truncated = true;
        }
        let Some(entries) = value.get("tree").and_then(serde_json::Value::as_array) else {
            return;
        };
        for item in entries {
            let mut item = item.clone();
            let Some(name) = item
                .get("path")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            let full_path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let is_tree = item.get("type").and_then(serde_json::Value::as_str) == Some("tree");
            let child_sha = item
                .get("sha")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string);
            if let Some(obj) = item.as_object_mut() {
                obj.insert("path".into(), serde_json::Value::String(full_path.clone()));
            }
            out.push(item);
            if is_tree && let Some(child_sha) = child_sha {
                self.collect_tree_entries(&child_sha, &full_path, out, truncated);
            }
        }
    }

    fn answer(&mut self, request: &Request) -> Response {
        let path = request.path.as_str();
        if path == "/login/device/code" {
            return Response::ok(
                r#"{"device_code":"SEGREDO-dispositivo","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}"#,
            );
        }
        if path == "/login/oauth/access_token" {
            return self.polls.remove(0);
        }
        let Some((id, login)) = self.users.get(&request.bearer()) else {
            return Response::status(401, "");
        };
        if let Some(failure) = &self.failure {
            return failure.clone();
        }
        if path == "/user" {
            return Response::ok(format!(r#"{{"id":{id},"login":"{login}"}}"#))
                .header("X-OAuth-Scopes", "repo, read:user");
        }
        if path == "/user/repos" {
            return if request.query.contains("page=1") {
                Response::ok(format!("[{}]", repo(42, &self.full_name)))
                    .header("Link", "<http://127.0.0.1/x?page=2>; rel=\"next\"")
            } else {
                Response::ok(format!("[{}]", repo(43, "atlas/api")))
            };
        }
        let missing = || Response::status(404, "");
        if !self.allowed_users.contains(id) {
            return missing();
        }
        let Some(rest) = path.strip_prefix("/repositories/42") else {
            return missing();
        };
        let found = |map: &BTreeMap<String, String>, prefix: &str| {
            rest.strip_prefix(prefix)
                .and_then(|key| map.get(key).cloned())
        };
        let recursive = request.query.split('&').any(|pair| pair == "recursive=1");
        let body = if rest.is_empty() {
            Some(repo(42, &self.full_name))
        } else if rest == "/branches" {
            let names: Vec<String> = self
                .heads
                .keys()
                .map(|name| format!(r#"{{"name":"{name}"}}"#))
                .collect();
            Some(format!("[{}]", names.join(",")))
        } else {
            found(&self.heads, "/git/ref/heads/")
                .map(|sha| format!(r#"{{"object":{{"sha":"{sha}"}}}}"#))
                .or_else(|| {
                    rest.strip_prefix("/git/trees/").and_then(|sha| {
                        if recursive {
                            self.recursive_trees
                                .get(sha)
                                .cloned()
                                .or_else(|| self.expand_tree(sha))
                        } else {
                            self.trees.get(sha).cloned()
                        }
                    })
                })
                .or_else(|| found(&self.blobs, "/git/blobs/"))
        };
        body.map_or_else(missing, Response::ok)
    }
}

fn repo(id: u64, name: &str) -> String {
    format!(
        r#"{{"id":{id},"full_name":"{name}","default_branch":"main","private":true,"language":"Kotlin","permissions":{{"pull":true}}}}"#
    )
}

fn tree(items: &[(&str, &str)]) -> String {
    let items: Vec<String> = items
        .iter()
        .map(|(name, sha)| {
            let (mode, kind) = if *sha == T1 {
                ("040000", "tree")
            } else {
                ("100644", "blob")
            };
            format!(
                r#"{{"path":"{name}","mode":"{mode}","type":"{kind}","sha":"{sha}","size":10}}"#
            )
        })
        .collect();
    format!(r#"{{"truncated":false,"tree":[{}]}}"#, items.join(","))
}

/// Laboratório: origens locais e, em disco e no cofre, o que sobrevive ao reinício.
struct Lab {
    dir: tempfile::TempDir,
    google: Arc<Mutex<Google>>,
    hub: Arc<Mutex<Hub>>,
    server: Server,
    vault: Arc<MemoryVault>,
    blocked: Arc<Mutex<Vec<String>>>,
    config: RemoteConfig,
    waits: Arc<Mutex<Vec<u64>>>,
    consent_timeout: Duration,
}

impl Lab {
    fn new() -> Self {
        let google = Arc::new(Mutex::new(Google::new()));
        let hub = Arc::new(Mutex::new(Hub::new()));
        let (drive, github) = (google.clone(), hub.clone());
        let server = Server::start(move |request| {
            if request.path.starts_with("/drive/")
                || matches!(request.path.as_str(), "/token" | "/revoke")
            {
                return lock(&drive).answer(request);
            }
            let (answer, hold, delay) = {
                let mut hub = lock(&github);
                (hub.answer(request), hub.hold.clone(), hub.delay)
            };
            if let Some(delay) = delay {
                std::thread::sleep(delay);
            }
            if let Some((reached, release)) = hold
                && (request.path.contains("/git/blobs/") || request.path.ends_with("access_token"))
            {
                let _ = reached.send(());
                let _ = lock(&release).recv_timeout(Duration::from_secs(10));
            }
            answer
        });
        Self {
            dir: tempfile::tempdir().unwrap(),
            google,
            hub,
            server,
            vault: Arc::default(),
            blocked: Arc::default(),
            config: RemoteConfig {
                google_client_id: "cliente.apps.googleusercontent.com".into(),
                google_client_secret: None,
                github_client_id: "Iv1.teste".into(),
            },
            waits: Arc::default(),
            consent_timeout: Duration::from_secs(20),
        }
    }

    /// Uma instância nova sobre os mesmos arquivos e cofre equivale a reabrir o aplicativo.
    fn open(&self) -> ProjectSources {
        let base = self.server.base();
        let blocked = self.blocked.clone();
        let waits = self.waits.clone();
        let elapsed = self.waits.clone();
        let env = Environment {
            google: GoogleEndpoints {
                authorize: format!("{base}/auth"),
                token: format!("{base}/token"),
                revoke: format!("{base}/revoke"),
                drive: format!("{base}/drive/v3"),
            },
            github: GitHubEndpoints {
                api: base.clone(),
                login: base,
            },
            pace: Pace {
                elapsed: Arc::new(move || Duration::from_secs(lock(&elapsed).iter().sum())),
                sleep: Arc::new(move |wait| -> BoxFuture<'static, ()> {
                    lock(&waits).push(wait.as_secs());
                    Box::pin(std::future::ready(()))
                }),
            },
            consent_timeout: self.consent_timeout,
            ..Environment::default()
        };
        let deps = RemoteDeps {
            data_dir: self.dir.path().to_path_buf(),
            vault: self.vault.clone(),
            cipher: Arc::new(XorCipher),
            random: Arc::new(CountingRandom::default()),
            on_blocked: Arc::new(move |ids| lock(&blocked).extend(ids.iter().cloned())),
        };
        ProjectSources::open_in(self.config.clone(), deps, env).unwrap()
    }

    fn blocked(&self) -> BTreeSet<String> {
        lock(&self.blocked).iter().cloned().collect()
    }

    fn copies(&self) -> usize {
        files(&self.dir.path().join("cache")).len()
    }

    fn paths(&self) -> Vec<String> {
        lock(&self.server.requests)
            .iter()
            .map(|request| format!("{} {}", request.method, request.path))
            .collect()
    }
}

fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .flat_map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                files(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

fn page() -> ReturnPage {
    ReturnPage {
        accepted: "pode voltar".into(),
        refused: "recusado".into(),
    }
}

/// GET cru, como o navegador faria. Nulo quando a porta não responde.
fn visit(redirect: &str, target: &str) -> Option<String> {
    let mut stream = TcpStream::connect(redirect.trim_start_matches("http://")).ok()?;
    stream
        .write_all(format!("GET {target} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes())
        .ok()?;
    let mut out = String::new();
    stream.read_to_string(&mut out).ok()?;
    Some(out).filter(|out| !out.is_empty())
}

/// Campo do endereço aberto no navegador.
fn field(url: &str, name: &str) -> Option<String> {
    reqwest::Url::parse(url)
        .unwrap()
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

/// Navegador que autoriza e escolhe `picked`. Os endereços abertos ficam em `opened`.
fn consent(
    picked: &str,
    opened: &Arc<Mutex<Vec<String>>>,
) -> impl FnOnce(&str) -> bool + Send + 'static {
    let (picked, opened) = (picked.to_string(), opened.clone());
    move |url| {
        lock(&opened).push(url.to_string());
        let (redirect, state) = (
            field(url, "redirect_uri").unwrap(),
            field(url, "state").unwrap(),
        );
        std::thread::spawn(move || {
            visit(
                &redirect,
                &format!("/?state={state}&code=SEGREDO-codigo&picked_file_ids={picked}&scope=x"),
            )
        });
        true
    }
}

fn attachment(source: &SourceRef, stale_accepted: bool) -> Vec<String> {
    vec![
        SourceAttachmentId {
            source_id: source.id.clone(),
            stale_accepted,
            nonce: "n".into(),
        }
        .encode(),
        "anexo-comum".into(),
    ]
}
