//! Sync multi-máquina por um arquivo JSON compartilhado (OneDrive, pasta de rede, pendrive...) e
//! Export/Import manual (P4.4, D13).
//!
//! - Sincroniza **regras**, **estruturas** personalizadas, **Quick Prompts/pastas** (P5.1) e
//!   **filtros por projeto** conforme o `SyncScope` configurado. Perfis, configurações, histórico e
//!   anexos ficam de fora: são da máquina.
//! - **Nenhuma chave de API sai daqui.** Chaves vivem só no Credential Manager; além disso, todo
//!   item cujo conteúdo pareça um segredo (`redact_secrets_counted`) é excluído, tanto ao gravar o
//!   arquivo quanto ao importar um arquivo de terceiros, e o arquivo final é conferido de novo.
//! - Resolução por `updatedAt`: vence o item mais novo (empate: o local). As alterações locais são
//!   detectadas por hash do conteúdo (`sync-meta.json`), então nenhum ponto de gravação precisa
//!   conhecer o sync; exclusões viram *tombstones* para não ressuscitarem na outra máquina.

use super::{
    ProjectFilters, Result, SecretGuardTarget, Storage, StorageError, SyncScope, now_ms,
    read_json_optional, write_json_atomic,
};
use crate::context::secrets::contains_secret;
use crate::quick::{QuickFolder, QuickLibrary, QuickPrompt};
use crate::rules::{Rule, Structure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

pub const SYNC_VERSION: u32 = 1;
pub const TOMBSTONE_TTL_MS: i64 = 90 * 24 * 60 * 60 * 1_000;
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
    #[serde(default)]
    pub project_filters: Vec<SyncEntry<ProjectFilters>>,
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
    #[serde(default)]
    project_filters: BTreeMap<String, Stamp>,
}

/// Contadores de sync para um domínio individual.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DomainSyncReport {
    /// Itens que vieram do arquivo (novos, alterados ou excluídos lá).
    pub pulled: usize,
    /// Itens locais novos ou mais recentes gravados no arquivo.
    pub pushed: usize,
    /// Itens descartados por parecerem conter uma chave/segredo.
    pub skipped_secrets: usize,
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
    /// Contadores apenas de regras.
    pub rules: DomainSyncReport,
    /// Contadores apenas de estruturas.
    pub structures: DomainSyncReport,
    /// Contadores de Quick Prompts e pastas (inclui slots fixos).
    pub quick_prompts: DomainSyncReport,
    /// Contadores de filtros por projeto.
    pub project_filters: DomainSyncReport,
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

fn is_expired_tombstone(updated_at: i64, now: i64) -> bool {
    now.saturating_sub(updated_at) > TOMBSTONE_TTL_MS
}

struct CachedEntry<T> {
    entry: SyncEntry<T>,
    json: Option<String>,
    hash: String,
    has_secret: Option<bool>,
}

/// Resultado do merge de uma coleção chaveada por `id`.
struct MergedKeyed<T> {
    items: Vec<(String, T)>,
    entries: Vec<SyncEntry<T>>,
    pulled: usize,
    pushed: usize,
    skipped: usize,
    meta_changed: bool,
    compacted_remote: bool,
}

/// Resultado do merge de uma coleção.
struct Merged<T> {
    items: Vec<T>,
    entries: Vec<SyncEntry<T>>,
    pulled: usize,
    pushed: usize,
    skipped: usize,
    meta_changed: bool,
    compacted_remote: bool,
}

