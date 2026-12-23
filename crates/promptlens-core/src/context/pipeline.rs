//! Pipeline de seleção de arquivos relevantes em 6 estágios:
//! 1. Snapshot rápido de `FileStamp` sob read lock.
//! 2. Validação de `symlink_metadata` fora de qualquer lock (fast-path Git ou varredura completa).
//! 3. Leitura paralela, extração de trigramas e atualização sob write lock.
//! 4. Sondagem limitada de alvos de alta DF sem poluir o `ContentCache`.
//! 5. Carregamento via `ContentCache` e contagem paralela de acertos por linha.
//! 6. Pontuação final, carregamento/redação dos selecionados e montagem dos snippets.

use super::cache::{BgIndexCoordinator, TrigramIndex, extract_trigrams};
use super::probing::{
    LineMatcher, SnippetMatcher, load_and_count_candidates, probe_high_df_targets,
    score_and_build_items,
};
use super::{
    CancellationToken, Cancelled, FileStamp, GitSyncHint, Item, Level, MAX_CONTENT_CACHE_BYTES,
    RelevantCaches, Request, Static, file_stamp_from_meta, files, git, relevance,
};
use aho_corasick::AhoCorasick;
use std::collections::{HashMap, HashSet};
use std::path::Path;
#[cfg(test)]
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};

/// A partir deste número de arquivos sujos (ou deste volume em bytes), a coleta evita
/// construir/atualizar o `TrigramIndex` sincronamente na thread de requisição, usando
/// varredura direta paralela com Aho-Corasick e indexação em segundo plano.
const COLD_SCAN_DIRTY_FILES_THRESHOLD: usize = 128;
const COLD_SCAN_DIRTY_BYTES_THRESHOLD: u64 = 512 * 1024;
const MAX_READ_BYTES: usize = 200_000;

/// Entradas tipadas do pipeline `relevant_files`.
pub(super) struct RelevanceInputs<'a> {
    pub(super) root: &'a Path,
    pub(super) st: &'a Static,
    pub(super) caches: &'a RelevantCaches,
    pub(super) req: &'a Request,
    pub(super) level: Level,
    pub(super) changed: &'a HashSet<String>,
    pub(super) git_sync: Option<&'a GitSyncHint>,
    pub(super) cancel: &'a CancellationToken,
}

struct StampSnapshot {
    stale: Vec<String>,
    known_stamps: Vec<Option<FileStamp>>,
    use_fast_path: bool,
    prev_dirty: HashSet<String>,
    prev_dirty_prefixes: Vec<String>,
    git_state_changed: bool,
    budget_exhausted: bool,
    max_index_bytes: usize,
    force_cold_scan: bool,
}

struct PoolMetadata {
    pool_stamps: Vec<Option<FileStamp>>,
    pool_meta: Vec<Option<(FileStamp, std::fs::Metadata)>>,
    missing: Vec<String>,
    dirty: Vec<(String, FileStamp, std::fs::Metadata)>,
}

pub(super) struct PoolContext<'a> {
    pub(super) pool: &'a [String],
    pub(super) pos: &'a HashMap<&'a str, usize>,
    pub(super) stamps: &'a [Option<FileStamp>],
    pub(super) meta: &'a [Option<(FileStamp, std::fs::Metadata)>],
    pub(super) threads: usize,
}

struct DirtyWork<'a> {
    stale: &'a [String],
    missing: &'a [String],
    dirty: &'a [(String, FileStamp, std::fs::Metadata)],
    git_state_changed: bool,
}

