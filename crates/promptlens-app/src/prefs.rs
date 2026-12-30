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

/// Borda ou canto da área de trabalho onde o Modo Mini se ancora (estilo OpenUsage).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MiniAnchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    #[default]
    BottomRight,
}

impl MiniAnchor {
    pub const ALL: [MiniAnchor; 8] = [
        MiniAnchor::TopLeft,
        MiniAnchor::Top,
        MiniAnchor::TopRight,
        MiniAnchor::Left,
        MiniAnchor::Right,
        MiniAnchor::BottomLeft,
        MiniAnchor::Bottom,
        MiniAnchor::BottomRight,
    ];

    pub const fn from_corner(corner: MiniCorner) -> Self {
        match corner {
            MiniCorner::TopLeft => Self::TopLeft,
            MiniCorner::TopRight => Self::TopRight,
            MiniCorner::BottomLeft => Self::BottomLeft,
            MiniCorner::BottomRight => Self::BottomRight,
        }
    }

    pub const fn from_platform(anchor: promptlens_platform::geometry::DockAnchor) -> Self {
        use promptlens_platform::geometry::DockAnchor;
        match anchor {
            DockAnchor::TopLeft => Self::TopLeft,
            DockAnchor::Top => Self::Top,
            DockAnchor::TopRight => Self::TopRight,
            DockAnchor::Left => Self::Left,
            DockAnchor::Right => Self::Right,
            DockAnchor::BottomLeft => Self::BottomLeft,
            DockAnchor::Bottom => Self::Bottom,
            DockAnchor::BottomRight => Self::BottomRight,
        }
    }

    pub const fn to_corner(self) -> MiniCorner {
        match self {
            Self::TopLeft | Self::Top => MiniCorner::TopLeft,
            Self::TopRight => MiniCorner::TopRight,
            Self::Left | Self::BottomLeft | Self::Bottom => MiniCorner::BottomLeft,
            Self::Right | Self::BottomRight => MiniCorner::BottomRight,
        }
    }

    pub const fn platform(self) -> promptlens_platform::geometry::DockAnchor {
        use promptlens_platform::geometry::DockAnchor;
        match self {
            Self::TopLeft => DockAnchor::TopLeft,
            Self::Top => DockAnchor::Top,
            Self::TopRight => DockAnchor::TopRight,
            Self::Left => DockAnchor::Left,
            Self::Right => DockAnchor::Right,
            Self::BottomLeft => DockAnchor::BottomLeft,
            Self::Bottom => DockAnchor::Bottom,
            Self::BottomRight => DockAnchor::BottomRight,
        }
    }

    pub const fn is_vertical_peek(self) -> bool {
        matches!(
            self.platform().peek_orientation(),
            promptlens_platform::geometry::PeekOrientation::Vertical
        )
    }

    pub const fn is_left(self) -> bool {
        self.platform().is_left()
    }

    pub const fn is_right(self) -> bool {
        self.platform().is_right()
    }

    pub const fn is_top(self) -> bool {
        self.platform().is_top()
    }

    pub const fn is_bottom(self) -> bool {
        self.platform().is_bottom()
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::TopLeft => "↖",
            Self::Top => "↑",
            Self::TopRight => "↗",
            Self::Left => "←",
            Self::Right => "→",
            Self::BottomLeft => "↙",
            Self::Bottom => "↓",
            Self::BottomRight => "↘",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::TopLeft => "ui.corner_tl",
            Self::Top => "ui.anchor_top",
            Self::TopRight => "ui.corner_tr",
            Self::Left => "ui.anchor_left",
            Self::Right => "ui.anchor_right",
            Self::BottomLeft => "ui.corner_bl",
            Self::Bottom => "ui.anchor_bottom",
            Self::BottomRight => "ui.corner_br",
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_mini_anchor_pos() -> u16 {
    500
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
    /// Expansão automática de gatilhos de Quick Prompts em outros apps do Windows (opt-in).
    #[serde(default)]
    pub system_trigger_expansion: bool,
    /// Executáveis extras (nome-base, ex.: `myvault.exe`) onde a expansão automática é bloqueada.
    #[serde(default)]
    pub trigger_blocked_apps: Vec<String>,
    /// Permite desfazer a expansão automática mais recente com um único `Backspace`.
    #[serde(default = "default_true")]
    pub trigger_undo_backspace: bool,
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
    /// Versão da migração aditiva do pacote inicial de Quick Prompts (0 = anterior às versões).
    #[serde(default)]
    pub quick_starter_pack_version: u32,
    /// Modo Mini: canto da área de trabalho onde a janela se encaixa (mantido por compatibilidade).
    #[serde(default)]
    pub mini_corner: MiniCorner,
    /// Modo Mini: borda ou canto onde a janela se ancora (quando ausente, herda de `mini_corner`).
    #[serde(default)]
    pub mini_anchor: Option<MiniAnchor>,
    /// Modo Mini: posição normalizada (`0..=1000`) ao longo da borda ancorada.
    #[serde(default = "default_mini_anchor_pos")]
    pub mini_anchor_pos: u16,
    /// Modo Mini: recolhe numa aba quando o mouse sai e reaparece ao passar o mouse por cima.
    #[serde(default = "default_true")]
    pub mini_auto_hide: bool,
    /// A pessoa aceitou guardar conversas e execuções neste computador.
    #[serde(default)]
    pub agent_history: bool,
    /// Prazo, em dias, do que está parado nas conversas. 0 guarda até apagar.
    #[serde(default)]
    pub agent_retention_days: u32,
    /// Client ID público do OAuth App do GitHub (Device Flow). `None` usa o fallback de ambiente/build.
    #[serde(default)]
    pub github_oauth_client_id: Option<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            paste_shortcut: "auto".into(),
            paste_ctrl_shift_apps: Vec::new(),
            system_trigger_expansion: false,
            trigger_blocked_apps: Vec::new(),
            trigger_undo_backspace: true,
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
            quick_starter_pack_version: 0,
            mini_corner: MiniCorner::BottomRight,
            mini_anchor: None,
            mini_anchor_pos: default_mini_anchor_pos(),
            mini_auto_hide: true,
            agent_history: false,
            agent_retention_days: 0,
            github_oauth_client_id: None,
        }
    }
}

