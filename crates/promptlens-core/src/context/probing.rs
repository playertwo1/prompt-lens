//! Estágios 4–6 do pipeline de relevância: sondagem de alta DF, carregamento via
//! `ContentCache`, contagem paralela de acertos e pontuação/montagem de snippets.

use super::cache::RedactedContent;
use super::compress;
use super::pipeline::{PoolContext, RelevanceInputs};
use super::{
    CancellationToken, Cancelled, FileStamp, Item, RelevantCaches, file_stamp_from_meta, files,
    relevance,
};
use crate::context::secrets::redact_file_with_entries;
use regex::{Regex, RegexBuilder};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::Ordering;

/// Recorta o trecho a partir do texto já mascarado (ou bruto quando `mask_secrets == false`).
/// O chamador garante o invariante de mascarar o arquivo INTEIRO antes de recortar o trecho:
/// uma janela isolada perde o contexto (nome da variável linhas acima, cauda de chave privada
/// sem cabeçalho).
pub(super) fn snippet_from_text(text: &str, matcher: &SnippetMatcher, max_chars: usize) -> String {
    let hits: Vec<usize> = if matcher.is_empty() {
        Vec::new()
    } else {
        text.lines()
            .enumerate()
            .filter(|(_, l)| matcher.matches_line(l))
            .map(|(i, _)| i + 1)
            .take(6)
            .collect()
    };
    files::snippet(text, &hits, max_chars)
}

fn find_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> Option<usize> {
    let n = needle_lower.len();
    if n == 0 {
        return Some(0);
    }
    if haystack.len() < n {
        return None;
    }
    let first_lower = needle_lower[0];
    let first_upper = first_lower.to_ascii_uppercase();
    let rest = &needle_lower[1..];
    let limit = haystack.len() - n + 1;
    let mut pos = 0;
    while pos < limit {
        let search = &haystack[pos..limit];
        let rel = if first_lower == first_upper {
            memchr::memchr(first_lower, search)
        } else {
            memchr::memchr2(first_lower, first_upper, search)
        };
        let offset = rel?;
        let idx = pos + offset;
        if haystack[idx + 1..idx + n].eq_ignore_ascii_case(rest) {
            return Some(idx);
        }
        pos = idx + 1;
    }
    None
}

fn contains_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> bool {
    find_ascii_ci(haystack, needle_lower).is_some()
}

pub(super) enum LineMatcher {
    Ascii(Vec<u8>),
    Unicode { re: Regex, has_line_break: bool },
}

impl LineMatcher {
    pub(super) fn new(word: &str) -> Self {
        if word.is_ascii() {
            Self::Ascii(
                word.as_bytes()
                    .iter()
                    .map(|b| b.to_ascii_lowercase())
                    .collect(),
            )
        } else {
            let re = RegexBuilder::new(&regex::escape(word))
                .case_insensitive(true)
                .build()
                .unwrap_or_else(|e| panic!("Regex inválida em relevant_files: {e}"));
            Self::Unicode {
                re,
                has_line_break: word.contains(['\n', '\r']),
            }
        }
    }

    pub(super) fn matches(&self, text: &str) -> bool {
        match self {
            Self::Ascii(needle) => contains_ascii_ci(text.as_bytes(), needle),
            Self::Unicode { re, .. } => re.is_match(text),
        }
    }

    pub(super) fn count_matching_lines(&self, text: &str) -> usize {
        match self {
            Self::Ascii(needle) => {
                if needle.is_empty() {
                    return text.lines().count();
                }
                if needle.contains(&b'\n') || needle.contains(&b'\r') {
                    return 0;
                }
                let bytes = text.as_bytes();
                let mut pos = 0;
                let mut count = 0;
                while pos < bytes.len() {
                    let Some(rel) = find_ascii_ci(&bytes[pos..], needle) else {
                        break;
                    };
                    count += 1;
                    let after_match = pos + rel + needle.len();
                    match memchr::memchr(b'\n', &bytes[after_match..]) {
                        Some(nl_rel) => pos = after_match + nl_rel + 1,
                        None => break,
                    }
                }
                count
            }
            Self::Unicode { re, has_line_break } => {
                if *has_line_break {
                    return 0;
                }
                let bytes = text.as_bytes();
                let mut pos = 0;
                let mut count = 0;
                while pos < bytes.len() {
                    let Some(m) = re.find(&text[pos..]) else {
                        break;
                    };
                    count += 1;
                    let after_match = pos + m.end();
                    match memchr::memchr(b'\n', &bytes[after_match..]) {
                        Some(nl_rel) => pos = after_match + nl_rel + 1,
                        None => break,
                    }
                }
                count
            }
        }
    }
}

