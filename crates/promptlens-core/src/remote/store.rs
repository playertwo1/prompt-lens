//! Vínculos de fontes por projeto, em arquivo JSON versionado. Nenhum token passa por aqui.

use super::lock;
use super::models::{Decoded, SOURCE_SCHEMA_VERSION, SourceRef, versioned};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// Como o arquivo de vínculos foi encontrado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreLoadState {
    Ready,
    /// Gravado por uma versão mais nova: somente leitura.
    FutureSchema(i64),
    /// O arquivo ilegível foi preservado neste caminho.
    RecoveredFromCorrupt(PathBuf),
    /// Ilegível e impossível de preservar: nada é gravado por cima dele.
    Unreadable,
}

/// O vínculo não foi gravado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StoreError {
    ReadOnly,
    Io,
}

impl From<io::Error> for StoreError {
    fn from(_: io::Error) -> Self {
        Self::Io
    }
}

pub(super) struct SourceStore {
    file: PathBuf,
    load_state: StoreLoadState,
    sources: Mutex<Vec<SourceRef>>,
}

impl SourceStore {
    pub fn open(file: PathBuf) -> Self {
        let (load_state, sources) = load(&file);
        Self {
            file,
            load_state,
            sources: Mutex::new(sources),
        }
    }

    pub fn load_state(&self) -> &StoreLoadState {
        &self.load_state
    }

    pub fn is_read_only(&self) -> bool {
        matches!(
            self.load_state,
            StoreLoadState::FutureSchema(_) | StoreLoadState::Unreadable
        )
    }

    pub fn all(&self) -> Vec<SourceRef> {
        lock(&self.sources).clone()
    }

    /// Só os vínculos deste projeto.
    pub fn list_for(&self, project_key: &str) -> Vec<SourceRef> {
        let mut sources = self.all();
        sources.retain(|source| source.project_key == project_key);
        sources
    }

    pub fn find(&self, project_key: &str, id: &str) -> Option<SourceRef> {
        lock(&self.sources)
            .iter()
            .find(|source| source.project_key == project_key && source.id == id)
            .cloned()
    }

    /// Vincula ou atualiza fontes em uma gravação só.
    pub fn link(&self, links: &[SourceRef]) -> Result<(), StoreError> {
        self.change(|sources| {
            for link in links {
                sources.retain(|known| {
                    !(known.project_key == link.project_key && known.id == link.id)
                });
                sources.push(link.clone());
            }
            true
        })
        .map(|_| ())
    }

    /// Falso quando o vínculo não existe neste projeto.
    pub fn unlink(&self, project_key: &str, id: &str) -> Result<bool, StoreError> {
        self.change(|sources| {
            let before = sources.len();
            sources.retain(|known| !(known.project_key == project_key && known.id == id));
            sources.len() != before
        })
    }

    /// Troca o vínculo de mesmo id só se ele ainda estiver em `expected_revision`: uma leitura ou comparação
    /// antiga não desfaz uma escolha mais nova.
    pub fn replace(
        &self,
        replacement: &SourceRef,
        expected_revision: &str,
    ) -> Result<bool, StoreError> {
        self.change(|sources| {
            let current = sources.iter_mut().find(|known| {
                known.project_key == replacement.project_key
                    && known.id == replacement.id
                    && known.revision == expected_revision
            });
            match current {
                Some(current) => {
                    *current = replacement.clone();
                    true
                }
                None => false,
            }
        })
    }

    /// A memória só muda depois que o disco aceitou.
    fn change(&self, edit: impl FnOnce(&mut Vec<SourceRef>) -> bool) -> Result<bool, StoreError> {
        if self.is_read_only() {
            return Err(StoreError::ReadOnly);
        }
        let mut sources = lock(&self.sources);
        let mut updated = sources.clone();
        if !edit(&mut updated) {
            return Ok(false);
        }
        let items: Result<Vec<Value>, _> = updated.iter().map(SourceRef::encode).collect();
        let items = items.map_err(|_| StoreError::Io)?;
        let payload = json!({"schema": SOURCE_SCHEMA_VERSION, "sources": items}).to_string();
        write_atomically(&self.file, payload.as_bytes())?;
        *sources = updated;
        Ok(true)
    }
}

fn load(file: &Path) -> (StoreLoadState, Vec<SourceRef>) {
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return (StoreLoadState::Ready, Vec::new());
        }
        // Pode ser uma falha passageira: o arquivo fica onde está.
        Err(_) => return (StoreLoadState::Unreadable, Vec::new()),
    };
    let decoded = serde_json::from_slice(&bytes).map_or(Decoded::Invalid, |root: Value| {
        versioned(&root, SOURCE_SCHEMA_VERSION, decode_all)
    });
    match decoded {
        Decoded::Ok(sources) => (StoreLoadState::Ready, sources),
        Decoded::Future(version) => (StoreLoadState::FutureSchema(version), Vec::new()),
        Decoded::Invalid => (
            quarantine(file).map_or(
                StoreLoadState::Unreadable,
                StoreLoadState::RecoveredFromCorrupt,
            ),
            Vec::new(),
        ),
    }
}

fn decode_all(root: &Value) -> Decoded<Vec<SourceRef>> {
    let Some(items) = root.get("sources").and_then(Value::as_array) else {
        return Decoded::Invalid;
    };
    let mut future = None;
    let mut sources = Vec::with_capacity(items.len());
    for item in items {
        match SourceRef::decode(item) {
            Decoded::Ok(source) => sources.push(source),
            Decoded::Future(version) => future = future.max(Some(version)),
            Decoded::Invalid => return Decoded::Invalid,
        }
    }
    future.map_or(Decoded::Ok(sources), Decoded::Future)
}

/// Move o arquivo ilegível para o primeiro nome livre `.ilegivel.N`.
fn quarantine(file: &Path) -> io::Result<PathBuf> {
    let mut index = 1u32;
    loop {
        let mut name = file.as_os_str().to_os_string();
        name.push(format!(".ilegivel.{index}"));
        let backup = PathBuf::from(name);
        if !backup.try_exists()? {
            fs::rename(file, &backup)?;
            return Ok(backup);
        }
        index += 1;
    }
}

/// Grava em um arquivo temporário na mesma pasta e troca de uma vez.
pub(super) fn write_atomically(target: &Path, data: &[u8]) -> io::Result<()> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::from(ErrorKind::InvalidInput))?;
    fs::create_dir_all(parent)?;
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!("remote-{}-{serial}.tmp", std::process::id()));
    let written = (|| {
        let mut file = fs::File::create(&temp)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, target)
    })();
    if written.is_err() {
        // O erro que importa é o da gravação.
        let _ = fs::remove_file(&temp);
    }
    written
}
