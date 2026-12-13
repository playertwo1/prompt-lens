//! Sync multi-máquina por um arquivo JSON compartilhado (OneDrive, pasta de rede, pendrive...) e
//! Export/Import manual (P4.4, D13).
//!
//! - Sincroniza **regras**, **estruturas** personalizadas e **Quick Prompts/pastas** (P5.1). Perfis, configurações, histórico e
//!   anexos ficam de fora: são da máquina.
//! - **Nenhuma chave de API sai daqui.** Chaves vivem só no Credential Manager; além disso, todo
//!   item cujo conteúdo pareça um segredo (`redact_secrets_counted`) é excluído, tanto ao gravar o
//!   arquivo quanto ao importar um arquivo de terceiros, e o arquivo final é conferido de novo.
//! - Resolução por `updatedAt`: vence o item mais novo (empate: o local). As alterações locais são
//!   detectadas por hash do conteúdo (`sync-meta.json`), então nenhum ponto de gravação precisa
//!   conhecer o sync; exclusões viram *tombstones* para não ressuscitarem na outra máquina.

use super::{Result, Storage, StorageError, now_ms, read_json_optional, write_json_atomic};
use crate::context::secrets::redact_secrets_counted;
use crate::quick::{QuickFolder, QuickLibrary, QuickPrompt};
use crate::rules::{Rule, Structure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub const SYNC_VERSION: u32 = 1;
const META_FILE: &str = "sync-meta.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncEntry<T> {
    pub id: String,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default = "none")]
    pub value: Option<T>,
}

