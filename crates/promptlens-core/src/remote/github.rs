//! Leitura de repositórios pela API REST do GitHub. Só faz GET.
//!
//! O repositório é tratado pelo id e o arquivo pelo caminho dentro de um commit fixo. O conteúdo sai do blob
//! achado na árvore, então um link simbólico não leva a um arquivo protegido.

use super::drive::{MAX_TEXT_BYTES, RemoteItem, RemoteText};
use super::http::{
    Body, ErrorMapper, INVALID_JSON, RemoteHttp, RemoteResult, TokenSource, api_url, header_number,
    retry_after, text_of,
};
use super::lock;
use super::models::{AccountRef, SourceRef, SourceState};
use crate::context::files;
use reqwest::header::{HeaderMap, LINK};
use reqwest::{Client, Url};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::OnceCell;

const PAGE_SIZE: &str = "50";
const JSON_MAX_BYTES: usize = 2 * 1024 * 1024;
const TREE_MAX_BYTES: usize = 8 * 1024 * 1024;
const JSON: &str = "application/vnd.github+json";
const RAW: &str = "application/vnd.github.raw+json";

/// Endereços oficiais. Só os testes trocam.
#[derive(Debug, Clone)]
pub(super) struct GitHubEndpoints {
    pub api: String,
    pub login: String,
}

impl Default for GitHubEndpoints {
    fn default() -> Self {
        Self {
            api: "https://api.github.com".into(),
            login: "https://github.com".into(),
        }
    }
}

/// Repositório ao alcance da conta. O `id` não muda quando ele é renomeado ou transferido.
#[derive(Clone, PartialEq, Eq)]
pub struct GitHubRepo {
    pub id: u64,
    pub full_name: String,
    pub default_branch: String,
    pub is_private: bool,
    pub language: Option<String>,
    pub can_read: bool,
}

impl fmt::Debug for GitHubRepo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitHubRepo")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Uma página de uma lista. `has_more` vem do cabeçalho `Link`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubPage<T> {
    pub items: Vec<T>,
    pub has_more: bool,
}

/// O que o app pode fazer com um item da pasta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHubEntryKind {
    Folder,
    File,
    /// Segredo, binário ou pasta gerada: aparece, mas não é lido.
    Protected,
    /// Link simbólico ou submódulo.
    Other,
}

/// Item de uma pasta em uma revisão.
#[derive(Clone, PartialEq, Eq)]
pub struct GitHubEntry {
    pub path: String,
    pub sha: String,
    pub kind: GitHubEntryKind,
    pub size: u64,
}

impl GitHubEntry {
    /// Nome sem as pastas.
    pub fn name(&self) -> &str {
        file_name(&self.path)
    }
}

impl fmt::Debug for GitHubEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitHubEntry")
            .field("kind", &self.kind)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// Uma pasta, um nível por vez.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubFolder {
    pub entries: Vec<GitHubEntry>,
    /// O GitHub cortou a lista: pode haver itens que não aparecem.
    pub truncated: bool,
}

pub(super) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// SHA-1 ou SHA-256 completo.
pub(super) fn is_sha(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Caminho relativo sem travessia.
fn is_safe_path(path: &str) -> bool {
    !path.contains(['\\', '\0'])
        && path
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | ".."))
}

/// Pastas geradas e arquivos que podem guardar segredos ou não são texto.
fn is_protected(path: &str, is_folder: bool) -> bool {
    const IGNORED_FOLDERS: [&str; 11] = [
        ".git",
        "node_modules",
        "build",
        "target",
        ".gradle",
        ".idea",
        ".cxx",
        "dist",
        "out",
        "__pycache__",
        ".venv",
    ];
    const BINARY: [&str; 2] = ["aar", "so"];
    if path
        .split('/')
        .any(|segment| IGNORED_FOLDERS.contains(&segment))
    {
        return true;
    }
    !is_folder
        && (files::is_sensitive(path)
            || files::is_agent_config(path)
            || files::is_personal_notes(path)
            || files::is_binary_path(path)
            || path
                .rsplit_once('.')
                .is_some_and(|(_, ext)| BINARY.iter().any(|known| ext.eq_ignore_ascii_case(known))))
}

