//! Cópias locais cifradas, isoladas por conta, projeto, item e revisão.

use super::lock;
use super::models::{AccountRef, SourceRef};
use super::sha256::{digest, hex};
use super::store::write_atomically;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

const MAX_ITEM_BYTES: usize = 512 * 1024;
const MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024;
const SUFFIX: &str = "enc";

/// A cifra não respondeu ou a cópia não abre com esta chave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CipherError;

impl fmt::Display for CipherError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("remote.cipher_unavailable")
    }
}

impl std::error::Error for CipherError {}

/// Cifra autenticada das cópias locais (no Windows, a DPAPI do usuário).
pub trait SourceCipher: Send + Sync {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, CipherError>;
    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, CipherError>;
}

/// Cópia de uma revisão.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CachedEntry {
    pub revision: String,
    pub content: String,
    pub cached_at: i64,
    pub truncated: bool,
    pub first_sheet_only: bool,
}

impl fmt::Debug for CachedEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CachedEntry")
            .field("revision", &self.revision)
            .field("cached_at", &self.cached_at)
            .field("bytes", &self.content.len())
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Revoked {
    accounts: HashSet<AccountRef>,
    items: HashSet<PathBuf>,
}

pub(super) struct SourceCache {
    dir: PathBuf,
    cipher: Arc<dyn SourceCipher>,
    max_item_bytes: usize,
    max_total_bytes: u64,
    /// Também serializa o acesso às cópias.
    revoked: Mutex<Revoked>,
}

impl SourceCache {
    pub fn new(dir: PathBuf, cipher: Arc<dyn SourceCipher>) -> Self {
        Self {
            dir,
            cipher,
            max_item_bytes: MAX_ITEM_BYTES,
            max_total_bytes: MAX_TOTAL_BYTES,
            revoked: Mutex::default(),
        }
    }

    #[cfg(test)]
    pub fn with_limits(mut self, item: usize, total: u64) -> Self {
        (self.max_item_bytes, self.max_total_bytes) = (item, total);
        self
    }

    /// Guarda a cópia. Falso quando passa do teto ou o acesso foi revogado.
    pub fn put(&self, source: &SourceRef, entry: &CachedEntry) -> io::Result<bool> {
        let revoked = lock(&self.revoked);
        if self.is_blocked(&revoked, source) {
            return Ok(false);
        }
        let plain = serde_json::to_vec(entry)?;
        if plain.len() > self.max_item_bytes {
            return Ok(false);
        }
        let sealed = self.cipher.seal(&plain).map_err(io::Error::other)?;
        let size = sealed.len() as u64;
        if size > self.max_total_bytes {
            return Ok(false);
        }
        let target = self.entry_file(source, &entry.revision);
        self.evict_to_fit(size, &target);
        write_atomically(&target, &sealed)?;
        Ok(true)
    }

    /// Cópia da revisão exata do vínculo. Nula se não existir, não abrir ou o acesso tiver sido revogado.
    pub fn get(&self, source: &SourceRef) -> Option<CachedEntry> {
        let revoked = lock(&self.revoked);
        if self.is_blocked(&revoked, source) {
            return None;
        }
        let sealed = fs::read(self.entry_file(source, &source.revision)).ok()?;
        let plain = self.cipher.open(&sealed).ok()?;
        serde_json::from_slice::<CachedEntry>(&plain)
            .ok()
            .filter(|entry| entry.revision == source.revision)
    }

    pub fn is_revoked(&self, source: &SourceRef) -> bool {
        self.is_blocked(&lock(&self.revoked), source)
    }

    /// Bloqueia a fonte e apaga as cópias dela.
    pub fn mark_revoked(&self, source: &SourceRef) {
        let mut revoked = lock(&self.revoked);
        let dir = self.item_dir(source);
        // Bloqueada na memória mesmo que o disco recuse apagar.
        let _ = remove_dir(&dir);
        revoked.items.insert(dir);
    }

    /// Bloqueia a conta e apaga todas as cópias dela.
    pub fn mark_account_revoked(&self, account: &AccountRef) {
        let mut revoked = lock(&self.revoked);
        // Idem.
        let _ = remove_dir(&self.account_dir(account));
        revoked.accounts.insert(account.clone());
    }

    /// Nova autorização explícita da conta.
    pub fn restore_account(&self, account: &AccountRef) {
        let mut revoked = lock(&self.revoked);
        revoked.accounts.remove(account);
        let dir = self.account_dir(account);
        revoked.items.retain(|item| !item.starts_with(&dir));
    }

    /// A pessoa vinculou a fonte de novo.
    pub fn restore(&self, source: &SourceRef) {
        lock(&self.revoked).items.remove(&self.item_dir(source));
    }

    /// Apaga as cópias da fonte. O que o disco não deixar apagar fica bloqueado.
    pub fn purge(&self, source: &SourceRef) {
        let mut revoked = lock(&self.revoked);
        let dir = self.item_dir(source);
        if remove_dir(&dir).is_err() {
            revoked.items.insert(dir);
        }
    }

    fn is_blocked(&self, revoked: &Revoked, source: &SourceRef) -> bool {
        revoked.accounts.contains(&source.account)
            || (!revoked.items.is_empty() && revoked.items.contains(&self.item_dir(source)))
    }

    fn account_dir(&self, account: &AccountRef) -> PathBuf {
        let organization = account.organization.as_deref().unwrap_or_default();
        self.dir
            .join(hashed(&[&account.provider, &account.account, organization]))
    }

    /// Só resumos viram nome de pasta: nenhum id leva para fora da raiz.
    fn item_dir(&self, source: &SourceRef) -> PathBuf {
        let item = match &source.path {
            Some(path) => hashed(&[&source.item_id, path]),
            None => hashed(&[&source.item_id]),
        };
        self.account_dir(&source.account)
            .join(hashed(&[&source.project_key]))
            .join(item)
    }

    pub(super) fn entry_file(&self, source: &SourceRef, revision: &str) -> PathBuf {
        self.item_dir(source)
            .join(hashed(&[revision]))
            .with_extension(SUFFIX)
    }

    fn evict_to_fit(&self, incoming: u64, target: &Path) {
        let mut files = Vec::new();
        // Raiz, conta, projeto e item.
        collect(&self.dir, 4, &mut files);
        files.retain(|(_, _, path)| path != target);
        files.sort();
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        for (_, size, path) in files {
            if total + incoming <= self.max_total_bytes {
                break;
            }
            if fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
    }

    #[cfg(test)]
    pub fn total_bytes(&self) -> u64 {
        let mut files = Vec::new();
        collect(&self.dir, 4, &mut files);
        files.iter().map(|(_, size, _)| size).sum()
    }
}

/// Cópias abaixo de `dir`, com data e tamanho.
fn collect(dir: &Path, depth: u8, out: &mut Vec<(SystemTime, u64, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        let path = entry.path();
        if meta.is_dir() && depth > 1 {
            collect(&path, depth - 1, out);
        } else if meta.is_file() && path.extension().is_some_and(|ext| ext == SUFFIX) {
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.push((modified, meta.len(), path));
        }
    }
}

fn remove_dir(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn hashed(parts: &[&str]) -> String {
    hex(&digest(parts.join("\0").as_bytes()))
}
