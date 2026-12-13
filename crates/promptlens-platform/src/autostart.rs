//! "Iniciar com o Windows" (P4.3): valor em `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//!
//! A lógica fala com um `RunKeyStore`; os testes usam um mock em memória, então `cargo test`
//! nunca toca no registro real. A implementação do registro está em `windows::RegistryRunKey`.

use std::fmt;
use std::path::Path;

pub const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE_NAME: &str = "PromptLens";

/// Erro ao ler ou atualizar o registro de inicialização com o Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutostartError {
    ExecutablePathUnavailable { detail: Option<String> },
    RegistryKeyUnavailable,
    RegistryOpenFailed { detail: Option<String> },
    RegistryReadFailed { detail: Option<String> },
    RegistryWriteFailed { detail: Option<String> },
    RegistryDeleteFailed { detail: Option<String> },
}

impl fmt::Display for AutostartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExecutablePathUnavailable { detail: Some(d) } => {
                write!(f, "could not resolve executable path: {d}")
            }
            Self::ExecutablePathUnavailable { detail: None } => {
                write!(f, "could not resolve executable path")
            }
            Self::RegistryKeyUnavailable => write!(f, "Windows Run registry key unavailable"),
            Self::RegistryOpenFailed { detail: Some(d) } => {
                write!(f, "failed to open Windows Run registry key: {d}")
            }
            Self::RegistryOpenFailed { detail: None } => {
                write!(f, "failed to open Windows Run registry key")
            }
            Self::RegistryReadFailed { detail: Some(d) } => {
                write!(f, "failed to read Windows Run registry value: {d}")
            }
            Self::RegistryReadFailed { detail: None } => {
                write!(f, "failed to read Windows Run registry value")
            }
            Self::RegistryWriteFailed { detail: Some(d) } => {
                write!(f, "failed to write Windows Run registry value: {d}")
            }
            Self::RegistryWriteFailed { detail: None } => {
                write!(f, "failed to write Windows Run registry value")
            }
            Self::RegistryDeleteFailed { detail: Some(d) } => {
                write!(f, "failed to delete Windows Run registry value: {d}")
            }
            Self::RegistryDeleteFailed { detail: None } => {
                write!(f, "failed to delete Windows Run registry value")
            }
        }
    }
}

impl std::error::Error for AutostartError {}

pub trait RunKeyStore {
    fn get(&self, name: &str) -> Result<Option<String>, AutostartError>;
    fn set(&self, name: &str, value: &str) -> Result<(), AutostartError>;
    /// Remover um valor inexistente não é erro.
    fn remove(&self, name: &str) -> Result<(), AutostartError>;
}

/// Linha gravada no registro: executável entre aspas, iniciando direto na bandeja.
pub fn run_command(exe: &Path) -> String {
    format!("\"{}\" --tray", exe.display())
}

pub fn set_autostart(
    store: &dyn RunKeyStore,
    enabled: bool,
    exe: &Path,
) -> Result<(), AutostartError> {
    if enabled {
        store.set(RUN_VALUE_NAME, &run_command(exe))
    } else {
        store.remove(RUN_VALUE_NAME)
    }
}

/// Ligado só se o valor existe **e** aponta para este executável (um caminho antigo conta como
/// desligado, e religar corrige).
pub fn is_autostart_enabled(store: &dyn RunKeyStore, exe: &Path) -> Result<bool, AutostartError> {
    Ok(store
        .get(RUN_VALUE_NAME)?
        .is_some_and(|v| v.eq_ignore_ascii_case(&run_command(exe))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Mock(RefCell<HashMap<String, String>>);

    impl RunKeyStore for Mock {
        fn get(&self, name: &str) -> Result<Option<String>, AutostartError> {
            Ok(self.0.borrow().get(name).cloned())
        }
        fn set(&self, name: &str, value: &str) -> Result<(), AutostartError> {
            self.0.borrow_mut().insert(name.into(), value.into());
            Ok(())
        }
        fn remove(&self, name: &str) -> Result<(), AutostartError> {
            self.0.borrow_mut().remove(name);
            Ok(())
        }
    }

    #[test]
    fn enables_and_disables_through_the_store() {
        let store = Mock::default();
        let exe = Path::new(r"C:\Apps\PromptLens\promptlens.exe");
        assert!(!is_autostart_enabled(&store, exe).unwrap());
        set_autostart(&store, true, exe).unwrap();
        assert_eq!(
            store.get(RUN_VALUE_NAME).unwrap().unwrap(),
            r#""C:\Apps\PromptLens\promptlens.exe" --tray"#
        );
        assert!(is_autostart_enabled(&store, exe).unwrap());
        set_autostart(&store, false, exe).unwrap();
        assert!(!is_autostart_enabled(&store, exe).unwrap());
        set_autostart(&store, false, exe).unwrap(); // idempotente
    }

    #[test]
    fn a_stale_path_counts_as_disabled() {
        let store = Mock::default();
        set_autostart(&store, true, Path::new(r"C:\old\promptlens.exe")).unwrap();
        assert!(!is_autostart_enabled(&store, Path::new(r"C:\new\promptlens.exe")).unwrap());
    }
}