fn none<T>() -> Option<T> {
    None
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncFile {
    pub version: u32,
    pub exported_at: i64,
    #[serde(default)]
    pub rules: Vec<SyncEntry<Rule>>,
    #[serde(default)]
    pub structures: Vec<SyncEntry<Structure>>,
    #[serde(default)]
    pub quick_folders: Vec<SyncEntry<QuickFolder>>,
    #[serde(default)]
    pub quick_prompts: Vec<SyncEntry<QuickPrompt>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    hash: String,
    updated_at: i64,
    deleted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct SyncMeta {
    #[serde(default)]
    rules: BTreeMap<String, Stamp>,
    #[serde(default)]
    structures: BTreeMap<String, Stamp>,
    #[serde(default)]
    quick_folders: BTreeMap<String, Stamp>,
    #[serde(default)]
    quick_prompts: BTreeMap<String, Stamp>,
}

/// O que um sync fez, para a UI mostrar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Itens que vieram do arquivo (novos, alterados ou excluídos lá).
    pub pulled: usize,
    /// Itens locais novos ou mais recentes gravados no arquivo.
    pub pushed: usize,
    /// Itens descartados por parecerem conter uma chave/segredo.
    pub skipped_secrets: usize,
}

fn fnv(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn json_of<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn has_secret<T: Serialize>(value: &T) -> bool {
    redact_secrets_counted(&json_of(value)).1 > 0
}

/// Resultado do merge de uma coleção.
struct Merged<T> {
    items: Vec<T>,
    entries: Vec<SyncEntry<T>>,
    pulled: usize,
    pushed: usize,
    skipped: usize,
}

fn merge<T>(
    local: Vec<T>,
    id_of: impl Fn(&T) -> String,
    meta: &mut BTreeMap<String, Stamp>,
    remote: Vec<SyncEntry<T>>,
    now: i64,
) -> Merged<T>
where
    T: Clone + Serialize,
{
    let mut skipped = 0;
    // 1. Estado local: atualiza os carimbos (alterado => agora; sumiu => tombstone).
    let mut order: Vec<String> = Vec::new();
    let mut local_map: HashMap<String, SyncEntry<T>> = HashMap::new();
    for item in local {
        let id = id_of(&item);
        let hash = fnv(&json_of(&item));
        let stamp = match meta.get(&id) {
            Some(s) if s.hash == hash && !s.deleted => s.clone(),
            _ => Stamp {
                hash,
                updated_at: now,
                deleted: false,
            },
        };
        meta.insert(id.clone(), stamp.clone());
        order.push(id.clone());
        local_map.insert(
            id.clone(),
            SyncEntry {
                id,
                updated_at: stamp.updated_at,
                deleted: false,
                value: Some(item),
            },
        );
    }
    for (id, stamp) in meta.iter_mut() {
        if local_map.contains_key(id) {
            continue;
        }
        if !stamp.deleted {
            *stamp = Stamp {
                hash: String::new(),
                updated_at: now,
                deleted: true,
            };
        }
        local_map.insert(
            id.clone(),
            SyncEntry {
                id: id.clone(),
                updated_at: stamp.updated_at,
                deleted: true,
                value: None,
            },
        );
    }

    // 2. Remoto: vence o mais novo; segredos nunca entram.
    let mut pulled = 0;
    let mut remote_ids: HashMap<String, i64> = HashMap::new();
    for entry in remote {
        if entry.value.as_ref().is_some_and(has_secret) {
            skipped += 1;
            continue;
        }
        remote_ids.insert(entry.id.clone(), entry.updated_at);
        let take = match local_map.get(&entry.id) {
            None => true,
            Some(mine) => entry.updated_at > mine.updated_at,
        };
        if !take {
            continue;
        }
        let entry = if entry.deleted {
            SyncEntry {
                value: None,
                ..entry
            }
        } else {
            entry
        };
        if entry.deleted == local_map.get(&entry.id).is_some_and(|m| m.deleted)
            && entry.value.as_ref().map(json_of)
                == local_map
                    .get(&entry.id)
                    .and_then(|m| m.value.as_ref().map(json_of))
        {
            // Mesmo conteúdo, só o carimbo mudou: adota o carimbo sem contar como mudança.
        } else {
            pulled += 1;
        }
        if !order.contains(&entry.id) {
            order.push(entry.id.clone());
        }
        local_map.insert(entry.id.clone(), entry);
    }

    // 3. Monta o resultado na ordem local (novos do arquivo no fim).
    let mut order_seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    let mut entries = Vec::new();
    let mut pushed = 0;
    let mut ids: Vec<String> = order
        .into_iter()
        .filter(|id| order_seen.insert(id.clone()))
        .collect();
    for id in local_map.keys() {
        if order_seen.insert(id.clone()) {
            ids.push(id.clone());
        }
    }
    for id in ids {
        let Some(entry) = local_map.remove(&id) else {
            continue;
        };
        let leaky = entry.value.as_ref().is_some_and(has_secret);
        if leaky {
            // Fica na máquina de origem, mas nunca vai para o arquivo compartilhado.
            skipped += 1;
        }
        meta.insert(
            id.clone(),
            Stamp {
                hash: entry
                    .value
                    .as_ref()
                    .map(|v| fnv(&json_of(v)))
                    .unwrap_or_default(),
                updated_at: entry.updated_at,
                deleted: entry.deleted,
            },
        );
        if let Some(v) = &entry.value {
            items.push(v.clone());
        }
        if leaky {
            continue;
        }
        if remote_ids.get(&id).is_none_or(|r| *r < entry.updated_at) {
            pushed += 1;
        }
        entries.push(entry);
    }
    Merged {
        items,
        entries,
        pulled,
        pushed,
        skipped,
    }
}

fn read_sync_file(path: &Path) -> Result<Option<SyncFile>> {
    let Some(file) = read_json_optional::<SyncFile>(path)? else {
        return Ok(None);
    };
    if file.version > SYNC_VERSION {
        return Err(StorageError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("arquivo de sync de uma versão mais nova ({})", file.version),
        )));
    }
    Ok(Some(file))
}

fn write_sync_file(path: &Path, file: &SyncFile) -> Result<()> {
    // Cinto e suspensório: o arquivo compartilhado jamais carrega um segredo.
    write_json_atomic(path, file, Some("arquivo de sync"))
}

struct PreparedSync {
    rules: Vec<Rule>,
    structures: Vec<Structure>,
    quick: QuickLibrary,
    meta: SyncMeta,
    file: SyncFile,
    report: SyncReport,
}

impl Storage {
    fn sync_meta(&self) -> SyncMeta {
        self.load_json::<SyncMeta>(META_FILE).unwrap_or_default()
    }

