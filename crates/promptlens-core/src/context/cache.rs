//! Caches por workspace usados pelo pipeline de relevância:
//! - `ContentCache`: cache LRU de conteúdo bruto e redigido validado por `FileStamp` (32 MB).
//! - `TrigramIndex`: índice incremental de trigramas validado por `FileStamp` (32 MB).

use super::{MAX_CONTENT_CACHE_BYTES, MAX_TRIGRAM_INDEX_BYTES, files, git};
use crate::context::secrets::RedactionEntry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct FileStamp {
    pub(super) modified: Option<SystemTime>,
    pub(super) len: u64,
    pub(super) is_symlink: bool,
}

pub(super) fn file_stamp_from_meta(meta: &std::fs::Metadata) -> FileStamp {
    FileStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
        is_symlink: meta.file_type().is_symlink(),
    }
}

pub(super) fn file_stamp(full: &Path) -> Option<FileStamp> {
    std::fs::symlink_metadata(full)
        .ok()
        .map(|m| file_stamp_from_meta(&m))
}

pub(super) type IgnoreStamps = Vec<Option<FileStamp>>;

pub(super) fn ignore_file_stamps(root: &Path) -> IgnoreStamps {
    files::IGNORE_FILES
        .iter()
        .map(|name| file_stamp(&root.join(name)))
        .collect()
}

#[derive(Clone)]
pub(super) struct RedactedContent {
    pub(super) text: Arc<str>,
    pub(super) count: usize,
    pub(super) entries: Arc<[RedactionEntry]>,
}

pub(super) struct ContentEntry {
    stamp: FileStamp,
    raw: Arc<str>,
    redacted: Option<RedactedContent>,
    approx_bytes: usize,
    seq: u64,
}

pub(super) struct ContentCache {
    max_bytes: usize,
    next_seq: u64,
    pub(super) approx_bytes: usize,
    pub(super) entries: HashMap<String, ContentEntry>,
    pub(super) order: BTreeMap<u64, String>,
    #[cfg(test)]
    pub(super) hits: usize,
}

impl Default for ContentCache {
    fn default() -> Self {
        Self::with_max_bytes(MAX_CONTENT_CACHE_BYTES)
    }
}

fn estimate_redacted_bytes(redacted: &RedactedContent) -> usize {
    let entries_bytes: usize = redacted
        .entries
        .iter()
        .map(|e| e.label.len() + e.placeholder.len() + std::mem::size_of::<RedactionEntry>())
        .sum();
    redacted.text.len() + entries_bytes + 32
}