/// Um arquivo que o app aceita vincular e ler.
pub(super) fn is_linkable_path(path: &str) -> bool {
    is_safe_path(path) && !is_protected(path, false)
}

type RepoCacheKey = (AccountRef, u64);
type TreeCacheKey = (AccountRef, u64, String, bool);
type RepoCell = Arc<OnceCell<RemoteResult<GitHubRepo>>>;
type TreeCell = Arc<OnceCell<RemoteResult<Arc<GitHubFolder>>>>;

/// Cache por lote de verificação: compartilha pedidos de repositório e árvore dentro de uma única
/// chamada de `ProjectSources::check` e é descartado ao final dela.
#[derive(Default)]
pub(super) struct GitHubBatchCache {
    repos: Mutex<HashMap<RepoCacheKey, RepoCell>>,
    trees: Mutex<HashMap<TreeCacheKey, TreeCell>>,
}

impl GitHubBatchCache {
    async fn repo<F, Fut>(
        &self,
        account: &AccountRef,
        repo_id: u64,
        fetch: F,
    ) -> RemoteResult<GitHubRepo>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = RemoteResult<GitHubRepo>>,
    {
        let cell = {
            let mut map = lock(&self.repos);
            map.entry((account.clone(), repo_id))
                .or_insert_with(|| Arc::new(OnceCell::new()))
                .clone()
        };
        cell.get_or_init(fetch).await.clone()
    }

    async fn tree<F, Fut>(
        &self,
        account: &AccountRef,
        repo_id: u64,
        treeish: &str,
        recursive: bool,
        fetch: F,
    ) -> RemoteResult<Arc<GitHubFolder>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = RemoteResult<Arc<GitHubFolder>>>,
    {
        let cell = {
            let mut map = lock(&self.trees);
            map.entry((account.clone(), repo_id, treeish.to_string(), recursive))
                .or_insert_with(|| Arc::new(OnceCell::new()))
                .clone()
        };
        cell.get_or_init(fetch).await.clone()
    }
}

#[derive(Clone)]
pub(super) struct GitHubClient {
    http: RemoteHttp,
    base: String,
    max_bytes: usize,
}

impl GitHubClient {
    pub fn new(client: Client, token: Arc<dyn TokenSource>, base: &str) -> Self {
        Self {
            http: RemoteHttp {
                client,
                token,
                accept: JSON,
                map_error: map_error as ErrorMapper,
            },
            base: base.to_string(),
            max_bytes: MAX_TEXT_BYTES,
        }
    }

    #[cfg(test)]
    pub fn with_max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    /// Conta do token: id, login e escopos informados.
    pub async fn user(&self) -> RemoteResult<super::vault::GitHubAccount> {
        let body = self
            .http
            .get(api_url(&self.base, ["user"])?, JSON_MAX_BYTES)
            .await?;
        let scopes = body
            .headers
            .get("x-oauth-scopes")
            .and_then(|scopes| scopes.to_str().ok())
            .unwrap_or_default()
            .split(',')
            .map(|scope| scope.trim().to_string())
            .filter(|scope| !scope.is_empty())
            .collect();
        let user = body.json()?;
        Ok(super::vault::GitHubAccount {
            id: user
                .get("id")
                .and_then(Value::as_u64)
                .ok_or(INVALID_JSON)?
                .to_string(),
            login: text_of(&user, "login").ok_or(INVALID_JSON)?,
            scopes,
        })
    }

    pub async fn repositories(&self, page: u32) -> RemoteResult<GitHubPage<GitHubRepo>> {
        let mut url = api_url(&self.base, ["user", "repos"])?;
        url.query_pairs_mut().append_pair("sort", "pushed");
        self.page(url, page, repo).await
    }

    pub async fn repository(&self, id: u64) -> RemoteResult<GitHubRepo> {
        let body = self
            .http
            .get(self.repo_url(id, [])?, JSON_MAX_BYTES)
            .await?;
        repo(&body.json()?).ok_or(INVALID_JSON)
    }