    /// Mescla `remote` com o estado local apenas em memória (sem gravar nada em disco).
    fn prepare_merge(&self, remote: Option<SyncFile>, now: i64) -> Result<PreparedSync> {
        let mut meta = self.sync_meta();
        let remote = remote.unwrap_or(SyncFile {
            version: SYNC_VERSION,
            exported_at: now,
            rules: Vec::new(),
            structures: Vec::new(),
            quick_folders: Vec::new(),
            quick_prompts: Vec::new(),
        });
        let rules = merge(
            self.rules_unlocked()?,
            |r| r.id.clone(),
            &mut meta.rules,
            remote.rules,
            now,
        );
        let structures = merge(
            self.structures_unlocked()?,
            |s| s.id.clone(),
            &mut meta.structures,
            remote.structures,
            now,
        );
        let quick = self.quick_unlocked()?;
        let folders = merge(
            quick.folders,
            |f| f.id.clone(),
            &mut meta.quick_folders,
            remote.quick_folders,
            now,
        );
        let prompts = merge(
            quick.prompts,
            |p| p.id.clone(),
            &mut meta.quick_prompts,
            remote.quick_prompts,
            now,
        );
        let report = SyncReport {
            pulled: rules.pulled + structures.pulled + folders.pulled + prompts.pulled,
            pushed: rules.pushed + structures.pushed + folders.pushed + prompts.pushed,
            skipped_secrets: rules.skipped + structures.skipped + folders.skipped + prompts.skipped,
        };
        let file = SyncFile {
            version: SYNC_VERSION,
            exported_at: now,
            rules: rules.entries,
            structures: structures.entries,
            quick_folders: folders.entries,
            quick_prompts: prompts.entries,
        };
        Ok(PreparedSync {
            rules: rules.items,
            structures: structures.items,
            quick: QuickLibrary {
                folders: folders.items,
                prompts: prompts.items,
            },
            meta,
            file,
            report,
        })
    }

    /// Persiste no disco local o resultado de um merge já preparado.
    fn commit_merge(&self, prepared: &PreparedSync) -> Result<()> {
        self.save_rules_unlocked(prepared.rules.clone())?;
        self.save_structures_unlocked(prepared.structures.clone())?;
        self.save_quick_unlocked(prepared.quick.clone())?;
        self.save_json(META_FILE, &prepared.meta, false)?;
        Ok(())
    }

    /// Sync completo: puxa o que for mais novo no arquivo e grava o resultado de volta.
    pub fn sync_with_file(&self, path: &Path) -> Result<SyncReport> {
        self.sync_with_file_at(path, now_ms())
    }

    pub fn sync_with_file_at(&self, path: &Path, now: i64) -> Result<SyncReport> {
        let _guard = self.lock_json();
        let remote = read_sync_file(path)?;
        let prepared = self.prepare_merge(remote, now)?;
        write_sync_file(path, &prepared.file)?;
        self.commit_merge(&prepared)?;
        Ok(prepared.report)
    }

    /// Export manual: grava só o estado local no destino (nada é puxado de lá).
    pub fn export_json(&self, path: &Path) -> Result<SyncReport> {
        let _guard = self.lock_json();
        let prepared = self.prepare_merge(None, now_ms())?;
        write_sync_file(path, &prepared.file)?;
        self.commit_merge(&prepared)?;
        Ok(prepared.report)
    }

    /// Import manual: traz os itens mais novos do arquivo, sem alterá-lo.
    pub fn import_json(&self, path: &Path) -> Result<SyncReport> {
        self.import_json_at(path, now_ms())
    }