fn merge_keyed<T>(
    local: Vec<(String, T)>,
    meta: &mut BTreeMap<String, Stamp>,
    remote: Vec<SyncEntry<T>>,
    now: i64,
) -> MergedKeyed<T>
where
    T: Clone + Serialize,
{
    let mut skipped = 0;
    let mut meta_changed = false;
    let mut compacted_remote = false;

    // 1. Estado local: atualiza os carimbos (alterado => agora; sumiu => tombstone).
    let mut order: Vec<String> = Vec::with_capacity(local.len());
    let mut order_seen: HashSet<String> = HashSet::with_capacity(local.len());
    let mut local_map: HashMap<String, CachedEntry<T>> =
        HashMap::with_capacity(local.len() + meta.len());
    for (id, item) in local {
        let json = json_of(&item);
        let hash = fnv(&json);
        let (stamp, changed) = match meta.get(&id) {
            Some(s) if s.hash == hash && !s.deleted => (s.clone(), false),
            _ => (
                Stamp {
                    hash: hash.clone(),
                    updated_at: now,
                    deleted: false,
                },
                true,
            ),
        };
        if changed {
            meta.insert(id.clone(), stamp.clone());
            meta_changed = true;
        }
        if order_seen.insert(id.clone()) {
            order.push(id.clone());
        }
        local_map.insert(
            id.clone(),
            CachedEntry {
                entry: SyncEntry {
                    id,
                    updated_at: stamp.updated_at,
                    deleted: false,
                    value: Some(item),
                },
                json: Some(json),
                hash,
                has_secret: None,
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
            meta_changed = true;
        }
        local_map.insert(
            id.clone(),
            CachedEntry {
                entry: SyncEntry {
                    id: id.clone(),
                    updated_at: stamp.updated_at,
                    deleted: true,
                    value: None,
                },
                json: None,
                hash: String::new(),
                has_secret: Some(false),
            },
        );
    }

    // 2. Remoto: vence o mais novo; segredos nunca entram.
    let mut pulled = 0;
    let mut remote_ids: HashMap<String, i64> = HashMap::with_capacity(remote.len());
    for entry in remote {
        let entry_json = entry.value.as_ref().map(json_of);
        if contains_secret(&entry.id) || entry_json.as_deref().is_some_and(contains_secret) {
            skipped += 1;
            continue;
        }
        if entry.deleted && is_expired_tombstone(entry.updated_at, now) {
            compacted_remote = true;
            continue;
        }
        remote_ids.insert(entry.id.clone(), entry.updated_at);
        let take = match local_map.get(&entry.id) {
            None => true,
            Some(mine) => entry.updated_at > mine.entry.updated_at,
        };
        if !take {
            continue;
        }
        let (entry, entry_json) = if entry.deleted {
            (
                SyncEntry {
                    value: None,
                    ..entry
                },
                None,
            )
        } else {
            (entry, entry_json)
        };
        let same_state = match local_map.get(&entry.id) {
            Some(mine) => entry.deleted == mine.entry.deleted && entry_json == mine.json,
            None => !entry.deleted && entry_json.is_none(),
        };
        if !same_state {
            pulled += 1;
        }
        if order_seen.insert(entry.id.clone()) {
            order.push(entry.id.clone());
        }
        let hash = entry_json.as_deref().map(fnv).unwrap_or_default();
        local_map.insert(
            entry.id.clone(),
            CachedEntry {
                entry,
                json: entry_json,
                hash,
                has_secret: Some(false),
            },
        );
    }

    // 3. Monta o resultado na ordem local (novos do arquivo no fim).
    for id in local_map.keys() {
        if order_seen.insert(id.clone()) {
            order.push(id.clone());
        }
    }
    let mut items = Vec::new();
    let mut entries = Vec::with_capacity(order.len());
    let mut pushed = 0;
    for id in order {
        let Some(cached) = local_map.remove(&id) else {
            continue;
        };
        let entry = cached.entry;
        if entry.deleted && is_expired_tombstone(entry.updated_at, now) {
            if meta.remove(&id).is_some() {
                meta_changed = true;
            }
            if remote_ids.contains_key(&id) {
                compacted_remote = true;
            }
            continue;
        }
        let leaky = cached.has_secret.unwrap_or_else(|| {
            contains_secret(&id) || cached.json.as_deref().is_some_and(contains_secret)
        });
        if leaky {
            // Fica na máquina de origem, mas nunca vai para o arquivo compartilhado.
            skipped += 1;
        }
        let new_stamp = Stamp {
            hash: cached.hash,
            updated_at: entry.updated_at,
            deleted: entry.deleted,
        };
        if meta.get(&id) != Some(&new_stamp) {
            meta.insert(id.clone(), new_stamp);
            meta_changed = true;
        }
        if let Some(v) = &entry.value {
            items.push((id.clone(), v.clone()));
        }
        if leaky {
            continue;
        }
        if remote_ids.get(&id).is_none_or(|r| *r < entry.updated_at) {
            pushed += 1;
        }
        entries.push(entry);
    }
    MergedKeyed {
        items,
        entries,
        pulled,
        pushed,
        skipped,
        meta_changed,
        compacted_remote,
    }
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
    let keyed = merge_keyed(
        local.into_iter().map(|item| (id_of(&item), item)).collect(),
        meta,
        remote,
        now,
    );
    Merged {
        items: keyed.items.into_iter().map(|(_, item)| item).collect(),
        entries: keyed.entries,
        pulled: keyed.pulled,
        pushed: keyed.pushed,
        skipped: keyed.skipped,
        meta_changed: keyed.meta_changed,
        compacted_remote: keyed.compacted_remote,
    }
}

fn read_sync_file(path: &Path) -> Result<Option<SyncFile>> {
    let Some(file) = read_json_optional::<SyncFile>(path)? else {
        return Ok(None);
    };
    if file.version > SYNC_VERSION {
        return Err(StorageError::UnsupportedSyncVersion(file.version));
    }
    Ok(Some(file))
}

fn write_sync_file(path: &Path, file: &SyncFile) -> Result<()> {
    // Cinto e suspensório: o arquivo compartilhado jamais carrega um segredo.
    write_json_atomic(path, file, Some(SecretGuardTarget::SyncFile))
}

struct PreparedSync {
    rules: Option<Vec<Rule>>,
    structures: Option<Vec<Structure>>,
    quick: Option<QuickLibrary>,
    project_filters: Option<BTreeMap<String, ProjectFilters>>,
    meta: SyncMeta,
    file: SyncFile,
    report: SyncReport,
    meta_changed: bool,
    write_remote: bool,
}

impl Storage {
    fn sync_meta(&self) -> SyncMeta {
        self.load_json::<SyncMeta>(META_FILE).unwrap_or_default()
    }

    fn configured_sync_scope(&self) -> SyncScope {
        self.settings().map(|s| s.sync_scope).unwrap_or_default()
    }

    /// Mescla `remote` com o estado local apenas em memória (sem gravar nada em disco),
    /// respeitando `scope` e preservando no `SyncFile` os itens remotos de domínios desativados.
    fn prepare_merge(
        &self,
        remote: Option<SyncFile>,
        scope: SyncScope,
        now: i64,
    ) -> Result<PreparedSync> {
        let mut meta = self.sync_meta();
        let remote_missing = remote.is_none();
        let remote_version_differs = remote.as_ref().is_some_and(|r| r.version != SYNC_VERSION);
        let remote = remote.unwrap_or(SyncFile {
            version: SYNC_VERSION,
            exported_at: now,
            rules: Vec::new(),
            structures: Vec::new(),
            quick_folders: Vec::new(),
            quick_prompts: Vec::new(),
            project_filters: Vec::new(),
        });

        let mut meta_changed = false;
        let mut compacted_remote = false;

        let (rules_items, rules_entries, rules_report) = if scope.rules {
            let merged = merge(
                self.rules_unlocked()?,
                |r| r.id.clone(),
                &mut meta.rules,
                remote.rules,
                now,
            );
            meta_changed |= merged.meta_changed;
            compacted_remote |= merged.compacted_remote;
            let domain_report = DomainSyncReport {
                pulled: merged.pulled,
                pushed: merged.pushed,
                skipped_secrets: merged.skipped,
            };
            (
                (merged.pulled > 0).then_some(merged.items),
                merged.entries,
                domain_report,
            )
        } else {
            (None, remote.rules, DomainSyncReport::default())
        };

        let (structures_items, structures_entries, structures_report) = if scope.structures {
            let merged = merge(
                self.structures_unlocked()?,
                |s| s.id.clone(),
                &mut meta.structures,
                remote.structures,
                now,
            );
            meta_changed |= merged.meta_changed;
            compacted_remote |= merged.compacted_remote;
            let domain_report = DomainSyncReport {
                pulled: merged.pulled,
                pushed: merged.pushed,
                skipped_secrets: merged.skipped,
            };
            (
                (merged.pulled > 0).then_some(merged.items),
                merged.entries,
                domain_report,
            )
        } else {
            (None, remote.structures, DomainSyncReport::default())
        };

        let (quick_items, quick_folder_entries, quick_prompt_entries, quick_report) =
            if scope.quick_prompts {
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
                meta_changed |= folders.meta_changed || prompts.meta_changed;
                compacted_remote |= folders.compacted_remote || prompts.compacted_remote;
                let domain_report = DomainSyncReport {
                    pulled: folders.pulled + prompts.pulled,
                    pushed: folders.pushed + prompts.pushed,
                    skipped_secrets: folders.skipped + prompts.skipped,
                };
                let quick_pulled = domain_report.pulled > 0;
                (
                    quick_pulled.then_some(QuickLibrary {
                        folders: folders.items,
                        prompts: prompts.items,
                    }),
                    folders.entries,
                    prompts.entries,
                    domain_report,
                )
            } else {
                (
                    None,
                    remote.quick_folders,
                    remote.quick_prompts,
                    DomainSyncReport::default(),
                )
            };

        let (project_filters_items, project_filters_entries, project_filters_report) =
            if scope.project_filters {
                let merged = merge_keyed(
                    self.project_filters_unlocked()?.into_iter().collect(),
                    &mut meta.project_filters,
                    remote.project_filters,
                    now,
                );
                meta_changed |= merged.meta_changed;
                compacted_remote |= merged.compacted_remote;
                let domain_report = DomainSyncReport {
                    pulled: merged.pulled,
                    pushed: merged.pushed,
                    skipped_secrets: merged.skipped,
                };
                (
                    (merged.pulled > 0).then(|| merged.items.into_iter().collect()),
                    merged.entries,
                    domain_report,
                )
            } else {
                (None, remote.project_filters, DomainSyncReport::default())
            };

        let report = SyncReport {
            pulled: rules_report.pulled
                + structures_report.pulled
                + quick_report.pulled
                + project_filters_report.pulled,
            pushed: rules_report.pushed
                + structures_report.pushed
                + quick_report.pushed
                + project_filters_report.pushed,
            skipped_secrets: rules_report.skipped_secrets
                + structures_report.skipped_secrets
                + quick_report.skipped_secrets
                + project_filters_report.skipped_secrets,
            rules: rules_report,
            structures: structures_report,
            quick_prompts: quick_report,
            project_filters: project_filters_report,
        };
        let write_remote = scope.any()
            && (remote_missing || remote_version_differs || report.pushed > 0 || compacted_remote);
        let file = SyncFile {
            version: SYNC_VERSION,
            exported_at: now,
            rules: rules_entries,
            structures: structures_entries,
            quick_folders: quick_folder_entries,
            quick_prompts: quick_prompt_entries,
            project_filters: project_filters_entries,
        };
        Ok(PreparedSync {
            rules: rules_items,
            structures: structures_items,
            quick: quick_items,
            project_filters: project_filters_items,
            meta,
            file,
            report,
            meta_changed,
            write_remote,
        })
    }

    /// Persiste no disco local o resultado de um merge já preparado.
    fn commit_merge(&self, prepared: &PreparedSync) -> Result<()> {
        if let Some(rules) = &prepared.rules {
            self.save_rules_unlocked(rules.clone())?;
        }
        if let Some(structures) = &prepared.structures {
            self.save_structures_unlocked(structures.clone())?;
        }
        if let Some(quick) = &prepared.quick {
            self.save_quick_unlocked(quick.clone())?;
        }
        if let Some(project_filters) = &prepared.project_filters {
            self.save_project_filters_unlocked(project_filters.clone())?;
        }
        if prepared.meta_changed {
            self.save_json(META_FILE, &prepared.meta, None)?;
        }
        Ok(())
    }

    /// Sync completo: puxa o que for mais novo no arquivo e grava o resultado de volta.
    pub fn sync_with_file(&self, path: &Path) -> Result<SyncReport> {
        self.sync_with_file_with_scope_at(path, self.configured_sync_scope(), now_ms())
    }

    pub fn sync_with_file_at(&self, path: &Path, now: i64) -> Result<SyncReport> {
        self.sync_with_file_with_scope_at(path, self.configured_sync_scope(), now)
    }

    pub fn sync_with_file_with_scope(&self, path: &Path, scope: SyncScope) -> Result<SyncReport> {
        self.sync_with_file_with_scope_at(path, scope, now_ms())
    }

    pub fn sync_with_file_with_scope_at(
        &self,
        path: &Path,
        scope: SyncScope,
        now: i64,
    ) -> Result<SyncReport> {
        let _guard = self.lock_json();
        let remote = read_sync_file(path)?;
        let prepared = self.prepare_merge(remote, scope, now)?;
        if prepared.write_remote {
            write_sync_file(path, &prepared.file)?;
        }
        self.commit_merge(&prepared)?;
        Ok(prepared.report)
    }

    /// Export manual: grava só o estado local no destino (nada é puxado de lá).
    pub fn export_json(&self, path: &Path) -> Result<SyncReport> {
        self.export_json_with_scope(path, self.configured_sync_scope())
    }

    pub fn export_json_with_scope(&self, path: &Path, scope: SyncScope) -> Result<SyncReport> {
        let _guard = self.lock_json();
        let prepared = self.prepare_merge(None, scope, now_ms())?;
        write_sync_file(path, &prepared.file)?;
        self.commit_merge(&prepared)?;
        Ok(prepared.report)
    }

    /// Export manual apenas de regras (sem incluir estruturas, Quick Prompts ou filtros).
    /// Não grava o arquivo quando não há regras exportáveis (vazio ou todas contendo segredos).
    pub fn export_rules_json(&self, path: &Path) -> Result<SyncReport> {
        let _guard = self.lock_json();
        let now = now_ms();
        let mut meta = self.sync_meta();
        let merged = merge(
            self.rules_unlocked()?,
            |r| r.id.clone(),
            &mut meta.rules,
            Vec::new(),
            now,
        );
        let live_entries: Vec<SyncEntry<Rule>> =
            merged.entries.into_iter().filter(|e| !e.deleted).collect();
        let exported = live_entries.len();
        if exported > 0 {
            let file = SyncFile {
                version: SYNC_VERSION,
                exported_at: now,
                rules: live_entries,
                structures: Vec::new(),
                quick_folders: Vec::new(),
                quick_prompts: Vec::new(),
                project_filters: Vec::new(),
            };
            write_sync_file(path, &file)?;
            if merged.meta_changed {
                self.save_json(META_FILE, &meta, None)?;
            }
        }
        Ok(SyncReport {
            pulled: 0,
            pushed: exported,
            skipped_secrets: merged.skipped,
            rules: DomainSyncReport {
                pulled: 0,
                pushed: exported,
                skipped_secrets: merged.skipped,
            },
            ..SyncReport::default()
        })
    }

    /// Import manual apenas de regras (ignora estruturas, Quick Prompts e filtros do arquivo).
    pub fn import_rules_json(&self, path: &Path) -> Result<SyncReport> {
        self.import_rules_json_at(path, now_ms())
    }

    pub fn import_rules_json_at(&self, path: &Path, now: i64) -> Result<SyncReport> {
        let _guard = self.lock_json();
        let remote = read_sync_file(path)?.ok_or(StorageError::NotFound)?;
        let mut meta = self.sync_meta();
        let merged = merge(
            self.rules_unlocked()?,
            |r| r.id.clone(),
            &mut meta.rules,
            remote.rules,
            now,
        );
        if merged.pulled > 0 {
            self.save_rules_unlocked(merged.items)?;
        }
        if merged.meta_changed {
            self.save_json(META_FILE, &meta, None)?;
        }
        Ok(SyncReport {
            pulled: merged.pulled,
            pushed: 0,
            skipped_secrets: merged.skipped,
            rules: DomainSyncReport {
                pulled: merged.pulled,
                pushed: 0,
                skipped_secrets: merged.skipped,
            },
            ..SyncReport::default()
        })
    }

    /// Export manual apenas de estruturas personalizadas (sem regras, Quick Prompts ou filtros).
    /// Não grava o arquivo quando não há estruturas exportáveis.
    pub fn export_structures_json(&self, path: &Path) -> Result<SyncReport> {
        let _guard = self.lock_json();
        let now = now_ms();
        let mut meta = self.sync_meta();
        let merged = merge(
            self.structures_unlocked()?,
            |s| s.id.clone(),
            &mut meta.structures,
            Vec::new(),
            now,
        );
        let live_entries: Vec<SyncEntry<Structure>> =
            merged.entries.into_iter().filter(|e| !e.deleted).collect();
        let exported = live_entries.len();
        if exported > 0 {
            let file = SyncFile {
                version: SYNC_VERSION,
                exported_at: now,
                rules: Vec::new(),
                structures: live_entries,
                quick_folders: Vec::new(),
                quick_prompts: Vec::new(),
                project_filters: Vec::new(),
            };
            write_sync_file(path, &file)?;
            if merged.meta_changed {
                self.save_json(META_FILE, &meta, None)?;
            }
        }
        Ok(SyncReport {
            pulled: 0,
            pushed: exported,
            skipped_secrets: merged.skipped,
            structures: DomainSyncReport {
                pulled: 0,
                pushed: exported,
                skipped_secrets: merged.skipped,
            },
            ..SyncReport::default()
        })
    }

    /// Import manual apenas de estruturas personalizadas (ignora regras, Quick Prompts e filtros).
    pub fn import_structures_json(&self, path: &Path) -> Result<SyncReport> {
        self.import_structures_json_at(path, now_ms())
    }

    pub fn import_structures_json_at(&self, path: &Path, now: i64) -> Result<SyncReport> {
        let _guard = self.lock_json();
        let remote = read_sync_file(path)?.ok_or(StorageError::NotFound)?;
        let mut meta = self.sync_meta();
        let merged = merge(
            self.structures_unlocked()?,
            |s| s.id.clone(),
            &mut meta.structures,
            remote.structures,
            now,
        );
        if merged.pulled > 0 {
            self.save_structures_unlocked(merged.items)?;
        }
        if merged.meta_changed {
            self.save_json(META_FILE, &meta, None)?;
        }
        Ok(SyncReport {
            pulled: merged.pulled,
            pushed: 0,
            skipped_secrets: merged.skipped,
            structures: DomainSyncReport {
                pulled: merged.pulled,
                pushed: 0,
                skipped_secrets: merged.skipped,
            },
            ..SyncReport::default()
        })
    }

    /// Import manual: traz os itens mais novos do arquivo, sem alterá-lo.
    pub fn import_json(&self, path: &Path) -> Result<SyncReport> {
        self.import_json_with_scope_at(path, self.configured_sync_scope(), now_ms())
    }

    pub fn import_json_at(&self, path: &Path, now: i64) -> Result<SyncReport> {
        self.import_json_with_scope_at(path, self.configured_sync_scope(), now)
    }

    pub fn import_json_with_scope(&self, path: &Path, scope: SyncScope) -> Result<SyncReport> {
        self.import_json_with_scope_at(path, scope, now_ms())
    }

    pub fn import_json_with_scope_at(
        &self,
        path: &Path,
        scope: SyncScope,
        now: i64,
    ) -> Result<SyncReport> {
        let _guard = self.lock_json();
        let remote = read_sync_file(path)?.ok_or(StorageError::NotFound)?;
        let prepared = self.prepare_merge(Some(remote), scope, now)?;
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
            contains_secret(KEY),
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
            project_filters: vec![],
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
            a.quick().unwrap().prompts.iter().any(|p| p.id == "leak"),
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
            project_filters: vec![],
        };
        let hp = dir.path().join("hostile.json");
        std::fs::write(&hp, serde_json::to_string(&hostile).unwrap()).unwrap();
        a.import_json_at(&hp, 100).unwrap();
        assert!(a.quick().unwrap().prompts.iter().all(|p| p.id != "evil"));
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
        assert!(matches!(
            a.sync_with_file(&file),
            Err(StorageError::UnsupportedSyncVersion(99))
        ));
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
            project_filters: vec![],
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
        let orig_perms = {
            let orig = std::fs::metadata(&remote_file).unwrap().permissions();
            let mut ro = orig.clone();
            ro.set_readonly(true);
            std::fs::set_permissions(&remote_file, ro).unwrap();
            orig
        };

        let err = a.sync_with_file_at(&remote_file, 6_000);

        // Restore writable permissions so TempDir cleanup always succeeds.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&ro_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(windows)]
        {
            std::fs::set_permissions(&remote_file, orig_perms).unwrap();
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
        use std::sync::{Arc, Barrier, Mutex};

        let (dir, storage) = store();
        let storage = Arc::new(storage);
        let shared_dir = dir.path().join("shared");
        std::fs::create_dir_all(&shared_dir).unwrap();
        let sync_file = Arc::new(shared_dir.join("sync.json"));

        let threads = 6usize;
        let barrier = Arc::new(Barrier::new(threads));
        let rules_mu = Arc::new(Mutex::new(()));

        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let storage = Arc::clone(&storage);
                let sync_file = Arc::clone(&sync_file);
                let barrier = Arc::clone(&barrier);
                let rules_mu = Arc::clone(&rules_mu);
                std::thread::spawn(move || {
                    barrier.wait();
                    for i in 0..8 {
                        {
                            let _guard = rules_mu.lock().unwrap();
                            let mut all = storage.rules().unwrap();
                            all.push(rule(
                                &format!("sync-rule-id-{t}-{i}"),
                                &format!("sync-rule-{t}-{i}"),
                            ));
                            storage.save_rules(all).unwrap();
                        }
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

    fn backdate_mtime(path: &Path) -> std::time::SystemTime {
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
        let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        f.set_modified(past).unwrap();
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    #[test]
    fn noop_sync_leaves_all_five_file_mtimes_unchanged() {
        let (dir, a) = store();
        let file = dir.path().join("sync.json");

        a.save_rules(vec![rule("r1", "usar pnpm")]).unwrap();
        a.save_structures(vec![Structure {
            id: "s1".into(),
            label: "Custom".into(),
            sections: vec!["Goal".into()],
        }])
        .unwrap();
        a.save_quick(QuickLibrary {
            folders: vec![QuickFolder::new("f1", "Git", 1_000)],
            prompts: vec![QuickPrompt::new("p1", "Review", "Revise", 1_000)],
        })
        .unwrap();

        let first = a.sync_with_file_at(&file, 1_000).unwrap();
        assert_eq!(first.pushed, 4);

        let rules_path = a.dir().join("rules.json");
        let structures_path = a.dir().join("structures.json");
        let quick_path = a.dir().join("quick.json");
        let meta_path = a.dir().join(META_FILE);

        let before_remote = backdate_mtime(&file);
        let before_rules = backdate_mtime(&rules_path);
        let before_structures = backdate_mtime(&structures_path);
        let before_quick = backdate_mtime(&quick_path);
        let before_meta = backdate_mtime(&meta_path);

        let second = a.sync_with_file_at(&file, 2_000).unwrap();
        assert_eq!(second, SyncReport::default());

        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            before_remote
        );
        assert_eq!(
            std::fs::metadata(&rules_path).unwrap().modified().unwrap(),
            before_rules
        );
        assert_eq!(
            std::fs::metadata(&structures_path)
                .unwrap()
                .modified()
                .unwrap(),
            before_structures
        );
        assert_eq!(
            std::fs::metadata(&quick_path).unwrap().modified().unwrap(),
            before_quick
        );
        assert_eq!(
            std::fs::metadata(&meta_path).unwrap().modified().unwrap(),
            before_meta
        );
    }

    #[test]
    fn partial_pull_only_writes_changed_collection_and_meta() {
        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("sync.json");

        a.save_rules(vec![rule("r1", "v1")]).unwrap();
        a.save_structures(vec![Structure {
            id: "s1".into(),
            label: "S1".into(),
            sections: vec!["A".into()],
        }])
        .unwrap();
        a.save_quick(QuickLibrary {
            folders: vec![QuickFolder::new("f1", "Git", 1_000)],
            prompts: vec![QuickPrompt::new("p1", "Review", "Revise", 1_000)],
        })
        .unwrap();
        a.sync_with_file_at(&file, 1_000).unwrap();
        b.sync_with_file_at(&file, 2_000).unwrap();

        // A edits only rules; structures and quick stay unchanged.
        a.save_rules(vec![rule("r1", "v2")]).unwrap();
        a.sync_with_file_at(&file, 3_000).unwrap();

        let b_rules = b.dir().join("rules.json");
        let b_structures = b.dir().join("structures.json");
        let b_quick = b.dir().join("quick.json");
        let b_meta = b.dir().join(META_FILE);

        let before_remote = backdate_mtime(&file);
        let before_rules = backdate_mtime(&b_rules);
        let before_structures = backdate_mtime(&b_structures);
        let before_quick = backdate_mtime(&b_quick);
        let before_meta = backdate_mtime(&b_meta);

        let report = b.sync_with_file_at(&file, 4_000).unwrap();
        assert_eq!(report.pulled, 1);
        assert_eq!(report.pushed, 0);

        assert!(std::fs::metadata(&b_rules).unwrap().modified().unwrap() > before_rules);
        assert!(std::fs::metadata(&b_meta).unwrap().modified().unwrap() > before_meta);
        assert_eq!(
            std::fs::metadata(&b_structures)
                .unwrap()
                .modified()
                .unwrap(),
            before_structures
        );
        assert_eq!(
            std::fs::metadata(&b_quick).unwrap().modified().unwrap(),
            before_quick
        );
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            before_remote
        );
        assert_eq!(b.rules().unwrap(), vec![rule("r1", "v2")]);
    }

    #[test]
    fn timestamp_only_adoption_updates_meta_without_rewriting_collections() {
        let (dir, a) = store();
        let file = dir.path().join("sync.json");

        a.save_rules(vec![rule("r1", "same")]).unwrap();
        a.sync_with_file_at(&file, 1_000).unwrap();

        // Remote has identical content with a newer timestamp.
        let mut remote: SyncFile =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        remote.rules[0].updated_at = 5_000;
        std::fs::write(&file, serde_json::to_string(&remote).unwrap()).unwrap();

        let rules_path = a.dir().join("rules.json");
        let meta_path = a.dir().join(META_FILE);
        let before_rules = backdate_mtime(&rules_path);
        let before_meta = backdate_mtime(&meta_path);

        let report = a.sync_with_file_at(&file, 6_000).unwrap();
        assert_eq!(report, SyncReport::default());
        assert_eq!(
            std::fs::metadata(&rules_path).unwrap().modified().unwrap(),
            before_rules
        );
        assert!(std::fs::metadata(&meta_path).unwrap().modified().unwrap() > before_meta);
        assert_eq!(a.sync_meta().rules["r1"].updated_at, 5_000);
    }

    #[test]
    fn tombstones_expire_after_ttl_and_compact_remote_and_meta() {
        let (dir, a) = store();
        let file = dir.path().join("sync.json");

        a.save_rules(vec![rule("keep", "stay"), rule("gone", "bye")])
            .unwrap();
        a.sync_with_file_at(&file, 1_000).unwrap();

        // Delete "gone" at t = 2_000.
        a.save_rules(vec![rule("keep", "stay")]).unwrap();
        a.sync_with_file_at(&file, 2_000).unwrap();

        // Exactly at TTL boundary: tombstone is still retained.
        let at_boundary = 2_000 + TOMBSTONE_TTL_MS;
        let report = a.sync_with_file_at(&file, at_boundary).unwrap();
        assert_eq!(report, SyncReport::default());
        let remote_at_boundary: SyncFile =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(
            remote_at_boundary
                .rules
                .iter()
                .any(|e| e.id == "gone" && e.deleted)
        );
        assert!(a.sync_meta().rules.contains_key("gone"));

        // Past TTL: tombstone is pruned from both remote file and sync-meta.json.
        let past_ttl = at_boundary + 1;
        let report = a.sync_with_file_at(&file, past_ttl).unwrap();
        assert_eq!(report, SyncReport::default());
        let remote_after: SyncFile =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(remote_after.rules.iter().all(|e| e.id != "gone"));
        assert!(!a.sync_meta().rules.contains_key("gone"));

        // Subsequent sync is a pure no-op and touches neither remote nor meta.
        let meta_path = a.dir().join(META_FILE);
        let before_remote = backdate_mtime(&file);
        let before_meta = backdate_mtime(&meta_path);
        a.sync_with_file_at(&file, past_ttl + 1_000).unwrap();
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            before_remote
        );
        assert_eq!(
            std::fs::metadata(&meta_path).unwrap().modified().unwrap(),
            before_meta
        );
    }

    #[test]
    fn legacy_lower_version_remote_file_is_upgraded_on_sync() {
        let (dir, a) = store();
        let file = dir.path().join("legacy.json");
        std::fs::write(
            &file,
            r#"{"version":0,"exportedAt":0,"rules":[],"structures":[]}"#,
        )
        .unwrap();
        let before = backdate_mtime(&file);
        a.sync_with_file_at(&file, 1_000).unwrap();
        assert!(std::fs::metadata(&file).unwrap().modified().unwrap() > before);
        let upgraded: SyncFile =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(upgraded.version, SYNC_VERSION);
    }

    #[test]
    fn merge_preserves_local_order_and_appends_new_remote_items() {
        let (dir, a) = store();
        let file = dir.path().join("sync.json");

        a.save_rules(vec![
            rule("r1", "one"),
            rule("r2", "two"),
            rule("r3", "three"),
        ])
        .unwrap();
        let remote = SyncFile {
            version: SYNC_VERSION,
            exported_at: 2_000,
            rules: vec![
                SyncEntry {
                    id: "r2".into(),
                    updated_at: 2_000,
                    deleted: false,
                    value: Some(rule("r2", "two-updated")),
                },
                SyncEntry {
                    id: "r4".into(),
                    updated_at: 2_000,
                    deleted: false,
                    value: Some(rule("r4", "four")),
                },
                SyncEntry {
                    id: "r5".into(),
                    updated_at: 2_000,
                    deleted: false,
                    value: Some(rule("r5", "five")),
                },
            ],
            structures: vec![],
            quick_folders: vec![],
            quick_prompts: vec![],
            project_filters: vec![],
        };
        std::fs::write(&file, serde_json::to_string(&remote).unwrap()).unwrap();

        let report = a.sync_with_file_at(&file, 1_000).unwrap();
        assert_eq!(report.pulled, 3);
        let ids: Vec<String> = a.rules().unwrap().into_iter().map(|r| r.id).collect();
        assert_eq!(ids, vec!["r1", "r2", "r3", "r4", "r5"]);
        assert_eq!(a.rules().unwrap()[1].text, "two-updated");
    }

    #[test]
    fn sync_scale_latency_1000_rules_500_prompts_1000_tombstones() {
        use std::time::{Duration, Instant};
        let (dir, a) = store();
        let file = dir.path().join("sync.json");

        let rules: Vec<Rule> = (0..1_000)
            .map(|i| {
                rule(
                    &format!("r-{i}"),
                    &format!("Rule text number {i} for workspace"),
                )
            })
            .collect();
        let prompts: Vec<QuickPrompt> = (0..500)
            .map(|i| {
                QuickPrompt::new(
                    format!("p-{i}"),
                    format!("Prompt {i}"),
                    format!("Expand {{{{branch}}}} for task {i}"),
                    1_000,
                )
            })
            .collect();
        a.save_rules(rules).unwrap();
        a.save_quick(QuickLibrary {
            folders: vec![],
            prompts,
        })
        .unwrap();

        // Remote has 1,000 tombstones + 1,000 updated rules.
        let mut remote_rules: Vec<SyncEntry<Rule>> = (0..1_000)
            .map(|i| SyncEntry {
                id: format!("dead-{i}"),
                updated_at: 500,
                deleted: true,
                value: None,
            })
            .collect();
        remote_rules.extend((0..1_000).map(|i| SyncEntry {
            id: format!("r-{i}"),
            updated_at: 2_000,
            deleted: false,
            value: Some(rule(
                &format!("r-{i}"),
                &format!("Rule text number {i} for workspace (remote)"),
            )),
        }));
        let remote = SyncFile {
            version: SYNC_VERSION,
            exported_at: 2_000,
            rules: remote_rules,
            structures: vec![],
            quick_folders: vec![],
            quick_prompts: vec![],
            project_filters: vec![],
        };
        std::fs::write(&file, serde_json::to_string(&remote).unwrap()).unwrap();

        let t0 = Instant::now();
        let report = a.sync_with_file_at(&file, 1_000).unwrap();
        let merge_elapsed = t0.elapsed();
        assert_eq!(report.pulled, 2_000);
        assert_eq!(report.pushed, 500);

        let t1 = Instant::now();
        let noop_report = a.sync_with_file_at(&file, 3_000).unwrap();
        let noop_elapsed = t1.elapsed();
        assert_eq!(noop_report, SyncReport::default());

        eprintln!(
            "merge: {:?} (pulled={}, pushed={}), noop: {:?} (pulled={}, pushed={})",
            merge_elapsed,
            report.pulled,
            report.pushed,
            noop_elapsed,
            noop_report.pulled,
            noop_report.pushed,
        );
        assert!(
            merge_elapsed < Duration::from_secs(2),
            "full merge took too long: {merge_elapsed:?}"
        );
        assert!(
            noop_elapsed < Duration::from_secs(2),
            "no-op sync took too long: {noop_elapsed:?}"
        );
    }

    #[test]
    fn scoped_rules_transfer_isolates_domain_and_skips_secrets() {
        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("rules-only.json");

        // Empty export must not create a file.
        let empty = a.export_rules_json(&file).unwrap();
        assert_eq!(empty, SyncReport::default());
        assert!(!file.exists());

        a.save_rules(vec![
            rule("r1", "Use rustfmt"),
            rule("r-leak", &format!("token={KEY}")),
        ])
        .unwrap();
        a.save_structures(vec![Structure {
            id: "s1".into(),
            label: "Only on A".into(),
            sections: vec!["Goal".into()],
        }])
        .unwrap();

        let exp = a.export_rules_json(&file).unwrap();
        assert_eq!(exp.pushed, 1);
        assert_eq!(exp.skipped_secrets, 1);
        assert_eq!(
            exp.rules,
            DomainSyncReport {
                pulled: 0,
                pushed: 1,
                skipped_secrets: 1,
            }
        );
        assert_eq!(exp.structures, DomainSyncReport::default());
        assert_eq!(exp.quick_prompts, DomainSyncReport::default());
        assert_eq!(exp.project_filters, DomainSyncReport::default());
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(raw.contains("Use rustfmt"));
        assert!(!raw.contains("sk-proj"));
        assert!(!raw.contains("Only on A"));

        let imp = b.import_rules_json_at(&file, 2_000).unwrap();
        assert_eq!(imp.pulled, 1);
        assert_eq!(
            imp.rules,
            DomainSyncReport {
                pulled: 1,
                pushed: 0,
                skipped_secrets: 0,
            }
        );
        assert_eq!(b.rules().unwrap(), vec![rule("r1", "Use rustfmt")]);
        assert!(b.structures().unwrap().is_empty());
    }

    #[test]
    fn scoped_structures_transfer_isolates_domain_and_skips_secrets() {
        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("structures-only.json");

        // Empty export must not create a file.
        let empty = a.export_structures_json(&file).unwrap();
        assert_eq!(empty, SyncReport::default());
        assert!(!file.exists());

        a.save_rules(vec![rule("r1", "Only on A")]).unwrap();
        a.save_structures(vec![
            Structure {
                id: "s-ok".into(),
                label: "RFC".into(),
                sections: vec!["Context".into(), "Proposal".into()],
            },
            Structure {
                id: "s-leak".into(),
                label: "Secret".into(),
                sections: vec![KEY.into()],
            },
        ])
        .unwrap();

        let exp = a.export_structures_json(&file).unwrap();
        assert_eq!(exp.pushed, 1);
        assert_eq!(exp.skipped_secrets, 1);
        assert_eq!(
            exp.structures,
            DomainSyncReport {
                pulled: 0,
                pushed: 1,
                skipped_secrets: 1,
            }
        );
        assert_eq!(exp.rules, DomainSyncReport::default());
        assert_eq!(exp.quick_prompts, DomainSyncReport::default());
        assert_eq!(exp.project_filters, DomainSyncReport::default());
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(raw.contains("RFC"));
        assert!(!raw.contains("sk-proj"));
        assert!(!raw.contains("Only on A"));

        let imp = b.import_structures_json_at(&file, 2_000).unwrap();
        assert_eq!(imp.pulled, 1);
        assert_eq!(
            imp.structures,
            DomainSyncReport {
                pulled: 1,
                pushed: 0,
                skipped_secrets: 0,
            }
        );
        assert_eq!(b.structures().unwrap().len(), 1);
        assert_eq!(b.structures().unwrap()[0].id, "s-ok");
        assert!(b.rules().unwrap().is_empty());
    }

    #[test]
    fn project_filters_sync_between_machines_with_deletions_and_legacy_compat() {
        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("sync.json");

        // Legacy v1 sync file without `projectFilters` deserializes cleanly.
        let legacy = dir.path().join("legacy.json");
        std::fs::write(
            &legacy,
            r#"{"version":1,"exportedAt":10,"rules":[],"structures":[],"quickFolders":[],"quickPrompts":[]}"#,
        )
        .unwrap();
        assert!(a.import_json_at(&legacy, 20).is_ok());

        a.save_project_filters_by_key(
            "c:/repo/app",
            ProjectFilters {
                always_include: vec!["AGENTS.md".into()],
                exclude_patterns: vec!["dist/**".into()],
                use_default_excludes: true,
            },
        )
        .unwrap();
        a.save_project_filters_by_key(
            "c:/repo/secret",
            ProjectFilters {
                always_include: vec![KEY.into()],
                exclude_patterns: vec![],
                use_default_excludes: true,
            },
        )
        .unwrap();

        let r1 = a.sync_with_file_at(&file, 1_000).unwrap();
        assert_eq!(r1.pushed, 1);
        assert_eq!(r1.skipped_secrets, 1);
        assert_eq!(r1.project_filters.pushed, 1);
        assert_eq!(r1.project_filters.skipped_secrets, 1);
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(raw.contains("projectFilters"));
        assert!(raw.contains("AGENTS.md"));
        assert!(!raw.contains("sk-proj"));

        let r2 = b.sync_with_file_at(&file, 2_000).unwrap();
        assert_eq!(r2.pulled, 1);
        assert_eq!(r2.project_filters.pulled, 1);
        let b_filters = b
            .all_project_filters()
            .unwrap()
            .remove("c:/repo/app")
            .unwrap_or_default();
        assert_eq!(b_filters.always_include, vec!["AGENTS.md"]);
        assert_eq!(b_filters.exclude_patterns, vec!["dist/**"]);

        // Resetting back to default on B propagates deletion to A.
        b.save_project_filters_by_key("c:/repo/app", ProjectFilters::default())
            .unwrap();
        b.sync_with_file_at(&file, 3_000).unwrap();
        a.sync_with_file_at(&file, 4_000).unwrap();
        assert!(
            a.all_project_filters()
                .unwrap()
                .remove("c:/repo/app")
                .unwrap_or_default()
                .is_default()
        );
    }

    #[test]
    fn disabling_quick_prompts_skips_local_changes_and_preserves_remote_entries() {
        use crate::storage::Settings;

        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("shared-sync.json");

        // Machine A has rules, structures, and Quick Prompts (with folder + pinned slot 1).
        a.save_rules(vec![rule("r1", "prefer rustfmt")]).unwrap();
        a.save_structures(vec![Structure {
            id: "s1".into(),
            label: "Spec".into(),
            sections: vec!["Goal".into()],
        }])
        .unwrap();
        let mut remote_prompt =
            QuickPrompt::new("q-remote", "Remote PR review", "Review carefully", 1_000);
        remote_prompt.folder_id = Some("f-remote".into());
        remote_prompt.pin_slot = Some(1);
        a.save_quick(QuickLibrary {
            folders: vec![QuickFolder::new("f-remote", "Work", 1_000)],
            prompts: vec![remote_prompt],
        })
        .unwrap();
        a.sync_with_file_at(&file, 1_000).unwrap();

        // Machine B has its own local Quick Prompt in slot 1, and disables quick_prompts sync.
        let mut local_prompt = QuickPrompt::new("q-local", "Home shortcut", "Summarize notes", 500);
        local_prompt.folder_id = Some("f-local".into());
        local_prompt.pin_slot = Some(1);
        let b_local_quick = QuickLibrary {
            folders: vec![QuickFolder::new("f-local", "Home", 500)],
            prompts: vec![local_prompt],
        };
        b.save_quick(b_local_quick.clone()).unwrap();
        b.save_rules(vec![rule("r2", "keep diffs small")]).unwrap();
        b.save_settings(&Settings {
            sync_scope: SyncScope {
                rules: true,
                structures: true,
                quick_prompts: false,
                project_filters: true,
            },
            ..Settings::default()
        })
        .unwrap();

        let report = b.sync_with_file_at(&file, 2_000).unwrap();
        assert_eq!(report.rules.pulled, 1);
        assert_eq!(report.rules.pushed, 1);
        assert_eq!(report.structures.pulled, 1);
        assert_eq!(report.structures.pushed, 0);
        assert_eq!(report.quick_prompts, DomainSyncReport::default());
        assert_eq!(report.pulled, 2);
        assert_eq!(report.pushed, 1);

        // Local Quick Prompts & pinned slot on B are completely untouched.
        assert_eq!(b.quick().unwrap(), b_local_quick);
        assert_eq!(b.rules().unwrap().len(), 2);
        assert_eq!(b.structures().unwrap().len(), 1);

        // Remote sync.json still preserves Machine A's quickFolders & quickPrompts intact!
        let persisted: SyncFile =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(persisted.quick_folders.len(), 1);
        assert_eq!(persisted.quick_folders[0].id, "f-remote");
        assert_eq!(persisted.quick_prompts.len(), 1);
        assert_eq!(persisted.quick_prompts[0].id, "q-remote");
    }

    #[test]
    fn export_and_import_respect_sync_scope_and_report_per_domain_counts() {
        use crate::storage::Settings;

        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("export.json");

        a.save_rules(vec![
            rule("r-ok", "clean code"),
            rule("r-secret", &format!("token={KEY}")),
        ])
        .unwrap();
        a.save_structures(vec![Structure {
            id: "s1".into(),
            label: "Bug".into(),
            sections: vec!["Repro".into()],
        }])
        .unwrap();
        let mut quick_prompt = QuickPrompt::new("q1", "Incident", "Triage logs", 100);
        quick_prompt.folder_id = Some("f1".into());
        quick_prompt.pin_slot = Some(2);
        a.save_quick(QuickLibrary {
            folders: vec![QuickFolder::new("f1", "Ops", 100)],
            prompts: vec![quick_prompt],
        })
        .unwrap();

        // Export with all domains enabled: verifies per-domain pushed + secret skipping.
        let export_report = a.export_json(&file).unwrap();
        assert_eq!(
            export_report.rules,
            DomainSyncReport {
                pulled: 0,
                pushed: 1,
                skipped_secrets: 1,
            }
        );
        assert_eq!(
            export_report.structures,
            DomainSyncReport {
                pulled: 0,
                pushed: 1,
                skipped_secrets: 0,
            }
        );
        assert_eq!(
            export_report.quick_prompts,
            DomainSyncReport {
                pulled: 0,
                pushed: 2,
                skipped_secrets: 0,
            }
        );
        assert_eq!(export_report.pushed, 4);
        assert_eq!(export_report.skipped_secrets, 1);

        // Import on B with Quick Prompts disabled via Settings.sync_scope.
        b.save_settings(&Settings {
            sync_scope: SyncScope {
                rules: true,
                structures: true,
                quick_prompts: false,
                project_filters: true,
            },
            ..Settings::default()
        })
        .unwrap();
        let import_report = b.import_json(&file).unwrap();
        assert_eq!(import_report.rules.pulled, 1);
        assert_eq!(import_report.structures.pulled, 1);
        assert_eq!(import_report.quick_prompts, DomainSyncReport::default());
        assert!(b.quick().unwrap().prompts.is_empty());
        assert!(b.quick().unwrap().folders.is_empty());

        // Export from A with Quick Prompts disabled excludes quick entries from output file.
        let scoped_export = dir.path().join("export-no-quick.json");
        let scoped_report = a
            .export_json_with_scope(
                &scoped_export,
                SyncScope {
                    rules: true,
                    structures: false,
                    quick_prompts: false,
                    project_filters: false,
                },
            )
            .unwrap();
        assert_eq!(scoped_report.rules.pushed, 1);
        assert_eq!(scoped_report.rules.skipped_secrets, 1);
        assert_eq!(scoped_report.structures, DomainSyncReport::default());
        assert_eq!(scoped_report.quick_prompts, DomainSyncReport::default());
        let parsed: SyncFile =
            serde_json::from_str(&std::fs::read_to_string(&scoped_export).unwrap()).unwrap();
        assert_eq!(parsed.rules.len(), 1);
        assert!(parsed.structures.is_empty());
        assert!(parsed.quick_folders.is_empty());
        assert!(parsed.quick_prompts.is_empty());
    }

    #[test]
    fn disabling_project_filters_skips_local_changes_and_preserves_remote_entries() {
        use crate::storage::Settings;

        let (dir, a) = store();
        let (_d2, b) = store();
        let file = dir.path().join("shared-sync.json");

        a.save_rules(vec![rule("r1", "prefer rustfmt")]).unwrap();
        a.save_project_filters_by_key(
            "c:/repo/remote",
            ProjectFilters {
                always_include: vec!["AGENTS.md".into()],
                exclude_patterns: vec!["dist/**".into()],
                use_default_excludes: true,
            },
        )
        .unwrap();
        a.sync_with_file_at(&file, 1_000).unwrap();

        let local_filters = ProjectFilters {
            always_include: vec!["LOCAL.md".into()],
            exclude_patterns: vec!["target/**".into()],
            use_default_excludes: true,
        };
        b.save_project_filters_by_key("c:/repo/local", local_filters.clone())
            .unwrap();
        b.save_settings(&Settings {
            sync_scope: SyncScope {
                rules: true,
                structures: true,
                quick_prompts: true,
                project_filters: false,
            },
            ..Settings::default()
        })
        .unwrap();

        let report = b.sync_with_file_at(&file, 2_000).unwrap();
        assert_eq!(report.rules.pulled, 1);
        assert_eq!(report.project_filters, DomainSyncReport::default());
        assert_eq!(report.pulled, 1);
        assert_eq!(report.pushed, 0);

        // Local project filters on B are untouched and remote entries are preserved in sync.json.
        let b_map = b.all_project_filters().unwrap();
        assert_eq!(b_map.len(), 1);
        assert_eq!(b_map.get("c:/repo/local"), Some(&local_filters));

        let persisted: SyncFile =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(persisted.project_filters.len(), 1);
        assert_eq!(persisted.project_filters[0].id, "c:/repo/remote");

        // Scoped export/import with project_filters disabled ignores project_filters.
        let export_file = dir.path().join("export-no-filters.json");
        let exp = a
            .export_json_with_scope(
                &export_file,
                SyncScope {
                    rules: true,
                    structures: false,
                    quick_prompts: false,
                    project_filters: false,
                },
            )
            .unwrap();
        assert_eq!(exp.rules.pushed, 1);
        assert_eq!(exp.project_filters, DomainSyncReport::default());
        let parsed: SyncFile =
            serde_json::from_str(&std::fs::read_to_string(&export_file).unwrap()).unwrap();
        assert!(parsed.project_filters.is_empty());

        // Scoped import with only project_filters enabled pulls only project_filters.
        let (_d3, c) = store();
        let imp = c
            .import_json_with_scope_at(
                &file,
                SyncScope {
                    rules: false,
                    structures: false,
                    quick_prompts: false,
                    project_filters: true,
                },
                3_000,
            )
            .unwrap();
        assert_eq!(imp.rules, DomainSyncReport::default());
        assert_eq!(imp.project_filters.pulled, 1);
        assert!(c.rules().unwrap().is_empty());
        assert!(
            c.all_project_filters()
                .unwrap()
                .contains_key("c:/repo/remote")
        );
    }

    #[test]
    fn all_domains_disabled_is_a_noop_without_writing_remote_file() {
        let (dir, a) = store();
        let file = dir.path().join("never-created.json");
        a.save_rules(vec![rule("r1", "test")]).unwrap();
        let report = a
            .sync_with_file_with_scope_at(
                &file,
                SyncScope {
                    rules: false,
                    structures: false,
                    quick_prompts: false,
                    project_filters: false,
                },
                1_000,
            )
            .unwrap();
        assert_eq!(report, SyncReport::default());
        assert!(!file.exists(), "no-op sync should not create remote file");
    }
}