    pub async fn branches(&self, repo_id: u64, page: u32) -> RemoteResult<GitHubPage<String>> {
        let url = self.repo_url(repo_id, ["branches"])?;
        self.page(url, page, |item| text_of(item, "name")).await
    }

    /// Commit atual da branch. [`SourceState::Removed`] quando ela não existe mais.
    pub async fn head(&self, repo_id: u64, branch: &str) -> RemoteResult<String> {
        let segments = ["git", "ref", "heads"].into_iter().chain(branch.split('/'));
        let url = self.repo_url(repo_id, segments)?;
        let body = self.http.get(url, JSON_MAX_BYTES).await?.json()?;
        body.get("object")
            .and_then(|object| text_of(object, "sha"))
            .filter(|sha| is_sha(sha))
            .ok_or(INVALID_JSON)
    }

    /// Uma pasta da revisão. `treeish` é um commit ou uma árvore.
    pub async fn folder(
        &self,
        repo_id: u64,
        treeish: &str,
        parent: &str,
    ) -> RemoteResult<GitHubFolder> {
        self.tree(repo_id, treeish, parent, false).await
    }

    async fn tree(
        &self,
        repo_id: u64,
        treeish: &str,
        parent: &str,
        recursive: bool,
    ) -> RemoteResult<GitHubFolder> {
        if !is_sha(treeish) {
            return Err(SourceState::failed("invalid_sha"));
        }
        let mut url = self.repo_url(repo_id, ["git", "trees", treeish])?;
        if recursive {
            url.query_pairs_mut().append_pair("recursive", "1");
        }
        let body = self.http.get(url, TREE_MAX_BYTES).await?.json()?;
        let tree = body
            .get("tree")
            .and_then(Value::as_array)
            .ok_or(INVALID_JSON)?;
        let mut entries: Vec<GitHubEntry> =
            tree.iter().filter_map(|item| entry(item, parent)).collect();
        if !recursive {
            entries.sort_by_cached_key(|entry| {
                (
                    entry.kind != GitHubEntryKind::Folder,
                    entry.name().to_lowercase(),
                )
            });
        }
        Ok(GitHubFolder {
            entries,
            truncated: flag(&body, "truncated").unwrap_or(false),
        })
    }

    async fn repository_cached(
        &self,
        account: &AccountRef,
        id: u64,
        batch: Option<&GitHubBatchCache>,
    ) -> RemoteResult<GitHubRepo> {
        match batch {
            Some(cache) => cache.repo(account, id, || self.repository(id)).await,
            None => self.repository(id).await,
        }
    }

    async fn tree_cached(
        &self,
        account: Option<&AccountRef>,
        repo_id: u64,
        treeish: &str,
        recursive: bool,
        batch: Option<&GitHubBatchCache>,
    ) -> RemoteResult<Arc<GitHubFolder>> {
        match (batch, account) {
            (Some(cache), Some(account)) => {
                cache
                    .tree(account, repo_id, treeish, recursive, || async {
                        self.tree(repo_id, treeish, "", recursive)
                            .await
                            .map(Arc::new)
                    })
                    .await
            }
            _ => self
                .tree(repo_id, treeish, "", recursive)
                .await
                .map(Arc::new),
        }
    }

    /// Confirma o repositório e o arquivo na revisão aprovada: ver o repositório não prova acesso ao conteúdo.
    pub async fn item(
        &self,
        source: &SourceRef,
        batch: Option<&GitHubBatchCache>,
    ) -> RemoteResult<RemoteItem> {
        let (id, path) = target(source)?;
        let repo = self.repository_cached(&source.account, id, batch).await?;
        let content_id = if repo.can_read {
            Some(
                self.locate(Some(&source.account), id, path, &source.revision, batch)
                    .await?
                    .sha,
            )
        } else {
            None
        };
        Ok(RemoteItem {
            name: source.name.clone(),
            mime_type: source.mime_type.clone(),
            // A revisão é a que a pessoa aprovou, não a mais nova da branch.
            revision: source.revision.clone(),
            size: None,
            trashed: false,
            can_download: repo.can_read,
            container: Some(repo.full_name),
            content_id,
        })
    }