/// Estágio 1: snapshot rápido dos `FileStamp`s conhecidos sob read lock, liberado antes de I/O.
fn snapshot_index_stamps(
    caches: &RelevantCaches,
    pool: &[String],
    pool_pos: &HashMap<&str, usize>,
    git_sync: Option<&GitSyncHint>,
) -> StampSnapshot {
    let idx_guard = if caches.bg_index.is_in_flight() {
        match caches.index.try_read() {
            Ok(guard) => Some(guard),
            Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    } else {
        Some(caches.index.read().unwrap_or_else(|e| e.into_inner()))
    };
    let Some(idx) = idx_guard else {
        return StampSnapshot {
            stale: Vec::new(),
            known_stamps: vec![None; pool.len()],
            use_fast_path: false,
            prev_dirty: HashSet::new(),
            prev_dirty_prefixes: Vec::new(),
            git_state_changed: true,
            budget_exhausted: false,
            max_index_bytes: super::MAX_TRIGRAM_INDEX_BYTES,
            force_cold_scan: true,
        };
    };
    let stale: Vec<String> = idx
        .path_to_id
        .keys()
        .filter(|p| !pool_pos.contains_key(p.as_str()))
        .cloned()
        .collect();
    let known_stamps: Vec<Option<FileStamp>> = pool
        .iter()
        .map(|path| {
            idx.path_to_id
                .get(path)
                .and_then(|id| idx.docs.get(id))
                .map(|d| d.stamp)
        })
        .collect();
    let (use_fast_path, prev_dirty, prev_dirty_prefixes, git_state_changed) = match git_sync {
        Some(hint) => {
            let fp_matches = idx.last_git_fingerprint.as_ref() == Some(&hint.fingerprint);
            let dirty_matches = idx.last_dirty_paths == hint.dirty_paths;
            let prev_dirty = if fp_matches {
                idx.last_dirty_paths.clone()
            } else {
                HashSet::new()
            };
            let prev_prefixes: Vec<String> = prev_dirty
                .iter()
                .filter(|p| p.is_empty() || p.ends_with('/'))
                .cloned()
                .collect();
            (
                fp_matches,
                prev_dirty,
                prev_prefixes,
                !fp_matches || !dirty_matches,
            )
        }
        None => {
            let state_changed =
                idx.last_git_fingerprint.is_some() || !idx.last_dirty_paths.is_empty();
            (false, HashSet::new(), Vec::new(), state_changed)
        }
    };
    StampSnapshot {
        stale,
        known_stamps,
        use_fast_path,
        prev_dirty,
        prev_dirty_prefixes,
        git_state_changed,
        budget_exhausted: idx.budget_exhausted,
        max_index_bytes: idx.max_bytes,
        force_cold_scan: false,
    }
}

/// Estágio 2: verifica `symlink_metadata` fora de qualquer lock.
fn validate_pool_metadata(
    inputs: &RelevanceInputs<'_>,
    pool: &[String],
    snapshot: StampSnapshot,
    threads: usize,
) -> Result<(PoolMetadata, Vec<String>, bool), Cancelled> {
    inputs.cancel.check()?;
    let StampSnapshot {
        stale,
        known_stamps,
        use_fast_path,
        prev_dirty,
        prev_dirty_prefixes,
        git_state_changed,
        ..
    } = snapshot;

    let mut missing: Vec<String> = Vec::new();
    let mut dirty: Vec<(String, FileStamp, std::fs::Metadata)> = Vec::new();
    let mut pool_stamps: Vec<Option<FileStamp>> = Vec::new();
    let mut pool_meta: Vec<Option<(FileStamp, std::fs::Metadata)>> = Vec::new();

    if use_fast_path && let Some(hint) = inputs.git_sync {
        let has_cur_dirty = !hint.dirty_paths.is_empty();
        let has_prev_dirty = !prev_dirty.is_empty();
        let has_cur_prefixes = !hint.untracked_dir_prefixes.is_empty();
        let has_prev_prefixes = !prev_dirty_prefixes.is_empty();

        let mut to_stat: Vec<usize> = Vec::new();
        for (i, (path, &known_stamp)) in pool.iter().zip(known_stamps.iter()).enumerate() {
            let needs_stat = known_stamp.is_none()
                || known_stamp.is_some_and(|s| s.is_symlink)
                || (has_cur_dirty && hint.dirty_paths.contains(path))
                || (has_prev_dirty && prev_dirty.contains(path))
                || (has_cur_prefixes
                    && hint
                        .untracked_dir_prefixes
                        .iter()
                        .any(|prefix| path.starts_with(prefix)))
                || (has_prev_prefixes
                    && prev_dirty_prefixes
                        .iter()
                        .any(|prefix| path.starts_with(prefix)));
            if needs_stat {
                to_stat.push(i);
            }
        }

        pool_stamps = known_stamps;
        pool_meta = vec![None; pool.len()];

        if !to_stat.is_empty() {
            type IndexedMetaResult = (
                usize,
                Option<FileStamp>,
                Option<(FileStamp, std::fs::Metadata)>,
                bool,
                Option<(String, FileStamp, std::fs::Metadata)>,
            );
            let stat_indices = |indices: &[usize]| -> Result<Vec<IndexedMetaResult>, Cancelled> {
                let mut out = Vec::with_capacity(indices.len());
                for &i in indices {
                    inputs.cancel.check()?;
                    let path = &pool[i];
                    let known_stamp = pool_stamps[i];
                    let full = inputs.root.join(path);
                    #[cfg(test)]
                    inputs
                        .caches
                        .stats
                        .stat_calls
                        .fetch_add(1, Ordering::Relaxed);
                    let Ok(meta) = std::fs::symlink_metadata(&full) else {
                        out.push((i, None, None, known_stamp.is_some(), None));
                        continue;
                    };
                    let stamp = file_stamp_from_meta(&meta);
                    let unchanged = !stamp.is_symlink && known_stamp == Some(stamp);
                    if !unchanged {
                        out.push((
                            i,
                            Some(stamp),
                            None,
                            false,
                            Some((path.clone(), stamp, meta)),
                        ));
                    } else {
                        out.push((i, Some(stamp), Some((stamp, meta)), false, None));
                    }
                }
                Ok(out)
            };

            let batches = if to_stat.len() < 64 || threads < 2 {
                vec![stat_indices(&to_stat)]
            } else {
                let chunk_size = to_stat.len().div_ceil(threads);
                std::thread::scope(|scope| {
                    let handles: Vec<_> = to_stat
                        .chunks(chunk_size)
                        .map(|part| scope.spawn(|| stat_indices(part)))
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or(Err(Cancelled)))
                        .collect()
                })
            };

            for batch in batches {
                for (i, stamp, meta_entry, is_missing, dirty_entry) in batch? {
                    pool_stamps[i] = stamp;
                    pool_meta[i] = meta_entry;
                    if is_missing {
                        missing.push(pool[i].clone());
                    }
                    if let Some(d) = dirty_entry {
                        dirty.push(d);
                    }
                }
            }
        }
    } else {
        type MetaBatch = (
            Vec<Option<FileStamp>>,
            Vec<Option<(FileStamp, std::fs::Metadata)>>,
            Vec<String>,
            Vec<(String, FileStamp, std::fs::Metadata)>,
        );
        let stat_chunk =
            |paths: &[String], known: &[Option<FileStamp>]| -> Result<MetaBatch, Cancelled> {
                let mut stamps = Vec::with_capacity(paths.len());
                let mut metas = Vec::with_capacity(paths.len());
                let mut missing = Vec::new();
                let mut dirty = Vec::new();
                for (path, &known_stamp) in paths.iter().zip(known.iter()) {
                    inputs.cancel.check()?;
                    let full = inputs.root.join(path);
                    #[cfg(test)]
                    inputs
                        .caches
                        .stats
                        .stat_calls
                        .fetch_add(1, Ordering::Relaxed);
                    let Ok(meta) = std::fs::symlink_metadata(&full) else {
                        stamps.push(None);
                        metas.push(None);
                        if known_stamp.is_some() {
                            missing.push(path.clone());
                        }
                        continue;
                    };
                    let stamp = file_stamp_from_meta(&meta);
                    stamps.push(Some(stamp));
                    let unchanged = !stamp.is_symlink && known_stamp == Some(stamp);
                    if !unchanged {
                        dirty.push((path.clone(), stamp, meta));
                        metas.push(None);
                    } else {
                        metas.push(Some((stamp, meta)));
                    }
                }
                Ok((stamps, metas, missing, dirty))
            };

        let meta_batches = if pool.len() < 64 || threads < 2 {
            vec![stat_chunk(pool, &known_stamps)]
        } else {
            let chunk_size = pool.len().div_ceil(threads);
            std::thread::scope(|scope| {
                let handles: Vec<_> = pool
                    .chunks(chunk_size)
                    .zip(known_stamps.chunks(chunk_size))
                    .map(|(p_part, k_part)| scope.spawn(|| stat_chunk(p_part, k_part)))
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap_or(Err(Cancelled)))
                    .collect()
            })
        };

        pool_stamps.reserve(pool.len());
        pool_meta.reserve(pool.len());
        for batch in meta_batches {
            let (stamps, metas, m, d) = batch?;
            pool_stamps.extend(stamps);
            pool_meta.extend(metas);
            missing.extend(m);
            dirty.extend(d);
        }
    }

    Ok((
        PoolMetadata {
            pool_stamps,
            pool_meta,
            missing,
            dirty,
        },
        stale,
        git_state_changed,
    ))
}