impl Prefs {
    pub const FILE: &'static str = "ui-prefs.json";

    /// Retorna a ancoragem efetiva do Modo Mini, migrando configs antigas que só têm `mini_corner`.
    pub fn effective_mini_anchor(&self) -> MiniAnchor {
        self.mini_anchor
            .unwrap_or_else(|| MiniAnchor::from_corner(self.mini_corner))
    }

    /// Atualiza a ancoragem do Modo Mini e mantém `mini_corner` em sincronia.
    pub fn set_mini_anchor(&mut self, anchor: MiniAnchor, pos: u16) {
        self.mini_anchor = Some(anchor);
        self.mini_anchor_pos = pos.min(1000);
        self.mini_corner = anchor.to_corner();
    }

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
        assert!(!prefs.system_trigger_expansion);
        assert!(prefs.trigger_blocked_apps.is_empty());
        assert!(prefs.trigger_undo_backspace);
        prefs.paste_shortcut = "ctrl-shift-v".into();
        prefs.paste_ctrl_shift_apps = vec!["myterm.exe".into()];
        prefs.system_trigger_expansion = true;
        prefs.trigger_blocked_apps = vec!["myvault.exe".into()];
        prefs.trigger_undo_backspace = false;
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
        assert!(!partial.system_trigger_expansion);
        assert!(partial.trigger_blocked_apps.is_empty());
        assert!(partial.trigger_undo_backspace);
        assert!(partial.mask_secrets);
        assert!(partial.preserve_clipboard);
        assert!(partial.online_models);
        assert_eq!(partial.mini_corner, MiniCorner::BottomRight);
        assert!(partial.mini_auto_hide);
        // Atualizar da V1 não liga a gravação de conversas.
        assert!(!partial.agent_history && partial.agent_retention_days == 0);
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
    fn trigger_undo_backspace_defaults_true_and_respects_explicit_false() {
        assert!(Prefs::default().trigger_undo_backspace);
        let partial: Prefs = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert!(partial.trigger_undo_backspace);
        let disabled: Prefs = serde_json::from_str(r#"{"triggerUndoBackspace":false}"#).unwrap();
        assert!(!disabled.trigger_undo_backspace);
        let text = serde_json::to_string(&disabled).unwrap();
        assert!(text.contains("\"triggerUndoBackspace\":false"));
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
        assert_eq!(custom.effective_mini_anchor(), MiniAnchor::TopLeft);
        assert_eq!(old.effective_mini_anchor(), MiniAnchor::BottomRight);
        assert_eq!(old.mini_anchor_pos, 500);
    }

    #[test]
    fn mini_anchor_persists_edges_and_migrates_legacy_corner() {
        let dir =
            std::env::temp_dir().join(format!("promptlens-prefs-anchor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Legacy JSON with only miniCorner maps transparently to the equivalent MiniAnchor.
        let legacy: Prefs = serde_json::from_str(r#"{"miniCorner":"bottomLeft"}"#).unwrap();
        assert_eq!(legacy.mini_anchor, None);
        assert_eq!(legacy.effective_mini_anchor(), MiniAnchor::BottomLeft);
        assert_eq!(legacy.mini_anchor_pos, 500);

        // Saving an edge anchor persists both miniAnchor and miniAnchorPos and keeps miniCorner valid.
        let mut docked = Prefs::default();
        docked.set_mini_anchor(MiniAnchor::Right, 275);
        assert_eq!(docked.mini_corner, MiniCorner::BottomRight);
        docked.save(&dir).unwrap();
        let loaded = Prefs::load(&dir);
        assert_eq!(loaded.effective_mini_anchor(), MiniAnchor::Right);
        assert_eq!(loaded.mini_anchor_pos, 275);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignores_legacy_auto_enhance_and_omits_it_when_serializing() {
        let prefs: Prefs = serde_json::from_str(r#"{"theme":"light","autoEnhance":true}"#).unwrap();
        assert_eq!(prefs.theme, "light");
        assert!(prefs.preserve_clipboard);
        assert_eq!(prefs.quick_starter_pack_version, 0);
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
