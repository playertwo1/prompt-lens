//! Preferências só da interface (`ui-prefs.json` na pasta de dados do PromptLens).
//!
//! O que já existe no núcleo (`Settings`: idioma, nível de contexto, `allow_env_keys`...) continua
//! lá; aqui ficam apenas as escolhas de apresentação e entrega que o núcleo não conhece.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Canto da área de trabalho onde o Modo Mini se encaixa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MiniCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl MiniCorner {
    pub const ALL: [MiniCorner; 4] = [
        MiniCorner::TopLeft,
        MiniCorner::TopRight,
        MiniCorner::BottomLeft,
        MiniCorner::BottomRight,
    ];

    pub fn glyph(self) -> &'static str {
        match self {
            MiniCorner::TopLeft => "↖",
            MiniCorner::TopRight => "↗",
            MiniCorner::BottomLeft => "↙",
            MiniCorner::BottomRight => "↘",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            MiniCorner::TopLeft => "ui.corner_tl",
            MiniCorner::TopRight => "ui.corner_tr",
            MiniCorner::BottomLeft => "ui.corner_bl",
            MiniCorner::BottomRight => "ui.corner_br",
        }
    }

    pub fn platform(self) -> promptlens_platform::geometry::Corner {
        use promptlens_platform::geometry::Corner;
        match self {
            MiniCorner::TopLeft => Corner::TopLeft,
            MiniCorner::TopRight => Corner::TopRight,
            MiniCorner::BottomLeft => Corner::BottomLeft,
            MiniCorner::BottomRight => Corner::BottomRight,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    /// `dark`, `light` ou `system`.
    pub theme: String,
    /// `auto`, `ctrl-v` ou `ctrl-shift-v`.
    pub paste_shortcut: String,
    /// Executáveis extras (nome-base, ex.: `myterm.exe`) que usam `Ctrl+Shift+V` no modo `auto`.
    #[serde(default)]
    pub paste_ctrl_shift_apps: Vec<String>,
    pub hotkey: String,
    pub capture_selection: bool,
    #[serde(default = "default_true")]
    pub preserve_clipboard: bool,
    pub external_terminal: String,
    pub editor: String,
    /// Template PowerShell opcional para "Disparar CLI" (`{{prompt}}`, `{{dir}}`); vazio = só as
    /// CLIs detectadas.
    pub cli_template: String,
    pub start_with_windows: bool,
    pub mask_secrets: bool,
    pub save_history: bool,
    #[serde(default = "default_true")]
    pub online_models: bool,
    /// Caminho do último projeto escolhido (`None` = "Sem projeto").
    pub last_project: Option<String>,
    /// A cadeia de modelos já foi semeada com as CLIs detectadas (só vira `true` quando alguma
    /// CLI foi de fato adicionada, ou quando o usuário já tinha perfis).
    pub chain_auto_seeded: bool,
    /// O usuário removeu o último modelo da cadeia: o app não a semeia de novo sozinho.
    pub chain_user_emptied: bool,
    /// Os Quick Prompts iniciais já foram semeados (ou o usuário já tinha itens).
    #[serde(default)]
    pub quick_auto_seeded: bool,
    /// O usuário removeu todos os Quick Prompts: o app não os semeia de novo sozinho.
    #[serde(default)]
    pub quick_user_emptied: bool,
    /// Modo Mini: canto da área de trabalho onde a janela se encaixa.
    #[serde(default)]
    pub mini_corner: MiniCorner,
    /// Modo Mini: recolhe numa aba quando o mouse sai e reaparece ao passar o mouse por cima.
    #[serde(default = "default_true")]
    pub mini_auto_hide: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            paste_shortcut: "auto".into(),
            paste_ctrl_shift_apps: Vec::new(),
            hotkey: "Ctrl+Shift+Space".into(),
            capture_selection: false,
            preserve_clipboard: true,
            external_terminal: "Windows Terminal".into(),
            editor: "VS Code".into(),
            cli_template: String::new(),
            start_with_windows: false,
            mask_secrets: true,
            save_history: true,
            online_models: true,
            last_project: None,
            chain_auto_seeded: false,
            chain_user_emptied: false,
            quick_auto_seeded: false,
            quick_user_emptied: false,
            mini_corner: MiniCorner::BottomRight,
            mini_auto_hide: true,
        }
    }
}