/// Estágio 3: lê e extrai trigramas dos arquivos alterados em paralelo fora do lock,
/// atualiza `TrigramIndex`/`ContentCache` sob lock curto e consulta candidatos por alvo.
fn index_dirty_files(
    inputs: &RelevanceInputs<'_>,
    work: DirtyWork<'_>,
    targets: &[relevance::Weighted],
    read_cache: &mut HashMap<String, Arc<str>>,
    threads: usize,
) -> Result<Vec<Vec<String>>, Cancelled> {
    let DirtyWork {
        stale,
        missing,
        dirty,
        git_state_changed,
    } = work;
    let mut overflow_paths: Vec<String> = Vec::new();
    type IndexedChunk = Vec<(String, FileStamp, Option<(Arc<str>, Vec<u64>)>)>;
    let dirty_batches: Vec<Result<IndexedChunk, Cancelled>> =
        if dirty.is_empty() {
            Vec::new()
        } else {
            let process_chunk =
            |chunk: &[(String, FileStamp, std::fs::Metadata)]| -> Result<IndexedChunk, Cancelled> {
                let mut out = Vec::with_capacity(chunk.len());
                for (path, stamp, meta) in chunk {
                    inputs.cancel.check()?;
                    #[cfg(test)]
                    inputs.caches.stats.disk_reads.fetch_add(1, Ordering::Relaxed);
                    match inputs
                        .caches
                        .reader
                        .read_text_with_meta(path, meta, MAX_READ_BYTES)
                    {
                        Some(text) => {
                            let tris = extract_trigrams(&text);
                            out.push((path.clone(), *stamp, Some((Arc::<str>::from(text), tris))));
                        }
                        None => out.push((path.clone(), *stamp, None)),
                    }
                }
                Ok(out)
            };

            if dirty.len() < 32 || threads < 2 {
                vec![process_chunk(dirty)]
            } else {
                let chunk_size = dirty.len().div_ceil(threads);
                std::thread::scope(|scope| {
                    let handles: Vec<_> = dirty
                        .chunks(chunk_size)
                        .map(|part| scope.spawn(|| process_chunk(part)))
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or(Err(Cancelled)))
                        .collect()
                })
            }
        };

    if !stale.is_empty() || !missing.is_empty() || !dirty.is_empty() || git_state_changed {
        let mut decoded: IndexedChunk = Vec::with_capacity(dirty.len());
        for batch in dirty_batches {
            decoded.extend(batch?);
        }
        let mut content_updates: Vec<(String, FileStamp, Option<Arc<str>>)> =
            Vec::with_capacity(decoded.len());
        {
            let mut idx = inputs
                .caches
                .index
                .write()
                .unwrap_or_else(|e| e.into_inner());
            for p in stale {
                idx.remove_path(p);
            }
            for p in missing {
                idx.remove_path(p);
            }
            for (path, stamp, loaded) in decoded {
                match loaded {
                    Some((text, tris)) => {
                        #[cfg(test)]
                        inputs
                            .caches
                            .stats
                            .sync_trigram_upserts
                            .fetch_add(1, Ordering::Relaxed);
                        if !idx.upsert_trigrams(path.clone(), stamp, tris) {
                            overflow_paths.push(path.clone());
                        }
                        content_updates.push((path, stamp, Some(text)));
                    }
                    None => {
                        if !stamp.is_symlink {
                            idx.upsert_trigrams(path.clone(), stamp, Vec::new());
                        } else {
                            idx.remove_path(&path);
                        }
                        content_updates.push((path, stamp, None));
                    }
                }
            }
            match inputs.git_sync {
                Some(hint) => {
                    idx.last_git_fingerprint = Some(hint.fingerprint.clone());
                    idx.last_dirty_paths = hint.dirty_paths.clone();
                }
                None => {
                    idx.last_git_fingerprint = None;
                    idx.last_dirty_paths.clear();
                }
            }
        }
        if !stale.is_empty() || !missing.is_empty() || !content_updates.is_empty() {
            let mut cc = inputs
                .caches
                .contents
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for p in stale {
                cc.remove_path(p);
            }
            for p in missing {
                cc.remove_path(p);
            }
            for (path, stamp, loaded) in content_updates {
                match loaded {
                    Some(text) => {
                        cc.insert_raw(path.clone(), stamp, Arc::clone(&text));
                        read_cache.insert(path, text);
                    }
                    None => cc.remove_path(&path),
                }
            }
        }
    }

    let mut per_target_candidates: Vec<Vec<String>> = {
        let idx = inputs
            .caches
            .index
            .read()
            .unwrap_or_else(|e| e.into_inner());
        targets
            .iter()
            .map(|t| idx.query_candidates(&t.word))
            .collect()
    };
    for cands in &mut per_target_candidates {
        if !overflow_paths.is_empty() {
            cands.extend(overflow_paths.iter().cloned());
        }
        cands.sort();
        cands.dedup();
    }
    Ok(per_target_candidates)
}