pub(super) struct SnippetMatcher {
    matchers: Vec<LineMatcher>,
}

impl SnippetMatcher {
    pub(super) fn new(
        keywords: &[relevance::Weighted],
        targets: &[relevance::Weighted],
        target_matchers: Vec<LineMatcher>,
    ) -> Self {
        let mut reusable: HashMap<&str, LineMatcher> = targets
            .iter()
            .zip(target_matchers)
            .map(|(t, m)| (t.word.as_str(), m))
            .collect();
        let matchers = keywords
            .iter()
            .filter(|k| !k.word.contains('/'))
            .map(|k| {
                reusable
                    .remove(k.word.as_str())
                    .unwrap_or_else(|| LineMatcher::new(&k.word))
            })
            .collect();
        Self { matchers }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.matchers.is_empty()
    }

    pub(super) fn matches_line(&self, line: &str) -> bool {
        self.matchers.iter().any(|m| m.matches(line))
    }
}

type LoadedChunk = Vec<(String, Option<FileStamp>, Arc<str>)>;

pub(super) struct ProbeResult {
    candidate_masks: BTreeMap<String, u8>,
    probe_cache: ProbeCache,
}

fn load_missing_files(
    missing: &[(String, Option<usize>)],
    caches: &RelevantCaches,
    pool_ctx: &PoolContext<'_>,
    cancel: &CancellationToken,
) -> Result<LoadedChunk, Cancelled> {
    if missing.is_empty() {
        return Ok(Vec::new());
    }
    let load_chunk = |part: &[(String, Option<usize>)]| -> Result<LoadedChunk, Cancelled> {
        let mut loaded = Vec::with_capacity(part.len());
        for (path, idx_opt) in part {
            cancel.check()?;
            #[cfg(test)]
            caches.stats.disk_reads.fetch_add(1, Ordering::Relaxed);
            let meta_entry = idx_opt.and_then(|i| pool_ctx.meta.get(i).and_then(Option::as_ref));
            let (stamp_opt, text_opt) = match meta_entry {
                Some((stamp, meta)) => (
                    Some(*stamp),
                    caches.reader.read_text_with_meta(path, meta, 200_000),
                ),
                None => (
                    idx_opt.and_then(|i| pool_ctx.stamps.get(i).copied().flatten()),
                    caches.reader.read_text(path, 200_000),
                ),
            };
            if let Some(text) = text_opt {
                loaded.push((path.clone(), stamp_opt, Arc::<str>::from(text)));
            }
        }
        Ok(loaded)
    };
    let batches = if missing.len() < 32 || pool_ctx.threads < 2 {
        vec![load_chunk(missing)]
    } else {
        let chunk = missing.len().div_ceil(pool_ctx.threads);
        std::thread::scope(|scope| {
            let handles: Vec<_> = missing
                .chunks(chunk)
                .map(|part| scope.spawn(|| load_chunk(part)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or(Err(Cancelled)))
                .collect()
        })
    };
    let mut out = Vec::with_capacity(missing.len());
    for b in batches {
        out.extend(b?);
    }
    Ok(out)
}

type ProbeCache = HashMap<String, (Option<FileStamp>, Arc<str>)>;

/// Estágio 4: sonda alvos acima de `max_df` em lotes limitados com cache efêmero,
/// construindo `candidate_masks` sem poluir o `ContentCache`.
pub(super) fn probe_high_df_targets(
    inputs: &RelevanceInputs<'_>,
    per_target_candidates: Vec<Vec<String>>,
    matchers: &[LineMatcher],
    pool_ctx: &PoolContext<'_>,
    read_cache: &mut HashMap<String, Arc<str>>,
) -> Result<ProbeResult, Cancelled> {
    const PROBE_BATCH_SIZE: usize = 64;
    const MAX_PROBE_CACHE_BYTES: usize = 4 * 1024 * 1024;
    let max_df = relevance::max_content_df(inputs.st.files.len());
    let mut probe_cache: ProbeCache = HashMap::new();
    let mut probe_cache_bytes: usize = 0;

    let mut candidate_masks: BTreeMap<String, u8> = BTreeMap::new();
    for (ti, cands) in per_target_candidates.into_iter().enumerate() {
        if cands.is_empty() {
            continue;
        }
        let bit = 1u8 << ti;
        if cands.len() <= max_df {
            for path in cands {
                *candidate_masks.entry(path).or_insert(0) |= bit;
            }
            continue;
        }

        let matcher = &matchers[ti];
        let mut verified: Vec<String> = Vec::new();
        let mut probe_hits: Vec<(String, Option<FileStamp>, Arc<str>, bool)> = Vec::new();
        let mut cursor = 0usize;
        let mut exceeded = false;

        while cursor < cands.len() {
            let remaining_needed = (max_df + 1).saturating_sub(verified.len());
            if remaining_needed == 0 {
                exceeded = true;
                break;
            }
            let batch_end = (cursor + remaining_needed.min(PROBE_BATCH_SIZE)).min(cands.len());
            let batch = &cands[cursor..batch_end];
            cursor = batch_end;

            let mut in_memory: Vec<(String, Option<FileStamp>, Arc<str>, bool)> = Vec::new();
            let mut batch_misses: Vec<(String, Option<usize>)> = Vec::new();
            {
                let mut cc = inputs
                    .caches
                    .contents
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                for path in batch {
                    inputs.cancel.check()?;
                    if let Some(text) = read_cache.get(path) {
                        in_memory.push((path.clone(), None, Arc::clone(text), false));
                        continue;
                    }
                    if let Some((stamp_opt, text)) = probe_cache.get(path) {
                        in_memory.push((path.clone(), *stamp_opt, Arc::clone(text), true));
                        continue;
                    }
                    let idx_opt = pool_ctx.pos.get(path.as_str()).copied();
                    if let Some(i) = idx_opt
                        && let Some(stamp) = pool_ctx.stamps.get(i).copied().flatten()
                        && let Some(cached) = cc.get_raw(path, stamp)
                    {
                        in_memory.push((path.clone(), Some(stamp), cached, false));
                        continue;
                    }
                    batch_misses.push((path.clone(), idx_opt));
                }
            }

            for (path, stamp_opt, text, from_disk) in in_memory {
                inputs.cancel.check()?;
                if matcher.matches(&text) {
                    verified.push(path.clone());
                    probe_hits.push((path, stamp_opt, text, from_disk));
                    if verified.len() > max_df {
                        exceeded = true;
                        break;
                    }
                }
            }
            if exceeded {
                break;
            }

            if !batch_misses.is_empty() {
                let loaded =
                    load_missing_files(&batch_misses, inputs.caches, pool_ctx, inputs.cancel)?;
                for (path, stamp_opt, text) in loaded {
                    inputs.cancel.check()?;
                    if probe_cache_bytes.saturating_add(text.len()) <= MAX_PROBE_CACHE_BYTES
                        && !probe_cache.contains_key(&path)
                    {
                        probe_cache_bytes += text.len();
                        probe_cache.insert(path.clone(), (stamp_opt, Arc::clone(&text)));
                    }
                    if matcher.matches(&text) {
                        verified.push(path.clone());
                        probe_hits.push((path, stamp_opt, text, true));
                        if verified.len() > max_df {
                            exceeded = true;
                            break;
                        }
                    }
                }
                if exceeded {
                    break;
                }
            }
        }

        if !exceeded && !verified.is_empty() {
            let mut disk_survivors: Vec<(String, FileStamp, Arc<str>)> = Vec::new();
            for (path, stamp_opt, text, from_disk) in probe_hits {
                if from_disk && let Some(stamp) = stamp_opt {
                    disk_survivors.push((path.clone(), stamp, Arc::clone(&text)));
                }
                read_cache.entry(path).or_insert(text);
            }
            if !disk_survivors.is_empty() {
                let mut cc = inputs
                    .caches
                    .contents
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                for (path, stamp, text) in disk_survivors {
                    cc.insert_raw(path, stamp, text);
                }
            }
            for path in verified {
                *candidate_masks.entry(path).or_insert(0) |= bit;
            }
        }
    }

    Ok(ProbeResult {
        candidate_masks,
        probe_cache,
    })
}

/// Estágio 5: reaproveita textos do `ContentCache`, carrega faltantes em paralelo e
/// conta linhas correspondentes em paralelo para preencher `per_word`.
pub(super) fn load_and_count_candidates(
    inputs: &RelevanceInputs<'_>,
    probe: ProbeResult,
    matchers: &[LineMatcher],
    pool_ctx: &PoolContext<'_>,
    read_cache: &mut HashMap<String, Arc<str>>,
    per_word: &mut [(relevance::Weighted, HashMap<String, usize>)],
) -> Result<(), Cancelled> {
    let ProbeResult {
        candidate_masks,
        mut probe_cache,
    } = probe;
    if candidate_masks.is_empty() {
        return Ok(());
    }
    let candidates: Vec<(String, u8)> = candidate_masks.into_iter().collect();

    let mut missing_reads: Vec<(String, Option<usize>)> = Vec::new();
    {
        let mut cc = inputs
            .caches
            .contents
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for (path, _) in &candidates {
            if read_cache.contains_key(path) {
                continue;
            }
            if let Some((stamp_opt, text)) = probe_cache.remove(path) {
                if let Some(st) = stamp_opt {
                    cc.insert_raw(path.clone(), st, Arc::clone(&text));
                }
                read_cache.insert(path.clone(), text);
                continue;
            }
            let idx_opt = pool_ctx.pos.get(path.as_str()).copied();
            if let Some(i) = idx_opt
                && let Some(stamp) = pool_ctx.stamps.get(i).copied().flatten()
                && let Some(cached) = cc.get_raw(path, stamp)
            {
                read_cache.insert(path.clone(), cached);
                continue;
            }
            missing_reads.push((path.clone(), idx_opt));
        }
    }

    if !missing_reads.is_empty() {
        let freshly_loaded =
            load_missing_files(&missing_reads, inputs.caches, pool_ctx, inputs.cancel)?;
        let mut cc = inputs
            .caches
            .contents
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for (p, stamp_opt, t) in freshly_loaded {
            if let Some(st) = stamp_opt {
                cc.insert_raw(p.clone(), st, Arc::clone(&t));
            }
            read_cache.insert(p, t);
        }
    }

    type FileHitCounts = (String, Vec<(usize, usize)>);
    let count_chunk = |part: &[(String, u8)]| -> Result<Vec<FileHitCounts>, Cancelled> {
        let mut out = Vec::new();
        for (path, mask) in part {
            inputs.cancel.check()?;
            let Some(text) = read_cache.get(path) else {
                continue;
            };
            let mut hits = Vec::new();
            for (ti, m) in matchers.iter().enumerate() {
                if (*mask & (1u8 << ti)) == 0 {
                    continue;
                }
                let count = m.count_matching_lines(text);
                if count > 0 {
                    hits.push((ti, count));
                }
            }
            if !hits.is_empty() {
                out.push((path.clone(), hits));
            }
        }
        Ok(out)
    };

    let results = if candidates.len() < 64 || pool_ctx.threads < 2 {
        vec![count_chunk(&candidates)]
    } else {
        let chunk = candidates.len().div_ceil(pool_ctx.threads);
        std::thread::scope(|scope| {
            let handles: Vec<_> = candidates
                .chunks(chunk)
                .map(|part| scope.spawn(|| count_chunk(part)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or(Err(Cancelled)))
                .collect()
        })
    };

    for r in results {
        for (path, hits) in r? {
            for (ti, n) in hits {
                per_word[ti].1.insert(path.clone(), n);
            }
        }
    }
    Ok(())
}

/// Estágio 6: pontua candidatos (conteúdo + fallback de nome/git), carrega e redige os
/// `cap_n` melhores fora de lock e monta os itens finais.
pub(super) fn score_and_build_items(
    inputs: &RelevanceInputs<'_>,
    pool_ctx: &PoolContext<'_>,
    keywords: &[relevance::Weighted],
    per_word: &[(relevance::Weighted, HashMap<String, usize>)],
    snippet_matcher: &SnippetMatcher,
    read_cache: &mut HashMap<String, Arc<str>>,
    cap_n: usize,
) -> Result<(Vec<Item>, usize), Cancelled> {
    let content = relevance::content_scores(per_word, inputs.st.files.len());
    let scored = relevance::score_files(
        pool_ctx.pool,
        keywords,
        &content,
        inputs.changed,
        relevance::prompt_mentions_tests(&inputs.req.prompt),
    );

    let top: Vec<_> = scored.into_iter().take(cap_n).collect();
    let mask_secrets = inputs.req.options.mask_secrets;
    let compress_code = inputs.req.options.compress_code;

    let mut top_meta: Vec<(Option<FileStamp>, Option<std::fs::Metadata>, Option<usize>)> =
        Vec::with_capacity(top.len());
    for s in &top {
        inputs.cancel.check()?;
        let idx_opt = pool_ctx.pos.get(s.path.as_str()).copied();
        if let Some(i) = idx_opt
            && let Some(st) = pool_ctx.stamps.get(i).copied().flatten()
        {
            top_meta.push((Some(st), None, Some(i)));
        } else if let Ok(meta) = std::fs::symlink_metadata(inputs.root.join(&s.path)) {
            let st = file_stamp_from_meta(&meta);
            top_meta.push((Some(st), Some(meta), idx_opt));
        } else {
            top_meta.push((None, None, idx_opt));
        }
    }

    enum PreparedFile {
        Raw(Arc<str>),
        Redacted(RedactedContent),
    }

    struct MissWork {
        slot_idx: usize,
        path: String,
        stamp: Option<FileStamp>,
        meta: Option<std::fs::Metadata>,
        pool_idx: Option<usize>,
        raw: Option<Arc<str>>,
    }

    let mut slots: Vec<Option<PreparedFile>> = (0..top.len()).map(|_| None).collect();
    let mut slot_stamps: Vec<Option<FileStamp>> = vec![None; top.len()];
    let mut misses: Vec<MissWork> = Vec::new();
    {
        let mut cc = inputs
            .caches
            .contents
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for (slot_idx, (s, (stamp, meta, pool_idx))) in top.iter().zip(top_meta).enumerate() {
            slot_stamps[slot_idx] = stamp;
            if mask_secrets {
                if let Some(st) = stamp
                    && let Some(red) = cc.get_redacted(&s.path, st)
                {
                    slots[slot_idx] = Some(PreparedFile::Redacted(red));
                    continue;
                }
                let raw = read_cache
                    .remove(&s.path)
                    .or_else(|| stamp.and_then(|st| cc.get_raw(&s.path, st)));
                misses.push(MissWork {
                    slot_idx,
                    path: s.path.clone(),
                    stamp,
                    meta,
                    pool_idx,
                    raw,
                });
            } else {
                let raw = read_cache
                    .remove(&s.path)
                    .or_else(|| stamp.and_then(|st| cc.get_raw(&s.path, st)));
                match raw {
                    Some(text) => slots[slot_idx] = Some(PreparedFile::Raw(text)),
                    None => misses.push(MissWork {
                        slot_idx,
                        path: s.path.clone(),
                        stamp,
                        meta,
                        pool_idx,
                        raw: None,
                    }),
                }
            }
        }
    }

    if !misses.is_empty() {
        struct MissResult {
            slot_idx: usize,
            path: String,
            stamp: Option<FileStamp>,
            raw: Arc<str>,
            redacted: Option<RedactedContent>,
        }

        let process_miss_chunk = |chunk: &[MissWork]| -> Result<Vec<MissResult>, Cancelled> {
            let mut out = Vec::with_capacity(chunk.len());
            for work in chunk {
                inputs.cancel.check()?;
                let raw = match &work.raw {
                    Some(text) => Arc::clone(text),
                    None => {
                        #[cfg(test)]
                        inputs
                            .caches
                            .stats
                            .disk_reads
                            .fetch_add(1, Ordering::Relaxed);
                        let meta_ref = work.meta.as_ref().or_else(|| {
                            work.pool_idx
                                .and_then(|i| pool_ctx.meta.get(i).and_then(Option::as_ref))
                                .map(|(_, m)| m)
                        });
                        let text = match meta_ref {
                            Some(meta) => inputs
                                .caches
                                .reader
                                .read_text_with_meta(&work.path, meta, 200_000),
                            None => inputs.caches.reader.read_text(&work.path, 200_000),
                        };
                        match text {
                            Some(t) => Arc::from(t),
                            None => continue,
                        }
                    }
                };
                let redacted = if mask_secrets {
                    #[cfg(test)]
                    inputs
                        .caches
                        .stats
                        .redactions
                        .fetch_add(1, Ordering::Relaxed);
                    let report = redact_file_with_entries(&work.path, &raw);
                    Some(RedactedContent {
                        text: Arc::from(report.text),
                        count: report.count,
                        entries: Arc::from(report.entries),
                    })
                } else {
                    None
                };
                out.push(MissResult {
                    slot_idx: work.slot_idx,
                    path: work.path.clone(),
                    stamp: work.stamp,
                    raw,
                    redacted,
                });
            }
            Ok(out)
        };

        let threads = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .min(8)
            .min(misses.len());
        let batches: Vec<Result<Vec<MissResult>, Cancelled>> = if misses.len() <= 1 || threads < 2 {
            vec![process_miss_chunk(&misses)]
        } else {
            let chunk_size = misses.len().div_ceil(threads);
            std::thread::scope(|scope| {
                let handles: Vec<_> = misses
                    .chunks(chunk_size)
                    .map(|part| scope.spawn(|| process_miss_chunk(part)))
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap_or(Err(Cancelled)))
                    .collect()
            })
        };

        let mut resolved = Vec::with_capacity(misses.len());
        for batch in batches {
            resolved.extend(batch?);
        }

        {
            let mut cc = inputs
                .caches
                .contents
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for res in resolved {
                if let Some(st) = res.stamp {
                    match &res.redacted {
                        Some(red) => {
                            cc.upsert_redacted(res.path, st, Arc::clone(&res.raw), red.clone());
                        }
                        None => {
                            cc.insert_raw(res.path, st, Arc::clone(&res.raw));
                        }
                    }
                }
                slots[res.slot_idx] = Some(match res.redacted {
                    Some(red) => PreparedFile::Redacted(red),
                    None => PreparedFile::Raw(res.raw),
                });
            }
        }
    }

    let mut items = Vec::new();
    let mut masked = 0usize;
    let max_snippet_chars = inputs.level.snippet_chars();
    for ((s, prepared), stamp) in top.into_iter().zip(slots).zip(slot_stamps) {
        inputs.cancel.check()?;
        let Some(prepared) = prepared else {
            continue;
        };
        let (full_text, m, entries, is_redacted): (Arc<str>, usize, Vec<_>, bool) = match prepared {
            PreparedFile::Redacted(red) => (red.text, red.count, red.entries.to_vec(), true),
            PreparedFile::Raw(raw) => (raw, 0, Vec::new(), false),
        };
        let (body, did_compress) = if compress_code {
            let cached = stamp.and_then(|st| {
                let mut cc = inputs
                    .caches
                    .contents
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                cc.get_compressed(&s.path, st, is_redacted)
            });
            let compressed_full = match cached {
                Some(hit) => hit,
                None => {
                    inputs.cancel.check()?;
                    let computed: Option<Arc<str>> =
                        compress::compress_full(&s.path, &full_text).map(Arc::from);
                    if let Some(st) = stamp {
                        let mut cc = inputs
                            .caches
                            .contents
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        cc.upsert_compressed(&s.path, st, is_redacted, computed.clone());
                    }
                    computed
                }
            };
            match compressed_full {
                Some(comp) => (compress::clip_compressed(&comp, max_snippet_chars), true),
                None => (
                    snippet_from_text(&full_text, snippet_matcher, max_snippet_chars),
                    false,
                ),
            }
        } else {
            (
                snippet_from_text(&full_text, snippet_matcher, max_snippet_chars),
                false,
            )
        };
        masked += m;
        let note = match (inputs.changed.contains(&s.path), did_compress) {
            (true, true) => "changed file, compressed",
            (true, false) => "changed file",
            (false, true) => "keyword match, compressed",
            (false, false) => "keyword match",
        };
        items.push(
            Item::new(&format!("file:{}", s.path), "file", &s.path, body)
                .with_note(note)
                .with_redactions(m, entries),
        );
    }
    Ok((items, masked))
}