    pub async fn text(&self, source: &SourceRef, item: &RemoteItem) -> RemoteResult<RemoteText> {
        let (id, _) = target(source)?;
        match &item.content_id {
            Some(sha) => self.blob(id, sha).await,
            None => Err(INVALID_SOURCE),
        }
    }

    /// Texto de `path` em `commit`. Arquivo ausente nessa revisão é [`SourceState::Removed`].
    pub async fn file(&self, repo_id: u64, path: &str, commit: &str) -> RemoteResult<RemoteText> {
        let found = self.locate(None, repo_id, path, commit, None).await?;
        self.blob(repo_id, &found.sha).await
    }

    async fn locate(
        &self,
        account: Option<&AccountRef>,
        repo_id: u64,
        path: &str,
        commit: &str,
        batch: Option<&GitHubBatchCache>,
    ) -> RemoteResult<GitHubEntry> {
        if !is_safe_path(path) {
            return Err(SourceState::Unsupported);
        }
        match self
            .tree_cached(account, repo_id, commit, true, batch)
            .await
        {
            Ok(folder) => {
                if let Some(found) = folder.entries.iter().find(|entry| entry.path == path) {
                    if path
                        .rsplit_once('/')
                        .is_some_and(|(parent, _)| is_protected(parent, true))
                    {
                        return Err(SourceState::Removed);
                    }
                    return if found.kind == GitHubEntryKind::File {
                        Ok(found.clone())
                    } else {
                        Err(SourceState::Unsupported)
                    };
                }
                if !folder.truncated {
                    return Err(SourceState::Removed);
                }
            }
            Err(SourceState::TooLarge) => {}
            Err(state) => return Err(state),
        }
        self.locate_by_segments(account, repo_id, path, commit, batch)
            .await
    }

    async fn locate_by_segments(
        &self,
        account: Option<&AccountRef>,
        repo_id: u64,
        path: &str,
        commit: &str,
        batch: Option<&GitHubBatchCache>,
    ) -> RemoteResult<GitHubEntry> {
        let mut treeish = commit.to_string();
        let mut parent = String::new();
        let mut segments = path.split('/').peekable();
        while let Some(segment) = segments.next() {
            let folder = self
                .tree_cached(account, repo_id, &treeish, false, batch)
                .await?;
            let truncated = folder.truncated;
            let found = folder
                .entries
                .iter()
                .find(|entry| entry.name() == segment)
                .ok_or(if truncated {
                    SourceState::TooLarge
                } else {
                    SourceState::Removed
                })?;
            let full_path = if parent.is_empty() {
                found.path.clone()
            } else {
                format!("{parent}/{}", found.path)
            };
            let is_folder = found.kind == GitHubEntryKind::Folder;
            let kind = if is_protected(&full_path, is_folder) {
                GitHubEntryKind::Protected
            } else {
                found.kind
            };
            if segments.peek().is_none() {
                return if kind == GitHubEntryKind::File {
                    Ok(GitHubEntry {
                        path: full_path,
                        sha: found.sha.clone(),
                        kind,
                        size: found.size,
                    })
                } else {
                    Err(SourceState::Unsupported)
                };
            }
            if kind != GitHubEntryKind::Folder {
                return Err(SourceState::Removed);
            }
            (treeish, parent) = (found.sha.clone(), full_path);
        }
        Err(SourceState::Removed)
    }

    async fn blob(&self, repo_id: u64, sha: &str) -> RemoteResult<RemoteText> {
        let url = self.repo_url(repo_id, ["git", "blobs", sha])?;
        let body: Body = self.http.get_as(url, RAW, self.max_bytes).await?;
        if body.bytes.iter().take(8192).any(|byte| *byte == 0) {
            return Err(SourceState::Unsupported);
        }
        Ok(RemoteText {
            text: body.text(),
            truncated: body.truncated,
            first_sheet_only: false,
        })
    }

