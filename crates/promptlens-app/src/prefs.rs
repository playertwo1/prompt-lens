//! Preferências só da interface (`ui-prefs.json` na pasta de dados do PromptLens).
//!
//! O que já existe no núcleo (`Settings`: idioma, nível de contexto, `allow_env_keys`...) continua
//! lá; aqui ficam apenas as escolhas de apresentação e entrega que o núcleo não conhece.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    /// `dark`, `light` ou `system`.
    pub theme: String,
    /// `ctrl-v` ou `ctrl-shift-v`.
    pub paste_shortcut: String,
    pub hotkey: String,
    pub capture_selection: bool,
    pub auto_enhance: bool,
    pub external_terminal: String,
    pub editor: String,
    /// Template PowerShell opcional para "Disparar CLI" (`{{prompt}}`, `{{dir}}`); vazio = só as
    /// CLIs detectadas.
    pub cli_template: String,
    pub start_with_windows: bool,
    pub mask_secrets: bool,
    pub save_history: bool,
    pub online_models: bool,
    /// Caminho do último projeto escolhido (`None` = "Sem projeto").
    pub last_project: Option<String>,
    /// A cadeia de modelos já foi semeada com as CLIs detectadas (só vira `true` quando alguma
    /// CLI foi de fato adicionada, ou quando o usuário já tinha perfis).
    pub chain_auto_seeded: bool,
    /// O usuário removeu o último modelo da cadeia: o app não a semeia de novo sozinho.
    pub chain_user_emptied: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            paste_shortcut: "ctrl-v".into(),
            hotkey: "Ctrl+Shift+Space".into(),
            capture_selection: false,
            auto_enhance: false,
            external_terminal: "Windows Terminal".into(),
            editor: "VS Code".into(),
            cli_template: String::new(),
            start_with_windows: false,
            mask_secrets: true,
            save_history: true,
            online_models: false,
            last_project: None,
            chain_auto_seeded: false,
            chain_user_emptied: false,
        }
    }
}

impl Prefs {
    pub const FILE: &'static str = "ui-prefs.json";

    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join(Self::FILE))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Grava de forma atômica (`.tmp` + rename).
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = dir.join(format!("{}.tmp", Self::FILE));
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, dir.join(Self::FILE)).map_err(|e| e.to_string())
    }

    pub fn paste_shift(&self) -> bool {
        self.paste_shortcut == "ctrl-shift-v"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_defaults_missing_fields() {
        let dir = std::env::temp_dir().join(format!("promptlens-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut prefs = Prefs::default();
        assert!(prefs.mask_secrets && prefs.save_history && !prefs.paste_shift());
        prefs.paste_shortcut = "ctrl-shift-v".into();
        prefs.cli_template = "aider --message {{prompt}}".into();
        assert!(prefs.cli_template.contains("{{prompt}}") && Prefs::default().cli_template.is_empty());
        prefs.save(&dir).unwrap();
        assert_eq!(Prefs::load(&dir), prefs);
        std::fs::write(dir.join(Prefs::FILE), r#"{"theme":"light"}"#).unwrap();
        let partial = Prefs::load(&dir);
        assert_eq!(partial.theme, "light");
        assert!(partial.mask_secrets);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