enum BgIndexItem {
    Preloaded {
        path: String,
        stamp: FileStamp,
        text: Arc<str>,
    },
    PathOnly {
        path: String,
        stamp: FileStamp,
    },
    Unindexable {
        path: String,
        stamp: FileStamp,
    },
}

struct BgBuildParams {
    index: Arc<RwLock<TrigramIndex>>,
    bg: Arc<BgIndexCoordinator>,
    reader: Arc<files::Reader>,
    items: Vec<BgIndexItem>,
    max_index_bytes: usize,
    git_sync_snapshot: Option<(git::GitStateFingerprint, HashSet<String>)>,
}

fn spawn_background_trigram_build(params: BgBuildParams) -> bool {
    if !params.bg.try_start() {
        return false;
    }

    let bg_for_spawn_err = Arc::clone(&params.bg);
    let spawned = std::thread::Builder::new()
        .name("promptlens-trigram-bg".into())
        .spawn(move || {
            struct FinishGuard(Arc<BgIndexCoordinator>);
            impl Drop for FinishGuard {
                fn drop(&mut self) {
                    self.0.finish();
                }
            }
            let _guard = FinishGuard(Arc::clone(&params.bg));

            let mut built = TrigramIndex::with_max_bytes(params.max_index_bytes);
            for item in params.items {
                if params.bg.is_cancelled() {
                    return;
                }
                if built.budget_exhausted
                    && params.max_index_bytes.saturating_sub(built.approx_bytes) < 128
                {
                    break;
                }
                let (path, stamp, tris) = match item {
                    BgIndexItem::Preloaded { path, stamp, text } => {
                        let tris = extract_trigrams(&text);
                        (path, stamp, tris)
                    }
                    BgIndexItem::PathOnly { path, stamp } => {
                        match params.reader.read_text(&path, MAX_READ_BYTES) {
                            Some(loaded) => {
                                if params.bg.is_cancelled() {
                                    return;
                                }
                                (path, stamp, extract_trigrams(&loaded))
                            }
                            None => {
                                if stamp.is_symlink {
                                    continue;
                                }
                                (path, stamp, Vec::new())
                            }
                        }
                    }
                    BgIndexItem::Unindexable { path, stamp } => {
                        if stamp.is_symlink {
                            continue;
                        }
                        (path, stamp, Vec::new())
                    }
                };
                if params.bg.is_cancelled() {
                    return;
                }
                built.upsert_trigrams(path, stamp, tris);
            }

            if params.bg.is_cancelled() {
                return;
            }
            if let Some((fp, dirty_paths)) = params.git_sync_snapshot {
                built.last_git_fingerprint = Some(fp);
                built.last_dirty_paths = dirty_paths;
            }

            let old = {
                let mut idx = params.index.write().unwrap_or_else(|e| e.into_inner());
                if params.bg.is_cancelled() {
                    return;
                }
                std::mem::replace(&mut *idx, built)
            };
            drop(old);
        });

    if spawned.is_err() {
        bg_for_spawn_err.finish();
        return false;
    }
    true
}