    pub fn import_json_at(&self, path: &Path, now: i64) -> Result<SyncReport> {
        let _guard = self.lock_json();
        let remote = read_sync_file(path)?.ok_or(StorageError::NotFound)?;
        let prepared = self.prepare_merge(Some(remote), now)?;
        self.commit_merge(&prepared)?;
        Ok(prepared.report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::Profile;

    const KEY: &str = concat!("sk", "-proj-", "abcdefghijklmnopqrstuvwxyz0123456789ABCD");

    fn store() -> (tempfile::TempDir, Storage) {
        let dir = tempfile::tempdir().unwrap();
        let s = Storage::open(dir.path().join("data")).unwrap();
        (dir, s)
    }

    fn rule(id: &str, text: &str) -> Rule {
        Rule {
            id: id.into(),
            text: text.into(),
            scope: String::new(),
            enabled: true,
        }
    }

    #[test]
    fn test_key_is_really_detected_as_a_secret() {
        assert!(
            redact_secrets_counted(KEY).1 > 0,
            "o padrão do teste precisa ser reconhecido"
        );
    }

    #[test]
    fn two_machines_converge_with_newest_wins_and_deletions() {
        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("shared").join("sync.json");

        a.save_rules(vec![rule("1", "usar pnpm"), rule("2", "sem emojis")])
            .unwrap();
        a.sync_with_file_at(&file, 1_000).unwrap();
        let report = b.sync_with_file_at(&file, 2_000).unwrap();
        assert_eq!(report.pulled, 2);
        assert_eq!(b.rules().unwrap().len(), 2);

        // B edita a regra 1 e apaga a 2; A, mais velha, edita a 1 antes.
        a.save_rules(vec![rule("1", "usar npm"), rule("2", "sem emojis")])
            .unwrap();
        a.sync_with_file_at(&file, 3_000).unwrap();
        b.save_rules(vec![rule("1", "usar yarn")]).unwrap();
        b.sync_with_file_at(&file, 4_000).unwrap();
        a.sync_with_file_at(&file, 5_000).unwrap();

        let on_a = a.rules().unwrap();
        assert_eq!(
            on_a,
            vec![rule("1", "usar yarn")],
            "B (mais novo) vence e a exclusão se propaga"
        );
        assert_eq!(b.rules().unwrap(), on_a);
    }

    #[test]
    fn tie_keeps_the_local_item() {
        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("sync.json");
        a.save_rules(vec![rule("1", "A")]).unwrap();
        b.save_rules(vec![rule("1", "B")]).unwrap();
        a.sync_with_file_at(&file, 10).unwrap();
        b.sync_with_file_at(&file, 10).unwrap();
        assert_eq!(b.rules().unwrap()[0].text, "B");
    }

    #[test]
    fn export_then_import_moves_rules_and_structures_between_machines() {
        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("export.json");
        a.save_rules(vec![rule("1", "regra")]).unwrap();
        a.save_structures(vec![Structure {
            id: "mine".into(),
            label: "Mine".into(),
            sections: vec!["A".into()],
        }])
        .unwrap();
        a.export_json(&file).unwrap();
        let report = b.import_json(&file).unwrap();
        assert_eq!(report.pulled, 2);
        assert_eq!(b.rules().unwrap().len(), 1);
        assert_eq!(b.structures().unwrap()[0].id, "mine");
        assert!(matches!(
            b.import_json(&dir.path().join("missing.json")),
            Err(StorageError::NotFound)
        ));
    }

    #[test]
    fn api_keys_never_reach_the_shared_file() {
        let (dir, a) = store();
        let file = dir.path().join("sync.json");
        // Um perfil (que nunca é sincronizado) e uma regra "suja" com uma chave colada por engano.
        a.save_profiles(vec![Profile::from_preset("p1", "openai")])
            .unwrap();
        a.save_rules(vec![
            rule("ok", "usar pnpm"),
            rule("leak", &format!("minha chave é {KEY}")),
        ])
        .unwrap();
        a.save_structures(vec![Structure {
            id: "s".into(),
            label: format!("x {KEY}"),
            sections: vec!["A".into()],
        }])
        .unwrap();

        let report = a.sync_with_file_at(&file, 1).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            !text.contains("sk-proj"),
            "a chave vazou para o arquivo: {text}"
        );
        assert!(!text.contains("profiles") && !text.contains("openai"));
        assert!(text.contains("usar pnpm"));
        assert_eq!(report.skipped_secrets, 2);
        assert!(
            a.rules().unwrap().iter().any(|r| r.id == "leak"),
            "o item sujo continua só na máquina local"
        );

        // E um arquivo de terceiros com chave não é importado.
        let hostile = SyncFile {
            version: 1,
            exported_at: 1,
            rules: vec![SyncEntry {
                id: "evil".into(),
                updated_at: 99,
                deleted: false,
                value: Some(rule("evil", KEY)),
            }],
            structures: vec![],
            quick_folders: vec![],
            quick_prompts: vec![],
        };
        let hostile_path = dir.path().join("hostile.json");
        std::fs::write(&hostile_path, serde_json::to_string(&hostile).unwrap()).unwrap();
        let report = a.import_json_at(&hostile_path, 100).unwrap();
        assert_eq!(
            report.skipped_secrets, 3,
            "2 itens locais sujos + 1 hostil do arquivo"
        );
        assert!(a.rules().unwrap().iter().all(|r| r.id != "evil"));
    }

    #[test]
    fn quick_prompts_and_folders_sync_between_machines_without_api_keys() {
        use crate::quick::{QuickFolder, QuickPrompt, QuickScope};
        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("sync.json");

        let mut ok = QuickPrompt::new("ok", "Review", "Revise {{branch}}", 1);
        ok.pin_slot = Some(5);
        ok.confirm_2_clicks = true;
        ok.scope = QuickScope::project("c:/app");
        ok.folder_id = Some("f".into());
        let leak = QuickPrompt::new("leak", "Chave", format!("use {KEY}"), 1);
        a.save_quick(QuickLibrary {
            folders: vec![QuickFolder::new("f", "Git", 1)],
            prompts: vec![ok.clone(), leak],
        })
        .unwrap();
        a.save_profiles(vec![Profile::from_preset("p1", "openai")])
            .unwrap();

        let report = a.sync_with_file_at(&file, 1_000).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            !text.contains("sk-proj") && !text.contains("profiles"),
            "vazou: {text}"
        );
        assert!(
            text.contains("Revise {{branch}}")
                && text.contains("quickPrompts")
                && text.contains("quickFolders")
        );
        assert_eq!(report.skipped_secrets, 1);
        assert!(
            a.quick_prompts().unwrap().iter().any(|p| p.id == "leak"),
            "o sujo continua só local"
        );

        let pulled = b.sync_with_file_at(&file, 2_000).unwrap();
        assert_eq!(pulled.pulled, 2, "1 pasta + 1 snippet");
        let lib = b.quick().unwrap();
        assert_eq!(lib.prompts.len(), 1);
        assert_eq!(
            (lib.prompts[0].pin_slot, lib.prompts[0].confirm_2_clicks),
            (Some(5), true)
        );
        assert_eq!(lib.folders[0].name, "Git");

        // B desafixa o slot e apaga a pasta; A recebe as duas coisas.
        let mut edited = lib.prompts[0].clone();
        edited.pin_slot = None;
        edited.folder_id = None;
        b.save_quick(QuickLibrary {
            folders: vec![],
            prompts: vec![edited],
        })
        .unwrap();
        b.sync_with_file_at(&file, 3_000).unwrap();
        a.sync_with_file_at(&file, 4_000).unwrap();
        let on_a = a.quick().unwrap();
        assert!(on_a.folders.is_empty());
        assert_eq!(
            on_a.prompts.iter().find(|p| p.id == "ok").unwrap().pin_slot,
            None
        );

        // Arquivo de terceiros com chave num snippet não entra.
        let hostile = SyncFile {
            version: 1,
            exported_at: 1,
            rules: vec![],
            structures: vec![],
            quick_folders: vec![],
            quick_prompts: vec![SyncEntry {
                id: "evil".into(),
                updated_at: 99,
                deleted: false,
                value: Some(QuickPrompt::new("evil", "x", KEY, 1)),
            }],
        };
        let hp = dir.path().join("hostile.json");
        std::fs::write(&hp, serde_json::to_string(&hostile).unwrap()).unwrap();
        a.import_json_at(&hp, 100).unwrap();
        assert!(a.quick_prompts().unwrap().iter().all(|p| p.id != "evil"));
    }

