//! Execuções no aparelho, um arquivo por execução.

use super::codec::{decode_run, encode_run};
use super::run::SwarmRun;
use super::variant::{RoutineVariant, load_variants_from_file, save_variants_to_file};
use crate::storage::{StorageError, write_json_atomic};
use std::io::ErrorKind;
use std::path::PathBuf;

const SUFFIX: &str = ".swarm.json";
const VARIANTS_FILE: &str = "routine-variants.json";

/// Execuções legíveis e quantas não puderam ser lidas.
#[derive(Debug, Default)]
pub struct SwarmLoad {
    pub runs: Vec<SwarmRun>,
    pub unreadable: usize,
}

/// Onde as execuções ficam guardadas. As operações são síncronas e o hub as chama fora do executor.
pub trait SwarmStore: Send + Sync {
    /// Lê tudo. O que não puder ser lido fica intacto e só é contado.
    fn load(&self) -> Result<SwarmLoad, StorageError>;
    /// Grava por cima da versão anterior.
    fn save(&self, run: &SwarmRun) -> Result<(), StorageError>;
    /// Apaga a execução e sobras de gravação interrompida.
    fn delete(&self, id: &str) -> Result<(), StorageError>;
    /// Lê variantes locais de rotina (S18), guardadas separadas das rotinas.
    fn load_variants(&self) -> Result<Vec<RoutineVariant>, StorageError> {
        Ok(Vec::new())
    }
    /// Grava variantes locais de rotina em arquivo próprio (S18).
    fn save_variants(&self, _variants: &[RoutineVariant]) -> Result<(), StorageError> {
        Ok(())
    }
}

/// [`SwarmStore`] em uma pasta.
pub struct SwarmFileStore {
    dir: PathBuf,
}

impl SwarmFileStore {
    /// Usa `dir`, criada na primeira gravação.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Em hexadecimal, nenhum id sai da pasta nem colide por maiúsculas no Windows.
    fn name(id: &str) -> String {
        let mut name: String = id.bytes().map(|b| format!("{b:02x}")).collect();
        name.push_str(SUFFIX);
        name
    }

    fn files(&self) -> Result<Vec<(String, PathBuf)>, StorageError> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        entries
            .map(|entry| {
                let entry = entry?;
                Ok((
                    entry.file_name().to_string_lossy().into_owned(),
                    entry.path(),
                ))
            })
            .collect()
    }
}

impl SwarmStore for SwarmFileStore {
    fn load(&self) -> Result<SwarmLoad, StorageError> {
        let mut load = SwarmLoad::default();
        for (name, path) in self.files()? {
            if !name.ends_with(SUFFIX) {
                continue;
            }
            let run = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .and_then(|root| decode_run(&root).ok());
            match run {
                Some(run) => load.runs.push(run),
                None => load.unreadable += 1,
            }
        }
        Ok(load)
    }

    fn save(&self, run: &SwarmRun) -> Result<(), StorageError> {
        // Sem a guarda de segredos: o motor já mascara tudo o que entra na execução.
        write_json_atomic(&self.dir.join(Self::name(&run.id)), &encode_run(run)?, None)
    }

    fn delete(&self, id: &str) -> Result<(), StorageError> {
        let target = Self::name(id);
        for (name, path) in self.files()? {
            let leftover = name.starts_with(&target) && name.ends_with(".tmp");
            if name != target && !leftover {
                continue;
            }
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }

    fn load_variants(&self) -> Result<Vec<RoutineVariant>, StorageError> {
        load_variants_from_file(&self.dir.join(VARIANTS_FILE))
    }

    fn save_variants(&self, variants: &[RoutineVariant]) -> Result<(), StorageError> {
        save_variants_to_file(&self.dir.join(VARIANTS_FILE), variants)
    }
}