/// Caminho a frio: varre o pool em paralelo com Aho-Corasick (alvos ASCII) e `LineMatcher`
/// (alvos Unicode), popula `ContentCache`/`read_cache` e dispara uma única thread de fundo
/// para construir o `TrigramIndex` sem bloquear a requisição atual.
#[expect(
    clippy::too_many_arguments,
    reason = "Mantém o estágio de varredura a frio coeso sem duplicar estruturas de pool"
)]
fn cold_scan_pool(
    inputs: &RelevanceInputs<'_>,
    pool: &[String],
    pool_stamps: &[Option<FileStamp>],
    pool_meta: &[Option<(FileStamp, std::fs::Metadata)>],
    work: DirtyWork<'_>,
    targets: &[relevance::Weighted],
    read_cache: &mut HashMap<String, Arc<str>>,
    threads: usize,
    max_index_bytes: usize,
    can_spawn_bg: bool,
) -> Result<(Vec<Vec<String>>, Vec<LineMatcher>), Cancelled> {
    inputs.cancel.check()?;
    #[cfg(test)]
    inputs
        .caches
        .stats
        .cold_direct_scans
        .fetch_add(1, Ordering::Relaxed);

    debug_assert!(targets.len() <= 8);
    let target_matchers: Vec<LineMatcher> =
        targets.iter().map(|t| LineMatcher::new(&t.word)).collect();

    let mut ascii_patterns: Vec<&str> = Vec::new();
    let mut ascii_target_indices: Vec<usize> = Vec::new();
    let mut unicode_target_indices: Vec<usize> = Vec::new();
    let mut all_ascii_mask: u8 = 0;
    for (ti, t) in targets.iter().enumerate() {
        if t.word.is_ascii() {
            ascii_patterns.push(t.word.as_str());
            ascii_target_indices.push(ti);
            all_ascii_mask |= 1u8 << ti;
        } else {
            unicode_target_indices.push(ti);
        }
    }
    let ac = (!ascii_patterns.is_empty()).then(|| {
        AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .build(&ascii_patterns)
            .unwrap_or_else(|e| panic!("AhoCorasick inválido em relevant_files: {e}"))
    });

    let dirty_meta: HashMap<&str, &std::fs::Metadata> = work
        .dirty
        .iter()
        .map(|(path, _, meta)| (path.as_str(), meta))
        .collect();

    enum ScanWork<'a> {
        Cached {
            pool_idx: usize,
            stamp: FileStamp,
            text: Arc<str>,
        },
        ReadFromDisk {
            pool_idx: usize,
            stamp: FileStamp,
            meta: Option<&'a std::fs::Metadata>,
        },
    }

    let mut scan_work: Vec<ScanWork<'_>> = Vec::with_capacity(pool.len());
    {
        let mut cc = inputs
            .caches
            .contents
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for p in work.stale {
            cc.remove_path(p);
        }
        for p in work.missing {
            cc.remove_path(p);
        }
        for (pool_idx, path) in pool.iter().enumerate() {
            inputs.cancel.check()?;
            let Some(stamp) = pool_stamps.get(pool_idx).copied().flatten() else {
                continue;
            };
            if let Some(text) = cc.get_raw(path, stamp) {
                scan_work.push(ScanWork::Cached {
                    pool_idx,
                    stamp,
                    text,
                });
            } else {
                let meta = dirty_meta.get(path.as_str()).copied().or_else(|| {
                    pool_meta
                        .get(pool_idx)
                        .and_then(Option::as_ref)
                        .map(|(_, m)| m)
                });
                scan_work.push(ScanWork::ReadFromDisk {
                    pool_idx,
                    stamp,
                    meta,
                });
            }
        }
    }

    enum ScanOutcome {
        Loaded {
            pool_idx: usize,
            stamp: FileStamp,
            mask: u8,
            text: Arc<str>,
            from_disk: bool,
        },
        Unreadable {
            pool_idx: usize,
            stamp: FileStamp,
        },
    }

    let scan_chunk = |chunk: &[ScanWork<'_>]| -> Result<Vec<ScanOutcome>, Cancelled> {
        let mut out = Vec::with_capacity(chunk.len());
        for item in chunk {
            inputs.cancel.check()?;
            let (pool_idx, stamp, text, from_disk) = match item {
                ScanWork::Cached {
                    pool_idx,
                    stamp,
                    text,
                } => (*pool_idx, *stamp, Arc::clone(text), false),
                ScanWork::ReadFromDisk {
                    pool_idx,
                    stamp,
                    meta,
                } => {
                    #[cfg(test)]
                    inputs
                        .caches
                        .stats
                        .disk_reads
                        .fetch_add(1, Ordering::Relaxed);
                    let path = &pool[*pool_idx];
                    let text_opt = match meta {
                        Some(m) => {
                            inputs
                                .caches
                                .reader
                                .read_text_with_meta(path, m, MAX_READ_BYTES)
                        }
                        None => inputs.caches.reader.read_text(path, MAX_READ_BYTES),
                    };
                    match text_opt {
                        Some(t) => (*pool_idx, *stamp, Arc::<str>::from(t), true),
                        None => {
                            out.push(ScanOutcome::Unreadable {
                                pool_idx: *pool_idx,
                                stamp: *stamp,
                            });
                            continue;
                        }
                    }
                }
            };

            let mut mask = 0u8;
            if let Some(ac) = &ac {
                for mat in ac.find_overlapping_iter(text.as_ref()) {
                    let ti = ascii_target_indices[mat.pattern().as_usize()];
                    mask |= 1u8 << ti;
                    if mask == all_ascii_mask {
                        break;
                    }
                }
            }
            for &ti in &unicode_target_indices {
                if target_matchers[ti].matches(&text) {
                    mask |= 1u8 << ti;
                }
            }
            out.push(ScanOutcome::Loaded {
                pool_idx,
                stamp,
                mask,
                text,
                from_disk,
            });
        }
        Ok(out)
    };

    let batches: Vec<Result<Vec<ScanOutcome>, Cancelled>> = if scan_work.len() < 32 || threads < 2 {
        vec![scan_chunk(&scan_work)]
    } else {
        let chunk_size = scan_work.len().div_ceil(threads);
        std::thread::scope(|scope| {
            let handles: Vec<_> = scan_work
                .chunks(chunk_size)
                .map(|part| scope.spawn(|| scan_chunk(part)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or(Err(Cancelled)))
                .collect()
        })
    };

    let mut per_target_candidates: Vec<Vec<String>> = vec![Vec::new(); targets.len()];
    let mut disk_updates: Vec<(String, FileStamp, Option<Arc<str>>)> = Vec::new();
    let should_prepare_bg = can_spawn_bg
        && !inputs.caches.bg_index.is_in_flight()
        && !inputs.caches.bg_index.is_cancelled();
    let mut bg_items: Vec<BgIndexItem> = if should_prepare_bg {
        Vec::with_capacity(scan_work.len())
    } else {
        Vec::new()
    };
    let mut bg_preloaded_bytes: usize = 0;

    for batch in batches {
        for outcome in batch? {
            match outcome {
                ScanOutcome::Loaded {
                    pool_idx,
                    stamp,
                    mask,
                    text,
                    from_disk,
                } => {
                    let path = &pool[pool_idx];
                    if mask != 0 {
                        for (ti, cands) in per_target_candidates.iter_mut().enumerate() {
                            if (mask & (1u8 << ti)) != 0 {
                                cands.push(path.clone());
                            }
                        }
                        read_cache.insert(path.clone(), Arc::clone(&text));
                    }
                    if from_disk {
                        disk_updates.push((path.clone(), stamp, Some(Arc::clone(&text))));
                    }
                    if should_prepare_bg {
                        if bg_preloaded_bytes.saturating_add(text.len()) <= MAX_CONTENT_CACHE_BYTES
                        {
                            bg_preloaded_bytes += text.len();
                            bg_items.push(BgIndexItem::Preloaded {
                                path: path.clone(),
                                stamp,
                                text,
                            });
                        } else {
                            bg_items.push(BgIndexItem::PathOnly {
                                path: path.clone(),
                                stamp,
                            });
                        }
                    }
                }
                ScanOutcome::Unreadable { pool_idx, stamp } => {
                    let path = &pool[pool_idx];
                    disk_updates.push((path.clone(), stamp, None));
                    if should_prepare_bg && !stamp.is_symlink {
                        bg_items.push(BgIndexItem::Unindexable {
                            path: path.clone(),
                            stamp,
                        });
                    }
                }
            }
        }
    }

    if !disk_updates.is_empty() {
        let mut cc = inputs
            .caches
            .contents
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for (path, stamp, loaded) in disk_updates {
            match loaded {
                Some(text) => {
                    cc.insert_raw(path, stamp, text);
                }
                None => cc.remove_path(&path),
            }
        }
    }

    if should_prepare_bg && !bg_items.is_empty() {
        let git_sync_snapshot = inputs
            .git_sync
            .map(|hint| (hint.fingerprint.clone(), hint.dirty_paths.clone()));
        let spawned = spawn_background_trigram_build(BgBuildParams {
            index: Arc::clone(&inputs.caches.index),
            bg: Arc::clone(&inputs.caches.bg_index),
            reader: Arc::clone(&inputs.caches.reader),
            items: bg_items,
            max_index_bytes,
            git_sync_snapshot,
        });
        #[cfg(test)]
        if spawned {
            inputs
                .caches
                .stats
                .bg_index_spawns
                .fetch_add(1, Ordering::Relaxed);
        }
        let _ = spawned;
    }

    for cands in &mut per_target_candidates {
        cands.sort();
        cands.dedup();
    }
    Ok((per_target_candidates, target_matchers))
}