    fn repo_url<'a>(&self, id: u64, rest: impl IntoIterator<Item = &'a str>) -> RemoteResult<Url> {
        let base = api_url(&self.base, ["repositories", &id.to_string()])?;
        api_url(base.as_str(), rest)
    }

    async fn page<T>(
        &self,
        mut url: Url,
        page: u32,
        read: impl Fn(&Value) -> Option<T>,
    ) -> RemoteResult<GitHubPage<T>> {
        url.query_pairs_mut()
            .append_pair("per_page", PAGE_SIZE)
            .append_pair("page", &page.max(1).to_string());
        let body = self.http.get(url, JSON_MAX_BYTES).await?;
        let has_more = body.headers.get_all(LINK).iter().any(|link| {
            link.to_str()
                .is_ok_and(|link| link.contains("rel=\"next\""))
        });
        let items = body.json()?;
        let items = items.as_array().ok_or(INVALID_JSON)?;
        Ok(GitHubPage {
            items: items.iter().filter_map(read).collect(),
            has_more,
        })
    }
}

const INVALID_SOURCE: SourceState = SourceState::failed("invalid_source");

/// Repositório e caminho de um vínculo do GitHub.
pub(super) fn target(source: &SourceRef) -> RemoteResult<(u64, &str)> {
    let id = source.item_id.parse().map_err(|_| INVALID_SOURCE)?;
    Ok((id, source.path.as_deref().ok_or(INVALID_SOURCE)?))
}

fn flag(value: &Value, key: &str) -> Option<bool> {
    value.get(key)?.as_bool()
}

fn repo(value: &Value) -> Option<GitHubRepo> {
    Some(GitHubRepo {
        id: value.get("id")?.as_u64()?,
        full_name: text_of(value, "full_name")?,
        default_branch: text_of(value, "default_branch").unwrap_or_else(|| "main".to_string()),
        is_private: flag(value, "private").unwrap_or(false),
        language: text_of(value, "language"),
        can_read: value
            .get("permissions")
            .and_then(|permissions| flag(permissions, "pull"))
            .unwrap_or(true),
    })
}

fn entry(value: &Value, parent: &str) -> Option<GitHubEntry> {
    let name = text_of(value, "path")?;
    let sha = text_of(value, "sha").filter(|sha| is_sha(sha))?;
    let path = if parent.is_empty() {
        name
    } else {
        format!("{parent}/{name}")
    };
    let kind = value.get("type").and_then(Value::as_str);
    let is_folder = kind == Some("tree");
    let kind = if is_protected(&path, is_folder) {
        GitHubEntryKind::Protected
    } else if is_folder {
        GitHubEntryKind::Folder
    } else if kind == Some("blob") && value.get("mode").and_then(Value::as_str) != Some("120000") {
        GitHubEntryKind::File
    } else {
        // 120000 é link simbólico e "commit" é submódulo.
        GitHubEntryKind::Other
    };
    Some(GitHubEntry {
        path,
        sha,
        kind,
        size: value.get("size").and_then(Value::as_u64).unwrap_or(0),
    })
}

fn map_error(code: u16, headers: &HeaderMap, body: &[u8]) -> SourceState {
    let retry = retry_after(headers);
    let exhausted = header_number(headers, "x-ratelimit-remaining") == Some(0);
    let wait = retry.or_else(|| {
        let reset = header_number(headers, "x-ratelimit-reset").filter(|_| exhausted)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |now| now.as_secs());
        Some(reset.saturating_sub(now).max(1))
    });
    let limited = SourceState::RateLimited {
        retry_after_secs: wait,
    };
    match code {
        429 => limited,
        403 => {
            let message = serde_json::from_slice::<Value>(body)
                .ok()
                .and_then(|body| text_of(&body, "message"))
                .unwrap_or_default();
            if exhausted || retry.is_some() || message.to_lowercase().contains("rate limit") {
                limited
            } else {
                SourceState::NoAccess
            }
        }
        404 | 410 => SourceState::Removed,
        409 => SourceState::Failed {
            code: Some(409),
            reason: Some(SourceState::EMPTY_REPOSITORY),
        },
        _ => SourceState::Failed {
            code: Some(code),
            reason: None,
        },
    }
}