impl Prefs {
    pub const FILE: &'static str = "ui-prefs.json";

    pub fn load(dir: &Path) -> Self {
        let path = dir.join(Self::FILE);
        match promptlens_core::storage::read_json_optional(&path) {
            Ok(Some(prefs)) => prefs,
            Ok(None) => Self::default(),
            Err(_) => {
                promptlens_core::storage::backup_corrupt_file(&path);
                Self::default()
            }
        }
    }

    /// Grava de forma atômica (`.tmp` + rename), recusando conteúdo com cara de segredo.
    pub fn save(&self, dir: &Path) -> promptlens_core::storage::Result<()> {
        promptlens_core::storage::write_json_atomic(
            &dir.join(Self::FILE),
            self,
            Some(promptlens_core::storage::SecretGuardTarget::Prefs),
        )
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
        assert!(prefs.mask_secrets && prefs.save_history && prefs.paste_shortcut == "auto");
        assert!(prefs.paste_ctrl_shift_apps.is_empty());
        prefs.paste_shortcut = "ctrl-shift-v".into();
        prefs.paste_ctrl_shift_apps = vec!["myterm.exe".into()];
        prefs.cli_template = "aider --message {{prompt}}".into();
        assert!(
            prefs.cli_template.contains("{{prompt}}") && Prefs::default().cli_template.is_empty()
        );
        prefs.save(&dir).unwrap();
        assert_eq!(Prefs::load(&dir), prefs);
        std::fs::write(dir.join(Prefs::FILE), r#"{"theme":"light"}"#).unwrap();
        let partial = Prefs::load(&dir);
        assert_eq!(partial.theme, "light");
        assert_eq!(partial.paste_shortcut, "auto");
        assert!(partial.paste_ctrl_shift_apps.is_empty());
        assert!(partial.mask_secrets);
        assert!(partial.preserve_clipboard);
        assert!(partial.online_models);
        assert_eq!(partial.mini_corner, MiniCorner::BottomRight);
        assert!(partial.mini_auto_hide);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paste_shortcut_migrates_legacy_values_and_persists_custom_apps() {
        let dir =
            std::env::temp_dir().join(format!("promptlens-prefs-paste-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Missing fields default to "auto" and empty overrides.
        let missing: Prefs = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(missing.paste_shortcut, "auto");
        assert!(missing.paste_ctrl_shift_apps.is_empty());

        // Existing saved "ctrl-v" and "ctrl-shift-v" preferences are preserved on upgrade.
        let legacy_v: Prefs = serde_json::from_str(r#"{"pasteShortcut":"ctrl-v"}"#).unwrap();
        assert_eq!(legacy_v.paste_shortcut, "ctrl-v");
        let legacy_sv: Prefs = serde_json::from_str(r#"{"pasteShortcut":"ctrl-shift-v"}"#).unwrap();
        assert_eq!(legacy_sv.paste_shortcut, "ctrl-shift-v");

        // Auto mode + custom apps serialize cleanly and pass secret-guard validation.
        let custom = Prefs {
            paste_shortcut: "auto".into(),
            paste_ctrl_shift_apps: vec!["myterm.exe".into(), "tabby.exe".into()],
            ..Prefs::default()
        };
        custom.save(&dir).unwrap();
        let raw = std::fs::read_to_string(dir.join(Prefs::FILE)).unwrap();
        assert!(raw.contains(r#""pasteShortcut": "auto""#));
        assert!(raw.contains(r#""pasteCtrlShiftApps""#));
        assert_eq!(Prefs::load(&dir), custom);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preserve_clipboard_defaults_true_and_migrates_partial_json() {
        assert!(Prefs::default().preserve_clipboard);
        let old: Prefs =
            serde_json::from_str(r#"{"theme":"dark","captureSelection":true}"#).unwrap();
        assert!(old.preserve_clipboard);
        let disabled: Prefs = serde_json::from_str(r#"{"preserveClipboard":false}"#).unwrap();
        assert!(!disabled.preserve_clipboard);
        let text = serde_json::to_string(&disabled).unwrap();
        assert!(text.contains("\"preserveClipboard\":false"));
    }

    #[test]
    fn online_models_defaults_true_and_respects_explicit_false() {
        assert!(Prefs::default().online_models);
        let partial: Prefs = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert!(partial.online_models);
        let disabled: Prefs = serde_json::from_str(r#"{"onlineModels":false}"#).unwrap();
        assert!(!disabled.online_models);
    }

    #[test]
    fn mini_prefs_round_trip_and_old_json_keeps_defaults() {
        let old: Prefs = serde_json::from_str(r#"{"theme":"dark","hotkey":"Ctrl+Alt+P"}"#).unwrap();
        assert_eq!(old.mini_corner, MiniCorner::BottomRight);
        assert!(old.mini_auto_hide);
        assert!(!old.quick_auto_seeded && !old.quick_user_emptied);
        let custom: Prefs =
            serde_json::from_str(r#"{"miniCorner":"topLeft","miniAutoHide":false,"quickAutoSeeded":true,"quickUserEmptied":true}"#).unwrap();
        assert_eq!(custom.mini_corner, MiniCorner::TopLeft);
        assert!(!custom.mini_auto_hide);
        assert!(custom.quick_auto_seeded && custom.quick_user_emptied);
        let text = serde_json::to_string(&custom).unwrap();
        assert!(text.contains("\"miniCorner\":\"topLeft\""));
    }

    #[test]
    fn ignores_legacy_auto_enhance_and_omits_it_when_serializing() {
        let prefs: Prefs = serde_json::from_str(r#"{"theme":"light","autoEnhance":true}"#).unwrap();
        assert_eq!(prefs.theme, "light");
        assert!(prefs.preserve_clipboard);
        let text = serde_json::to_string(&prefs).unwrap();
        assert!(!text.contains("autoEnhance"));
    }

    #[test]
    fn save_rejects_secrets_and_leaves_file_unchanged() {
        let dir =
            std::env::temp_dir().join(format!("promptlens-prefs-secret-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clean = Prefs {
            theme: "light".into(),
            ..Prefs::default()
        };
        clean.save(&dir).unwrap();
        let before = std::fs::read_to_string(dir.join(Prefs::FILE)).unwrap();

        let leaky = Prefs {
            cli_template: "aider --api-key sk-abcdefghijklmnopqrstuvwxyz123456 {{prompt}}".into(),
            ..clean
        };
        assert!(leaky.save(&dir).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join(Prefs::FILE)).unwrap(),
            before
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_backs_up_corrupt_file_and_returns_defaults() {
        let dir =
            std::env::temp_dir().join(format!("promptlens-prefs-corrupt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(Prefs::FILE), "{not valid json").unwrap();

        let loaded = Prefs::load(&dir);
        assert_eq!(loaded, Prefs::default());

        let backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("ui-prefs.json.") && n.ends_with(".corrupt.bak"))
            })
            .collect();
        assert_eq!(backups.len(), 1, "expected one corrupt backup file");
        assert_eq!(
            std::fs::read_to_string(&backups[0]).unwrap(),
            "{not valid json"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_save_succeeds_with_valid_json_and_no_tmp_leftovers() {
        let dir = std::sync::Arc::new(std::env::temp_dir().join(format!(
            "promptlens-prefs-concurrent-{}",
            std::process::id()
        )));
        let _ = std::fs::remove_dir_all(dir.as_ref());
        std::fs::create_dir_all(dir.as_ref()).unwrap();

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let handles: Vec<_> = (0..8)
            .map(|t| {
                let dir = std::sync::Arc::clone(&dir);
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    for i in 0..20 {
                        let prefs = Prefs {
                            theme: format!("theme-{t}-{i}"),
                            ..Prefs::default()
                        };
                        prefs.save(&dir).unwrap();
                    }
                })
            })
            .collect();

        for h in handles {
            h.join().unwrap();
        }

        let loaded: Prefs = promptlens_core::storage::read_json_optional(&dir.join(Prefs::FILE))
            .unwrap()
            .expect("ui-prefs.json must exist and parse cleanly");
        assert!(loaded.theme.starts_with("theme-"));

        let leftovers: Vec<String> = std::fs::read_dir(dir.as_ref())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
        let _ = std::fs::remove_dir_all(dir.as_ref());
    }
}