/// Arquivos relevantes por palavra-chave (Deep: 6, Max: 10), com índice incremental de
/// trigramas, checagem de metadados sem lock exclusivo, cache LRU de conteúdo/redação
/// validado por `FileStamp` e redação paralela limitada.
pub(super) fn relevant_files(inputs: RelevanceInputs<'_>) -> Result<(Vec<Item>, usize), Cancelled> {
    let cap_n = inputs.level.relevant_files();
    let keywords = relevance::weighted_keywords(&inputs.req.prompt, 12);
    if cap_n == 0 || (keywords.is_empty() && inputs.changed.is_empty()) {
        return Ok((Vec::new(), 0));
    }

    let included: HashSet<String> = inputs
        .st
        .rules
        .iter()
        .chain(&inputs.st.specs)
        .chain(&inputs.st.extras)
        .filter_map(|i| i.id.split_once(':').map(|(_, p)| p.to_string()))
        .chain(inputs.st.capabilities.iter().map(|c| c.path.clone()))
        .collect();
    let pool: Vec<String> = inputs
        .st
        .files
        .iter()
        .filter(|f| relevance::is_candidate(f) && !included.contains(*f))
        .cloned()
        .collect();

    let targets = relevance::grep_targets(&keywords);
    let mut per_word: Vec<(relevance::Weighted, HashMap<String, usize>)> = targets
        .iter()
        .map(|t| (t.clone(), HashMap::new()))
        .collect();

    let mut read_cache: HashMap<String, Arc<str>> = HashMap::new();
    let pool_pos: HashMap<&str, usize> = pool
        .iter()
        .enumerate()
        .map(|(i, p)| (p.as_str(), i))
        .collect();
    let mut pool_stamps: Vec<Option<FileStamp>> = Vec::new();
    let mut pool_meta: Vec<Option<(FileStamp, std::fs::Metadata)>> = Vec::new();
    let mut target_matchers: Vec<LineMatcher> = Vec::new();

    let threads = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .min(8);

    if !targets.is_empty() {
        let snapshot = snapshot_index_stamps(inputs.caches, &pool, &pool_pos, inputs.git_sync);
        let budget_exhausted = snapshot.budget_exhausted;
        let max_index_bytes = snapshot.max_index_bytes;
        let force_cold_scan = snapshot.force_cold_scan;
        let (meta, stale, git_state_changed) =
            validate_pool_metadata(&inputs, &pool, snapshot, threads)?;
        pool_stamps = meta.pool_stamps;
        pool_meta = meta.pool_meta;

        let dirty_bytes: u64 = meta
            .dirty
            .iter()
            .map(|(_, s, _)| s.len.min(MAX_READ_BYTES as u64))
            .sum();
        let use_cold_scan = force_cold_scan
            || meta.dirty.len() >= COLD_SCAN_DIRTY_FILES_THRESHOLD
            || dirty_bytes >= COLD_SCAN_DIRTY_BYTES_THRESHOLD;

        let per_target_candidates = if use_cold_scan {
            let can_spawn_bg = !budget_exhausted || !stale.is_empty();
            let (cands, matchers) = cold_scan_pool(
                &inputs,
                &pool,
                &pool_stamps,
                &pool_meta,
                DirtyWork {
                    stale: &stale,
                    missing: &meta.missing,
                    dirty: &meta.dirty,
                    git_state_changed,
                },
                &targets,
                &mut read_cache,
                threads,
                max_index_bytes,
                can_spawn_bg,
            )?;
            target_matchers = matchers;
            cands
        } else {
            index_dirty_files(
                &inputs,
                DirtyWork {
                    stale: &stale,
                    missing: &meta.missing,
                    dirty: &meta.dirty,
                    git_state_changed,
                },
                &targets,
                &mut read_cache,
                threads,
            )?
        };

        if per_target_candidates.iter().any(|c| !c.is_empty()) {
            debug_assert!(targets.len() <= 8);
            if target_matchers.is_empty() {
                target_matchers = targets.iter().map(|t| LineMatcher::new(&t.word)).collect();
            }
            let pool_ctx = PoolContext {
                pool: &pool,
                pos: &pool_pos,
                stamps: &pool_stamps,
                meta: &pool_meta,
                threads,
            };

            let probe = probe_high_df_targets(
                &inputs,
                per_target_candidates,
                &target_matchers,
                &pool_ctx,
                &mut read_cache,
            )?;

            load_and_count_candidates(
                &inputs,
                probe,
                &target_matchers,
                &pool_ctx,
                &mut read_cache,
                &mut per_word,
            )?;
        }
    }

    let snippet_matcher = SnippetMatcher::new(&keywords, &targets, target_matchers);
    let pool_ctx = PoolContext {
        pool: &pool,
        pos: &pool_pos,
        stamps: &pool_stamps,
        meta: &pool_meta,
        threads,
    };
    score_and_build_items(
        &inputs,
        &pool_ctx,
        &keywords,
        &per_word,
        &snippet_matcher,
        &mut read_cache,
        cap_n,
    )
}