impl ContentCache {
    pub(super) fn with_max_bytes(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            next_seq: 0,
            approx_bytes: 0,
            entries: HashMap::new(),
            order: BTreeMap::new(),
            #[cfg(test)]
            hits: 0,
        }
    }

    fn alloc_seq(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        seq
    }

    fn touch(&mut self, path: &str) {
        let Some(old_seq) = self.entries.get(path).map(|e| e.seq) else {
            return;
        };
        let new_seq = self.alloc_seq();
        if let Some(key) = self.order.remove(&old_seq) {
            self.order.insert(new_seq, key);
        }
        if let Some(entry) = self.entries.get_mut(path) {
            entry.seq = new_seq;
        }
    }

    pub(super) fn remove_path(&mut self, path: &str) {
        let Some(entry) = self.entries.remove(path) else {
            return;
        };
        self.order.remove(&entry.seq);
        self.approx_bytes = self.approx_bytes.saturating_sub(entry.approx_bytes);
    }

    fn evict_to_fit(&mut self, needed: usize) {
        while self.approx_bytes.saturating_add(needed) > self.max_bytes {
            let Some((_, oldest_path)) = self.order.pop_first() else {
                break;
            };
            if let Some(old) = self.entries.remove(&oldest_path) {
                self.approx_bytes = self.approx_bytes.saturating_sub(old.approx_bytes);
            }
        }
    }

    pub(super) fn get_raw(&mut self, path: &str, stamp: FileStamp) -> Option<Arc<str>> {
        if stamp.is_symlink {
            self.remove_path(path);
            return None;
        }
        let matches = self.entries.get(path).is_some_and(|e| e.stamp == stamp);
        if matches {
            self.touch(path);
            #[cfg(test)]
            {
                self.hits += 1;
            }
            self.entries.get(path).map(|e| Arc::clone(&e.raw))
        } else {
            self.remove_path(path);
            None
        }
    }

    pub(super) fn get_redacted(&mut self, path: &str, stamp: FileStamp) -> Option<RedactedContent> {
        if stamp.is_symlink {
            self.remove_path(path);
            return None;
        }
        let matches = self.entries.get(path).is_some_and(|e| e.stamp == stamp);
        if matches {
            let red = self.entries.get(path).and_then(|e| e.redacted.clone());
            if red.is_some() {
                self.touch(path);
                #[cfg(test)]
                {
                    self.hits += 1;
                }
            }
            red
        } else {
            self.remove_path(path);
            None
        }
    }

    pub(super) fn insert_raw(&mut self, path: String, stamp: FileStamp, raw: Arc<str>) -> bool {
        if stamp.is_symlink {
            self.remove_path(&path);
            return false;
        }
        if self.entries.get(&path).is_some_and(|e| e.stamp == stamp) {
            return true;
        }
        self.remove_path(&path);
        let est_bytes = path.len() + raw.len() + 64;
        if est_bytes > self.max_bytes {
            return false;
        }
        self.evict_to_fit(est_bytes);
        let seq = self.alloc_seq();
        self.approx_bytes += est_bytes;
        self.order.insert(seq, path.clone());
        self.entries.insert(
            path,
            ContentEntry {
                stamp,
                raw,
                redacted: None,
                approx_bytes: est_bytes,
                seq,
            },
        );
        true
    }

    pub(super) fn upsert_redacted(
        &mut self,
        path: String,
        stamp: FileStamp,
        raw: Arc<str>,
        redacted: RedactedContent,
    ) -> bool {
        if stamp.is_symlink {
            self.remove_path(&path);
            return false;
        }
        let red_bytes = estimate_redacted_bytes(&redacted);
        if let Some(existing) = self.entries.get(&path)
            && existing.stamp == stamp
        {
            if existing.redacted.is_some() {
                return true;
            }
            let total_entry_bytes = existing.approx_bytes.saturating_add(red_bytes);
            if total_entry_bytes > self.max_bytes {
                return false;
            }
            let old_seq = existing.seq;
            self.order.remove(&old_seq);
            self.evict_to_fit(red_bytes);
            let new_seq = self.alloc_seq();
            if let Some(entry) = self.entries.get_mut(&path) {
                entry.redacted = Some(redacted);
                entry.approx_bytes = total_entry_bytes;
                entry.seq = new_seq;
                self.approx_bytes += red_bytes;
                self.order.insert(new_seq, path);
                return true;
            }
            return false;
        }

        self.remove_path(&path);
        let est_bytes = path.len() + raw.len() + red_bytes + 64;
        if est_bytes > self.max_bytes {
            return false;
        }
        self.evict_to_fit(est_bytes);
        let seq = self.alloc_seq();
        self.approx_bytes += est_bytes;
        self.order.insert(seq, path.clone());
        self.entries.insert(
            path,
            ContentEntry {
                stamp,
                raw,
                redacted: Some(redacted),
                approx_bytes: est_bytes,
                seq,
            },
        );
        true
    }
}

pub(super) struct DocEntry {
    pub(super) path: String,
    pub(super) stamp: FileStamp,
    trigrams: Vec<u64>,
    approx_bytes: usize,
}

#[derive(Default)]
struct FastU64Hasher(u64);

impl std::hash::Hasher for FastU64Hasher {
    #[inline]
    fn finish(&self) -> u64 {
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        x ^ (x >> 31)
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ (b as u64)).wrapping_mul(0x517cc1b727220a95);
        }
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = self.0.rotate_left(5) ^ i;
    }
}

type FastU64BuildHasher = std::hash::BuildHasherDefault<FastU64Hasher>;

#[derive(Default)]
pub(super) struct TrigramIndex {
    next_id: u32,
    pub(super) path_to_id: HashMap<String, u32>,
    pub(super) docs: HashMap<u32, DocEntry>,
    postings: HashMap<u64, Vec<u32>, FastU64BuildHasher>,
    pub(super) approx_bytes: usize,
    pub(super) last_git_fingerprint: Option<git::GitStateFingerprint>,
    pub(super) last_dirty_paths: HashSet<String>,
}

fn pack_trigram(a: char, b: char, c: char) -> u64 {
    ((a as u64) << 42) | ((b as u64) << 21) | (c as u64)
}