    #[test]
    fn old_sync_files_without_quick_sections_still_load() {
        let (dir, a) = store();
        let file = dir.path().join("old.json");
        std::fs::write(
            &file,
            r#"{"version":1,"exportedAt":0,"rules":[],"structures":[]}"#,
        )
        .unwrap();
        assert!(a.sync_with_file_at(&file, 1).is_ok());
    }

    #[test]
    fn rejects_files_from_a_newer_format() {
        let (dir, a) = store();
        let file = dir.path().join("sync.json");
        std::fs::write(&file, r#"{"version":99,"exportedAt":0}"#).unwrap();
        assert!(a.sync_with_file(&file).is_err());
    }

    #[test]
    fn failed_remote_write_leaves_local_files_untouched() {
        let (dir, a) = store();
        a.save_rules(vec![rule("local", "keep me")]).unwrap();
        let rules_before = std::fs::read_to_string(a.dir().join("rules.json")).unwrap();
        assert!(!a.dir().join(META_FILE).exists());

        // Create a remote file in a read-only directory so reading succeeds but writing .tmp fails
        let ro_dir = dir.path().join("readonly");
        std::fs::create_dir_all(&ro_dir).unwrap();
        let remote_file = ro_dir.join("sync.json");
        let remote = SyncFile {
            version: SYNC_VERSION,
            exported_at: 5_000,
            rules: vec![SyncEntry {
                id: "remote".into(),
                updated_at: 5_000,
                deleted: false,
                value: Some(rule("remote", "from remote")),
            }],
            structures: vec![],
            quick_folders: vec![],
            quick_prompts: vec![],
        };
        std::fs::write(&remote_file, serde_json::to_string(&remote).unwrap()).unwrap();

        // Make the remote write fail while still allowing read_sync_file to succeed:
        // - on Unix, a read-only parent directory prevents creating the unique temp file;
        // - on Windows, a read-only target file prevents renaming over it.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&ro_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        }
        #[cfg(windows)]
        {
            let mut perms = std::fs::metadata(&remote_file).unwrap().permissions();
            perms.set_readonly(true);
            std::fs::set_permissions(&remote_file, perms).unwrap();
        }

        let err = a.sync_with_file_at(&remote_file, 6_000);

        // Restore writable permissions so TempDir cleanup always succeeds.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&ro_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(windows)]
        {
            let mut perms = std::fs::metadata(&remote_file).unwrap().permissions();
            perms.set_readonly(false);
            std::fs::set_permissions(&remote_file, perms).unwrap();
        }

        assert!(err.is_err(), "remote write should fail");

        // Local files and sync-meta.json must remain untouched, and no .tmp files left behind.
        assert_eq!(
            std::fs::read_to_string(a.dir().join("rules.json")).unwrap(),
            rules_before
        );
        assert!(
            !a.dir().join(META_FILE).exists(),
            "sync-meta.json must not be created on remote failure"
        );
        let leftovers: Vec<String> = std::fs::read_dir(&ro_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
    }

    #[test]
    fn concurrent_sync_with_file_succeeds_without_errors_or_tmp_leftovers() {
        use std::sync::{Arc, Barrier};

        let (dir, storage) = store();
        let storage = Arc::new(storage);
        let shared_dir = dir.path().join("shared");
        std::fs::create_dir_all(&shared_dir).unwrap();
        let sync_file = Arc::new(shared_dir.join("sync.json"));

        let threads = 6usize;
        let barrier = Arc::new(Barrier::new(threads));

        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let storage = Arc::clone(&storage);
                let sync_file = Arc::clone(&sync_file);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    for i in 0..8 {
                        storage
                            .add_rule(&format!("sync-rule-{t}-{i}"), None)
                            .unwrap();
                        storage.sync_with_file(&sync_file).unwrap();
                    }
                })
            })
            .collect();

        for h in handles {
            h.join().unwrap();
        }

        assert_eq!(storage.rules().unwrap().len(), threads * 8);
        let parsed = read_sync_file(&sync_file)
            .unwrap()
            .expect("shared sync file must be valid JSON");
        assert_eq!(parsed.rules.len(), threads * 8);

        for check_dir in [storage.dir(), shared_dir.as_path()] {
            let leftovers: Vec<String> = std::fs::read_dir(check_dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".tmp"))
                .collect();
            assert!(
                leftovers.is_empty(),
                "leftover tmp files in {}: {leftovers:?}",
                check_dir.display()
            );
        }
    }
}