pub(super) fn extract_trigrams(text: &str) -> Vec<u64> {
    if text.is_ascii() {
        let bytes = text.as_bytes();
        if bytes.len() < 3 {
            return Vec::new();
        }
        let mut set: HashSet<u64, FastU64BuildHasher> = HashSet::with_capacity_and_hasher(
            (bytes.len() / 4).clamp(64, 4096),
            FastU64BuildHasher::default(),
        );
        let mut a = bytes[0].to_ascii_lowercase() as u64;
        let mut b = bytes[1].to_ascii_lowercase() as u64;
        for &raw in &bytes[2..] {
            let c = raw.to_ascii_lowercase() as u64;
            set.insert((a << 42) | (b << 21) | c);
            a = b;
            b = c;
        }
        return set.into_iter().collect();
    }
    let mut set: HashSet<u64, FastU64BuildHasher> =
        HashSet::with_capacity_and_hasher(256, FastU64BuildHasher::default());
    let mut prev2: Option<char> = None;
    let mut prev1: Option<char> = None;
    for ch in text.chars() {
        for lc in ch.to_lowercase() {
            if let (Some(a), Some(b)) = (prev2, prev1) {
                set.insert(pack_trigram(a, b, lc));
            }
            prev2 = prev1;
            prev1 = Some(lc);
        }
    }
    set.into_iter().collect()
}

impl TrigramIndex {
    pub(super) fn remove_path(&mut self, path: &str) {
        let Some(id) = self.path_to_id.remove(path) else {
            return;
        };
        let Some(entry) = self.docs.remove(&id) else {
            return;
        };
        self.approx_bytes = self.approx_bytes.saturating_sub(entry.approx_bytes);
        for tri in entry.trigrams {
            if let Some(list) = self.postings.get_mut(&tri) {
                if let Ok(pos) = list.binary_search(&id) {
                    list.remove(pos);
                }
                if list.is_empty() {
                    self.postings.remove(&tri);
                }
            }
        }
    }

    pub(super) fn upsert_trigrams(
        &mut self,
        path: String,
        stamp: FileStamp,
        trigrams: Vec<u64>,
    ) -> bool {
        self.remove_path(&path);
        let est_bytes = path.len() + trigrams.len() * 16 + 64;
        if self.approx_bytes + est_bytes > MAX_TRIGRAM_INDEX_BYTES {
            return false;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        for &tri in &trigrams {
            self.postings.entry(tri).or_default().push(id);
        }
        self.approx_bytes += est_bytes;
        self.path_to_id.insert(path.clone(), id);
        self.docs.insert(
            id,
            DocEntry {
                path,
                stamp,
                trigrams,
                approx_bytes: est_bytes,
            },
        );
        true
    }

    pub(super) fn query_candidates(&self, needle: &str) -> Vec<String> {
        let tris = extract_trigrams(needle);
        if tris.is_empty() {
            return Vec::new();
        }
        let mut lists: Vec<&[u32]> = Vec::with_capacity(tris.len());
        for tri in &tris {
            let Some(list) = self.postings.get(tri) else {
                return Vec::new();
            };
            lists.push(list.as_slice());
        }
        lists.sort_by_key(|l| l.len());
        let mut acc: Vec<u32> = lists[0].to_vec();
        for list in &lists[1..] {
            acc.retain(|id| list.binary_search(id).is_ok());
            if acc.is_empty() {
                return Vec::new();
            }
        }
        acc.into_iter()
            .filter_map(|id| self.docs.get(&id).map(|d| d.path.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::{BuildHasher, Hasher};

    #[test]
    fn fast_u64_hasher_spreads_packed_trigrams_with_same_trailing_char() {
        let bh = FastU64BuildHasher::default();
        let mut buckets = HashSet::new();
        for a in 'a'..='z' {
            for b in 'a'..='z' {
                let key = pack_trigram(a, b, 'e');
                let hash = bh.hash_one(key);
                buckets.insert(hash & 0xffff);
            }
        }
        assert!(
            buckets.len() > 500,
            "expected > 500 distinct 16-bit H1 buckets for 676 packed trigrams ending in 'e', got {}",
            buckets.len()
        );
    }

    #[test]
    fn fast_u64_hasher_multi_write_is_order_sensitive() {
        let mut h1 = FastU64Hasher::default();
        h1.write_u64(0x1111_2222_3333_4444);
        h1.write_u64(0x5555_6666_7777_8888);

        let mut h2 = FastU64Hasher::default();
        h2.write_u64(0x5555_6666_7777_8888);
        h2.write_u64(0x1111_2222_3333_4444);

        assert_ne!(h1.finish(), h2.finish());
    }
}
