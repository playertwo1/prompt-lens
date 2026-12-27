use std::fmt;
use std::path::PathBuf;

/// Atalho de reserva quando o configurado está ocupado por outro programa.
pub const FALLBACK_HOTKEY: &str = "Ctrl+Alt+P";
pub const DEFAULT_HOTKEY: &str = "Ctrl+Shift+Space";

/// Atalhos sugeridos nas Configurações (um clique escolhe, salva e registra). Todos em forma
/// canônica, para comparar com `HotkeySpec::to_string`.
pub const PRESET_HOTKEYS: [&str; 6] = [
    "Ctrl+Shift+Space",
    "Ctrl+Alt+P",
    "Ctrl+Shift+P",
    "Ctrl+Shift+E",
    "Alt+Shift+Space",
    "Ctrl+Alt+L",
];

/// Por que uma combinação gravada não vira atalho global.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    /// Falta Ctrl, Alt ou Win (Shift sozinho atrapalharia a digitação).
    NeedsModifier,
    /// Tecla fora de `A`–`Z`, `0`–`9`, `Space` e `F1`–`F12`.
    UnsupportedKey(String),
}

/// Erro ao interpretar um atalho global configurado em texto (ex.: `Ctrl+Shift+Space`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyParseError {
    EmptyPart,
    DuplicateModifier(String),
    MultipleKeys,
    UnsupportedKey(String),
    MissingKey,
    NeedsModifier,
}

impl fmt::Display for HotkeyParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPart => write!(f, "invalid shortcut: empty segment"),
            Self::DuplicateModifier(m) => {
                write!(f, "invalid shortcut: duplicate modifier '{m}'")
            }
            Self::MultipleKeys => write!(f, "invalid shortcut: multiple keys"),
            Self::UnsupportedKey(k) => write!(f, "unsupported shortcut key '{k}'"),
            Self::MissingKey => write!(f, "invalid shortcut: missing key"),
            Self::NeedsModifier => {
                write!(f, "invalid shortcut: requires at least Ctrl, Alt, or Win")
            }
        }
    }
}

impl std::error::Error for HotkeyParseError {}

/// Erro ao inicializar ou registrar um atalho global no sistema operacional.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    UnsupportedKey(String),
    ManagerInit {
        detail: Option<String>,
    },
    RegistrationFailed {
        detail: Option<String>,
    },
    RequestedFallbackFailed {
        requested: HotkeySpec,
        detail: Option<String>,
    },
    FallbackUnavailable {
        requested: HotkeySpec,
        fallback: HotkeySpec,
        requested_detail: Option<String>,
        fallback_detail: Option<String>,
    },
}

impl HotkeyError {
    fn detail_str(&self) -> Option<&str> {
        match self {
            Self::ManagerInit { detail }
            | Self::RegistrationFailed { detail }
            | Self::RequestedFallbackFailed { detail, .. } => detail.as_deref(),
            Self::FallbackUnavailable {
                requested_detail, ..
            } => requested_detail.as_deref(),
            Self::UnsupportedKey(_) => None,
        }
    }
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedKey(key) => write!(f, "unsupported hotkey key: {key}"),
            Self::ManagerInit { detail: Some(d) } => {
                write!(f, "could not initialize global hotkey manager: {d}")
            }
            Self::ManagerInit { detail: None } => {
                write!(f, "could not initialize global hotkey manager")
            }
            Self::RegistrationFailed { detail: Some(d) } => {
                write!(f, "hotkey registration failed: {d}")
            }
            Self::RegistrationFailed { detail: None } => write!(f, "hotkey registration failed"),
            Self::RequestedFallbackFailed { requested, detail } => match detail {
                Some(d) => write!(f, "could not register fallback hotkey {requested}: {d}"),
                None => write!(f, "could not register fallback hotkey {requested}"),
            },
            Self::FallbackUnavailable {
                requested,
                fallback,
                requested_detail,
                fallback_detail,
            } => write!(
                f,
                "could not register {requested} ({}) or fallback {fallback} ({})",
                requested_detail.as_deref().unwrap_or("unknown"),
                fallback_detail.as_deref().unwrap_or("unknown"),
            ),
        }
    }
}

impl std::error::Error for HotkeyError {}

/// Erro de operações de área de transferência (Win32 clipboard).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardError {
    OpenFailed { detail: Option<String> },
    AllocationFailed { detail: Option<String> },
    LockFailed,
    WriteFailed { detail: Option<String> },
    CloseFailed { detail: Option<String> },
}

impl fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OpenFailed { detail: Some(d) } => write!(f, "OpenClipboard failed: {d}"),
            Self::OpenFailed { detail: None } => write!(f, "OpenClipboard failed"),
            Self::AllocationFailed { detail: Some(d) } => write!(f, "GlobalAlloc failed: {d}"),
            Self::AllocationFailed { detail: None } => write!(f, "GlobalAlloc failed"),
            Self::LockFailed => write!(f, "GlobalLock returned null"),
            Self::WriteFailed { detail: Some(d) } => {
                write!(f, "EmptyClipboard/SetClipboardData failed: {d}")
            }
            Self::WriteFailed { detail: None } => {
                write!(f, "EmptyClipboard/SetClipboardData failed")
            }
            Self::CloseFailed { detail: Some(d) } => write!(f, "CloseClipboard failed: {d}"),
            Self::CloseFailed { detail: None } => write!(f, "CloseClipboard failed"),
        }
    }
}

impl std::error::Error for ClipboardError {}

/// Erro de colagem automática na janela anterior (Paste-back).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteError {
    NoPreviousWindow,
    PreviousWindowClosed,
    RestoreFocusDenied,
    ElevatedTarget,
    FocusLostBeforePaste,
    SendInputIncomplete { mode: PasteMode },
    WindowHandleUnavailable { detail: Option<String> },
    Clipboard(ClipboardError),
}

impl From<ClipboardError> for PasteError {
    fn from(error: ClipboardError) -> Self {
        Self::Clipboard(error)
    }
}

impl fmt::Display for PasteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPreviousWindow => write!(f, "no previous window available"),
            Self::PreviousWindowClosed => write!(f, "previous window was closed or is invalid"),
            Self::RestoreFocusDenied => write!(f, "Windows refused to restore focus"),
            Self::ElevatedTarget => {
                write!(f, "target window is elevated (UIPI blocks simulated input)")
            }
            Self::FocusLostBeforePaste => {
                write!(f, "focus left the previous window before pasting")
            }
            Self::SendInputIncomplete { mode } => {
                write!(f, "SendInput did not deliver all {} events", mode.label())
            }
            Self::WindowHandleUnavailable { detail: Some(d) } => {
                write!(f, "native window handle unavailable: {d}")
            }
            Self::WindowHandleUnavailable { detail: None } => {
                write!(f, "native window handle unavailable")
            }
            Self::Clipboard(e) => write!(f, "clipboard error: {e}"),
        }
    }
}

impl std::error::Error for PasteError {}

/// Erro ao ler, salvar ou remover segredos no cofre do sistema (Windows Credential Manager).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    EmptyKey,
    BackendFailed { detail: Option<String> },
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyKey => write!(f, "secret key name is empty"),
            Self::BackendFailed { detail: Some(d) } => {
                write!(f, "Windows Credential Manager error: {d}")
            }
            Self::BackendFailed { detail: None } => {
                write!(f, "Windows Credential Manager error")
            }
        }
    }
}

impl std::error::Error for SecretError {}

/// Erro ao abrir um terminal externo / CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalLaunchError {
    ProjectDirNotFound(PathBuf),
    TempDirFailed {
        detail: Option<String>,
    },
    PromptFileWriteFailed {
        detail: Option<String>,
    },
    NoTerminalAvailable,
    SpawnFailed {
        program: String,
        detail: Option<String>,
    },
}

impl fmt::Display for TerminalLaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ProjectDirNotFound(dir) => {
                write!(f, "project directory not found: {}", dir.display())
            }
            Self::TempDirFailed { detail: Some(d) } => {
                write!(f, "failed to create temp launch directory: {d}")
            }
            Self::TempDirFailed { detail: None } => {
                write!(f, "failed to create temp launch directory")
            }
            Self::PromptFileWriteFailed { detail: Some(d) } => {
                write!(f, "failed to write temp prompt file: {d}")
            }
            Self::PromptFileWriteFailed { detail: None } => {
                write!(f, "failed to write temp prompt file")
            }
            Self::NoTerminalAvailable => write!(f, "no terminal executable available"),
            Self::SpawnFailed {
                program,
                detail: Some(d),
            } => write!(f, "failed to spawn {program}: {d}"),
            Self::SpawnFailed {
                program,
                detail: None,
            } => write!(f, "failed to spawn {program}"),
        }
    }
}

impl std::error::Error for TerminalLaunchError {}

/// Erro ao abrir um arquivo de contexto no editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOpenError {
    FileNotFound(PathBuf),
    EditorLaunchFailed {
        program: String,
        detail: Option<String>,
    },
    SystemDefaultFailed {
        code: usize,
    },
}

impl fmt::Display for FileOpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FileNotFound(path) => write!(f, "file not found: {}", path.display()),
            Self::EditorLaunchFailed {
                program,
                detail: Some(d),
            } => write!(f, "failed to launch editor {program}: {d}"),
            Self::EditorLaunchFailed {
                program,
                detail: None,
            } => write!(f, "failed to launch editor {program}"),
            Self::SystemDefaultFailed { code } => {
                write!(f, "ShellExecuteW failed with code {code}")
            }
        }
    }
}

impl std::error::Error for FileOpenError {}

/// Erro ao criar o ícone ou menu da bandeja do sistema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayError {
    MenuBuildFailed { detail: Option<String> },
    IconCreationFailed { detail: Option<String> },
    TrayCreationFailed { detail: Option<String> },
}

impl fmt::Display for TrayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MenuBuildFailed { detail: Some(d) } => {
                write!(f, "could not build tray menu: {d}")
            }
            Self::MenuBuildFailed { detail: None } => write!(f, "could not build tray menu"),
            Self::IconCreationFailed { detail: Some(d) } => {
                write!(f, "could not create tray icon bitmap: {d}")
            }
            Self::IconCreationFailed { detail: None } => {
                write!(f, "could not create tray icon bitmap")
            }
            Self::TrayCreationFailed { detail: Some(d) } => {
                write!(f, "could not create system tray icon: {d}")
            }
            Self::TrayCreationFailed { detail: None } => {
                write!(f, "could not create system tray icon")
            }
        }
    }
}

impl std::error::Error for TrayError {}

/// Erro em operações Win32 de janela (posicionamento, foco, tamanho mínimo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowError {
    WindowClosed,
    ActivationDenied,
    WorkAreaUnavailable { detail: Option<String> },
    MeasureFailed { detail: Option<String> },
    PositionFailed { detail: Option<String> },
    MinSizeFailed,
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WindowClosed => write!(f, "PromptLens window is closed"),
            Self::ActivationDenied => write!(f, "Windows refused to bring PromptLens to front"),
            Self::WorkAreaUnavailable { detail: Some(d) } => {
                write!(f, "work area unavailable: {d}")
            }
            Self::WorkAreaUnavailable { detail: None } => write!(f, "work area unavailable"),
            Self::MeasureFailed { detail: Some(d) } => write!(f, "could not measure window: {d}"),
            Self::MeasureFailed { detail: None } => write!(f, "could not measure window"),
            Self::PositionFailed { detail: Some(d) } => {
                write!(f, "could not position window: {d}")
            }
            Self::PositionFailed { detail: None } => write!(f, "could not position window"),
            Self::MinSizeFailed => write!(f, "could not install window min-size subclass"),
        }
    }
}

impl std::error::Error for WindowError {}

/// Hotkey usada pelo aplicativo, analisada sem tocar nas APIs de registro do Windows para que a
/// configuração possa ser validada em qualquer lugar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeySpec {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Tecla canônica: `A`–`Z`, `0`–`9`, `F1`–`F24`, `Space`, `Enter`, `Tab`, setas etc.
    pub key: String,
}

const NAMED_KEYS: &[&str] = &[
    "Space",
    "Enter",
    "Tab",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Up",
    "Down",
    "Left",
    "Right",
];

impl HotkeySpec {
    /// Aceita combinações como `Ctrl+Shift+Space`, `Ctrl+Alt+P`, `Alt+Space`, `Win+Shift+K`
    /// (maiúsculas, espaços e ordem são livres). Exige ao menos um modificador entre Ctrl, Alt e
    /// Win (Shift sozinho atrapalharia a digitação) e exatamente uma tecla.
    pub fn parse(value: &str) -> Result<Self, HotkeyParseError> {
        let mut spec = Self {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            key: String::new(),
        };
        for raw in value.split('+') {
            let part = raw.trim();
            if part.is_empty() {
                return Err(HotkeyParseError::EmptyPart);
            }
            let flag = match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "ctl" => Some(&mut spec.ctrl),
                "alt" | "option" => Some(&mut spec.alt),
                "shift" => Some(&mut spec.shift),
                "win" | "windows" | "super" | "meta" | "cmd" => Some(&mut spec.win),
                _ => None,
            };
            match flag {
                Some(flag) => {
                    if *flag {
                        return Err(HotkeyParseError::DuplicateModifier(part.to_string()));
                    }
                    *flag = true;
                }
                None => {
                    if !spec.key.is_empty() {
                        return Err(HotkeyParseError::MultipleKeys);
                    }
                    spec.key = canonical_key(part)
                        .ok_or_else(|| HotkeyParseError::UnsupportedKey(part.to_string()))?;
                }
            }
        }
        if spec.key.is_empty() {
            return Err(HotkeyParseError::MissingKey);
        }
        if !(spec.ctrl || spec.alt || spec.win) {
            return Err(HotkeyParseError::NeedsModifier);
        }
        Ok(spec)
    }

    /// Monta o atalho a partir de uma tecla pressionada (`key` no formato do gpui: `p`, `1`, `space`,
    /// `f5`) e dos modificadores seguros no momento. Aceita `A`–`Z`, `0`–`9`, `Space` e `F1`–`F12`,
    /// com ao menos Ctrl, Alt ou Win (a mesma regra de `parse`).
    pub fn from_capture(
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
        key: &str,
    ) -> Result<Self, CaptureError> {
        let canonical = canonical_key(key.trim())
            .filter(|k| {
                k == "Space"
                    || (k.len() == 1)
                    || k.strip_prefix('F')
                        .and_then(|n| n.parse::<u8>().ok())
                        .is_some_and(|n| (1..=12).contains(&n))
            })
            .ok_or_else(|| CaptureError::UnsupportedKey(key.to_string()))?;
        if !(ctrl || alt || win) {
            return Err(CaptureError::NeedsModifier);
        }
        Ok(Self {
            ctrl,
            alt,
            shift,
            win,
            key: canonical,
        })
    }

    pub fn fallback() -> Self {
        Self::parse(FALLBACK_HOTKEY).expect("atalho de reserva válido")
    }

    pub fn default_hotkey() -> Self {
        Self::parse(DEFAULT_HOTKEY).expect("atalho padrão válido")
    }
}

impl fmt::Display for HotkeySpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.win, "Win"),
        ] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        write!(f, "{}", self.key)
    }
}

fn canonical_key(part: &str) -> Option<String> {
    let lower = part.to_ascii_lowercase();
    if lower.chars().count() == 1 {
        let c = lower.chars().next()?;
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase().to_string());
        }
        return None;
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())
        && (1..=24).contains(&n)
    {
        return Some(format!("F{n}"));
    }
    let lower = match lower.as_str() {
        "esc" | "escape" => return Some("Escape".into()),
        "return" => "enter",
        "del" => "delete",
        "ins" => "insert",
        "pgup" | "pageup" => "pageup",
        "pgdn" | "pagedown" => "pagedown",
        "spacebar" => "space",
        other => other,
    };
    NAMED_KEYS
        .iter()
        .find(|k| k.eq_ignore_ascii_case(lower))
        .map(|k| (*k).to_string())
}

/// Detalhes estruturados quando foi preciso usar o atalho de reserva (para localização na UI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyFallback {
    pub requested: HotkeySpec,
    pub reason: HotkeyError,
    pub active: HotkeySpec,
}

/// Resultado do registro com reserva automática.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyOutcome {
    /// Atalho realmente ativo.
    pub active: HotkeySpec,
    /// Aviso de diagnóstico (para log interno) quando foi preciso usar o atalho de reserva.
    pub warning: Option<String>,
    /// Dados estruturados do fallback para formatação localizada.
    pub fallback: Option<HotkeyFallback>,
}

/// Tenta registrar `requested`; se estiver ocupado, tenta `Ctrl+Alt+P`. `register` é injetado para
/// que a lógica seja testável sem o Windows.
pub fn register_with_fallback(
    requested: &HotkeySpec,
    mut register: impl FnMut(&HotkeySpec) -> Result<(), HotkeyError>,
) -> Result<HotkeyOutcome, HotkeyError> {
    let first = match register(requested) {
        Ok(()) => {
            return Ok(HotkeyOutcome {
                active: requested.clone(),
                warning: None,
                fallback: None,
            });
        }
        Err(e) => e,
    };
    let fallback = HotkeySpec::fallback();
    if *requested == fallback {
        return Err(HotkeyError::RequestedFallbackFailed {
            requested: requested.clone(),
            detail: first.detail_str().map(str::to_string),
        });
    }
    match register(&fallback) {
        Ok(()) => Ok(HotkeyOutcome {
            warning: Some(format!(
                "Hotkey {requested} unavailable ({first}); falling back to {fallback}"
            )),
            fallback: Some(HotkeyFallback {
                requested: requested.clone(),
                reason: first,
                active: fallback.clone(),
            }),
            active: fallback,
        }),
        Err(second) => Err(HotkeyError::FallbackUnavailable {
            requested: requested.clone(),
            fallback,
            requested_detail: first.detail_str().map(str::to_string),
            fallback_detail: second.detail_str().map(str::to_string),
        }),
    }
}

/// Troca um registro por outro: **desregistra o anterior primeiro** e só então registra o novo;
/// se o novo falhar (ocupado por outro programa), registra o anterior de volta. Assim nunca ficam
/// dois atalhos ativos nem nenhum. `register` e `unregister` são injetados para testar sem Windows.
pub fn swap_registration<T: Clone, E>(
    previous: Option<&T>,
    next: &T,
    mut unregister: impl FnMut(&T),
    mut register: impl FnMut(&T) -> Result<(), E>,
) -> Result<(), E> {
    if let Some(old) = previous {
        unregister(old);
    }
    match register(next) {
        Ok(()) => Ok(()),
        Err(error) => {
            if let Some(old) = previous {
                let _ = register(old);
            }
            Err(error)
        }
    }
}

/// Política de atalho de colagem escolhida nas preferências:
/// - `auto`: detecta terminais conhecidos (e executáveis extras) para usar `Ctrl+Shift+V`,
///   caindo para `Ctrl+V` em editores, navegadores ou quando não for possível identificar o alvo.
/// - `ctrl-v`: força `Ctrl+V` em todas as janelas.
/// - `ctrl-shift-v`: força `Ctrl+Shift+V` em todas as janelas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PastePolicy {
    #[default]
    Auto,
    CtrlV,
    CtrlShiftV,
}

/// Executáveis de terminais no Windows que esperam `Ctrl+Shift+V` no modo `Auto`.
pub const BUILTIN_CTRL_SHIFT_V_APPS: &[&str] = &[
    "windowsterminal.exe",
    "wt.exe",
    "wezterm-gui.exe",
    "alacritty.exe",
    "mintty.exe",
    "kitty.exe",
    "rio.exe",
    "hyper.exe",
    "tabby.exe",
    "conemu.exe",
    "conemu64.exe",
    "warp.exe",
];

impl PastePolicy {
    /// Valores das preferências: `auto`, `ctrl-v` e `ctrl-shift-v`; desconhecido vira `Auto`.
    pub fn from_pref(value: &str) -> Self {
        let trimmed = value.trim();
        if trimmed.eq_ignore_ascii_case("ctrl-v") {
            Self::CtrlV
        } else if trimmed.eq_ignore_ascii_case("ctrl-shift-v") {
            Self::CtrlShiftV
        } else {
            Self::Auto
        }
    }

    pub fn as_pref(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::CtrlV => "ctrl-v",
            Self::CtrlShiftV => "ctrl-shift-v",
        }
    }

    /// Resolve a política para o atalho concreto a enviar via `SendInput`.
    pub fn resolve(self, target_exe: Option<&str>, custom_ctrl_shift_apps: &[String]) -> PasteMode {
        resolve_paste_mode(self, target_exe, custom_ctrl_shift_apps)
    }
}

/// Extrai o nome-base do executável, removendo espaços, aspas e diretórios opcionais (`\` ou `/`).
pub fn normalize_executable_basename(raw: &str) -> Option<&str> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let basename = trimmed.rsplit(['\\', '/']).next()?.trim();
    (!basename.is_empty()).then_some(basename)
}

/// Analisa uma lista digitada pelo usuário (separada por vírgula, ponto e vírgula ou quebra de
/// linha) em nomes-base normalizados, sem vazios nem duplicatas (case-insensitive).
pub fn parse_paste_override_apps(raw: &str) -> Vec<String> {
    let mut apps: Vec<String> = Vec::new();
    for entry in raw.split([',', ';', '\n', '\r']) {
        let Some(name) = normalize_executable_basename(entry) else {
            continue;
        };
        if !apps
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(name))
        {
            apps.push(name.to_string());
        }
    }
    apps
}

/// Formata a lista de executáveis extras para exibição no campo de texto das Configurações.
pub fn format_paste_override_apps(apps: &[String]) -> String {
    apps.iter()
        .filter_map(|raw| normalize_executable_basename(raw))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Resolve a política de colagem, o executável alvo opcional e os overrides do usuário para
/// `PasteMode::CtrlV` ou `PasteMode::CtrlShiftV`.
pub fn resolve_paste_mode(
    policy: PastePolicy,
    target_exe: Option<&str>,
    custom_ctrl_shift_apps: &[String],
) -> PasteMode {
    match policy {
        PastePolicy::CtrlV => PasteMode::CtrlV,
        PastePolicy::CtrlShiftV => PasteMode::CtrlShiftV,
        PastePolicy::Auto => {
            let Some(target) = target_exe.and_then(normalize_executable_basename) else {
                return PasteMode::CtrlV;
            };
            let is_builtin = BUILTIN_CTRL_SHIFT_V_APPS
                .iter()
                .any(|app| target.eq_ignore_ascii_case(app));
            if is_builtin {
                return PasteMode::CtrlShiftV;
            }
            let is_custom = custom_ctrl_shift_apps
                .iter()
                .filter_map(|raw| normalize_executable_basename(raw))
                .any(|app| target.eq_ignore_ascii_case(app));
            if is_custom {
                PasteMode::CtrlShiftV
            } else {
                PasteMode::CtrlV
            }
        }
    }
}

/// Variante preguiçosa de [`resolve_paste_mode`] que só consulta o processo alvo no modo `Auto`.
pub fn resolve_paste_mode_with<F>(
    policy: PastePolicy,
    custom_ctrl_shift_apps: &[String],
    lookup_target_exe: F,
) -> PasteMode
where
    F: FnOnce() -> Option<String>,
{
    match policy {
        PastePolicy::CtrlV => PasteMode::CtrlV,
        PastePolicy::CtrlShiftV => PasteMode::CtrlShiftV,
        PastePolicy::Auto => {
            let target = lookup_target_exe();
            resolve_paste_mode(policy, target.as_deref(), custom_ctrl_shift_apps)
        }
    }
}

/// Qual atalho de colagem o alvo espera: `Ctrl+V` (editores, navegadores) ou `Ctrl+Shift+V`
/// (terminais). O PromptLens nunca envia `Enter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PasteMode {
    #[default]
    CtrlV,
    CtrlShiftV,
}

impl PasteMode {
    /// Valores das preferências: `ctrl-v` e `ctrl-shift-v`; qualquer outro vira `Ctrl+V`.
    pub fn from_pref(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("ctrl-shift-v") {
            Self::CtrlShiftV
        } else {
            Self::CtrlV
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlV => "Ctrl+V",
            Self::CtrlShiftV => "Ctrl+Shift+V",
        }
    }
}

/// Executáveis de gerenciadores de senha e diálogos de credencial no Windows onde a expansão
/// automática de gatilhos é sempre ignorada por segurança.
pub const BUILTIN_TRIGGER_BLOCKED_APPS: &[&str] = &[
    "1password.exe",
    "bitwarden.exe",
    "keepass.exe",
    "keepassxc.exe",
    "dashlane.exe",
    "lastpass.exe",
    "nordpass.exe",
    "enpass.exe",
    "roboform.exe",
    "protonpass.exe",
    "keeperpasswordmanager.exe",
    "credentialuibroker.exe",
    "consent.exe",
    "lockapp.exe",
];

/// Retorna `true` se o executável alvo está na lista padrão de aplicativos sensíveis ou na lista
/// personalizada de bloqueio configurada pelo usuário (comparação case-insensitive por nome-base).
pub fn is_trigger_app_blocked(target_exe: Option<&str>, custom_blocked_apps: &[String]) -> bool {
    let Some(target) = target_exe.and_then(normalize_executable_basename) else {
        return false;
    };
    let is_builtin = BUILTIN_TRIGGER_BLOCKED_APPS
        .iter()
        .any(|app| target.eq_ignore_ascii_case(app));
    if is_builtin {
        return true;
    }
    custom_blocked_apps
        .iter()
        .filter_map(|raw| normalize_executable_basename(raw))
        .any(|app| target.eq_ignore_ascii_case(app))
}

/// Erro ao instalar ou encerrar o hook de teclado de baixo nível (`WH_KEYBOARD_LL`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyboardHookError {
    ThreadSpawnFailed { detail: Option<String> },
    InstallFailed { detail: Option<String> },
}

impl fmt::Display for KeyboardHookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ThreadSpawnFailed { detail: Some(d) } => {
                write!(f, "could not spawn keyboard hook thread: {d}")
            }
            Self::ThreadSpawnFailed { detail: None } => {
                write!(f, "could not spawn keyboard hook thread")
            }
            Self::InstallFailed { detail: Some(d) } => {
                write!(f, "SetWindowsHookExW(WH_KEYBOARD_LL) failed: {d}")
            }
            Self::InstallFailed { detail: None } => {
                write!(f, "SetWindowsHookExW(WH_KEYBOARD_LL) failed")
            }
        }
    }
}

impl std::error::Error for KeyboardHookError {}

/// O Windows (UIPI) bloqueia entrada simulada de um processo comum para uma janela elevada.
pub fn uipi_blocks(target_elevated: bool, self_elevated: bool) -> bool {
    target_elevated && !self_elevated
}

pub trait SecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError>;
    fn set(&self, key: &str, value: &str) -> Result<(), SecretError>;
    /// Remove o segredo (inexistente não é erro).
    fn delete(&self, key: &str) -> Result<(), SecretError>;
}

/// Abre um agente de linha de comando em um terminal externo (ver `crate::terminal`).
pub trait TerminalLauncher {
    fn launch(&self, request: &crate::terminal::LaunchRequest) -> Result<(), TerminalLaunchError>;
}

/// Abre um arquivo no editor (ver `crate::opener`).
pub trait FileOpener {
    fn open(&self, request: &crate::opener::OpenRequest) -> Result<(), FileOpenError>;
}

pub trait Notifier {
    fn notify(&self, title: &str, body: &str) -> Result<(), String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_world_combinations_case_insensitively() {
        let cases = [
            ("ctrl + SHIFT + space", "Ctrl+Shift+Space"),
            ("Ctrl+Alt+P", "Ctrl+Alt+P"),
            ("alt+space", "Alt+Space"),
            ("Ctrl+Shift+P", "Ctrl+Shift+P"),
            ("shift+ctrl+f5", "Ctrl+Shift+F5"),
            ("Win+Shift+K", "Shift+Win+K"),
            ("control+esc", "Ctrl+Escape"),
            ("Ctrl+1", "Ctrl+1"),
        ];
        for (input, canonical) in cases {
            let spec = HotkeySpec::parse(input).unwrap_or_else(|e| panic!("{input}: {e}"));
            assert_eq!(spec.to_string(), canonical, "{input}");
            assert_eq!(
                HotkeySpec::parse(canonical).unwrap(),
                spec,
                "canônico faz round-trip"
            );
        }
        let spec = HotkeySpec::parse("Ctrl+Alt+P").unwrap();
        assert!(spec.ctrl && spec.alt && !spec.shift && !spec.win && spec.key == "P");
    }

    #[test]
    fn every_common_key_parses_and_round_trips() {
        let mut keys: Vec<String> = ('A'..='Z').map(String::from).collect();
        keys.extend(('0'..='9').map(String::from));
        keys.extend((1..=12).map(|n| format!("F{n}")));
        keys.push("Space".into());
        assert_eq!(keys.len(), 26 + 10 + 12 + 1);
        for key in keys {
            let text = format!("Ctrl+Alt+{key}");
            let spec = HotkeySpec::parse(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(spec.to_string(), text);
            // o que o gravador manda (minúsculas, como o gpui) dá o mesmo atalho
            let captured =
                HotkeySpec::from_capture(true, true, false, false, &key.to_lowercase()).unwrap();
            assert_eq!(captured, spec, "{key}");
        }
    }

    #[test]
    fn capture_requires_a_modifier_and_a_supported_key() {
        let ok = HotkeySpec::from_capture(true, true, false, false, "p").unwrap();
        assert_eq!(ok.to_string(), "Ctrl+Alt+P");
        assert_eq!(
            HotkeySpec::from_capture(true, false, true, false, "space")
                .unwrap()
                .to_string(),
            "Ctrl+Shift+Space"
        );
        assert_eq!(
            HotkeySpec::from_capture(false, true, false, false, "f12")
                .unwrap()
                .to_string(),
            "Alt+F12"
        );
        assert_eq!(
            HotkeySpec::from_capture(false, false, false, true, "1")
                .unwrap()
                .to_string(),
            "Win+1"
        );
        // sem Ctrl/Alt/Win (Shift sozinho não conta)
        assert_eq!(
            HotkeySpec::from_capture(false, false, true, false, "p"),
            Err(CaptureError::NeedsModifier)
        );
        assert_eq!(
            HotkeySpec::from_capture(false, false, false, false, "f5"),
            Err(CaptureError::NeedsModifier)
        );
        // teclas fora do conjunto do gravador
        for bad in [
            "enter",
            "tab",
            "up",
            "escape",
            "f13",
            "f0",
            "ç",
            "",
            "pageup",
            "backspace",
        ] {
            assert_eq!(
                HotkeySpec::from_capture(true, false, false, false, bad),
                Err(CaptureError::UnsupportedKey(bad.to_string())),
                "{bad}"
            );
        }
    }

    #[test]
    fn presets_are_canonical_and_valid() {
        for preset in PRESET_HOTKEYS {
            assert_eq!(HotkeySpec::parse(preset).unwrap().to_string(), preset);
        }
        assert!(
            PRESET_HOTKEYS.contains(&DEFAULT_HOTKEY) && PRESET_HOTKEYS.contains(&FALLBACK_HOTKEY)
        );
    }

    #[test]
    fn swap_unregisters_the_previous_before_registering_the_new_one() {
        let log = std::cell::RefCell::new(Vec::<String>::new());
        let result: Result<(), HotkeyError> = swap_registration(
            Some(&"old".to_string()),
            &"new".to_string(),
            |k| log.borrow_mut().push(format!("unregister {k}")),
            |k| {
                log.borrow_mut().push(format!("register {k}"));
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(*log.borrow(), ["unregister old", "register new"]);
    }

    #[test]
    fn swap_restores_the_previous_hotkey_when_the_new_one_is_taken() {
        let log = std::cell::RefCell::new(Vec::<String>::new());
        let busy_err = HotkeyError::RegistrationFailed {
            detail: Some("in use".into()),
        };
        let result = swap_registration(
            Some(&"old".to_string()),
            &"busy".to_string(),
            |k| log.borrow_mut().push(format!("unregister {k}")),
            |k| {
                log.borrow_mut().push(format!("register {k}"));
                if k == "busy" {
                    Err(busy_err.clone())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result, Err(busy_err));
        assert_eq!(
            *log.borrow(),
            ["unregister old", "register busy", "register old"]
        );
        // sem anterior: só tenta o novo
        log.borrow_mut().clear();
        let none: Option<&String> = None;
        assert!(
            swap_registration(
                none,
                &"busy".to_string(),
                |_| unreachable!(),
                |_| Err(HotkeyError::RegistrationFailed { detail: None })
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_invalid_hotkeys() {
        let cases = [
            ("", HotkeyParseError::EmptyPart),
            ("Space", HotkeyParseError::NeedsModifier),
            ("P", HotkeyParseError::NeedsModifier),
            ("Shift+P", HotkeyParseError::NeedsModifier),
            ("Ctrl+", HotkeyParseError::EmptyPart),
            ("Ctrl+Shift", HotkeyParseError::MissingKey),
            (
                "Ctrl+Ctrl+P",
                HotkeyParseError::DuplicateModifier("Ctrl".into()),
            ),
            ("Ctrl+A+B", HotkeyParseError::MultipleKeys),
            ("Ctrl+Ç", HotkeyParseError::UnsupportedKey("Ç".into())),
            ("Ctrl+F25", HotkeyParseError::UnsupportedKey("F25".into())),
            ("Ctrl++", HotkeyParseError::EmptyPart),
        ];
        for (bad, expected) in cases {
            assert_eq!(
                HotkeySpec::parse(bad),
                Err(expected),
                "deveria rejeitar '{bad}'"
            );
        }
    }

    #[test]
    fn falls_back_to_ctrl_alt_p_when_the_hotkey_is_taken() {
        let requested = HotkeySpec::parse("Ctrl+Shift+Space").unwrap();
        let mut tried = Vec::new();
        let outcome = register_with_fallback(&requested, |spec| {
            tried.push(spec.to_string());
            if spec.to_string() == "Ctrl+Shift+Space" {
                Err(HotkeyError::RegistrationFailed {
                    detail: Some("in use".into()),
                })
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(tried, ["Ctrl+Shift+Space", "Ctrl+Alt+P"]);
        assert_eq!(outcome.active, HotkeySpec::fallback());
        let fb = outcome.fallback.unwrap();
        assert_eq!(fb.requested, requested);
        assert_eq!(fb.active, HotkeySpec::fallback());
        assert_eq!(
            fb.reason,
            HotkeyError::RegistrationFailed {
                detail: Some("in use".into()),
            }
        );
        let warning = outcome.warning.unwrap();
        assert!(warning.contains("Ctrl+Shift+Space") && warning.contains("Ctrl+Alt+P"));
    }

    #[test]
    fn no_warning_when_the_hotkey_registers_and_error_when_nothing_works() {
        let requested = HotkeySpec::parse("Alt+Space").unwrap();
        let ok = register_with_fallback(&requested, |_| Ok(())).unwrap();
        assert!(ok.warning.is_none() && ok.fallback.is_none() && ok.active == requested);
        let err = register_with_fallback(&requested, |_| {
            Err(HotkeyError::RegistrationFailed {
                detail: Some("x".into()),
            })
        })
        .unwrap_err();
        assert_eq!(
            err,
            HotkeyError::FallbackUnavailable {
                requested: requested.clone(),
                fallback: HotkeySpec::fallback(),
                requested_detail: Some("x".into()),
                fallback_detail: Some("x".into()),
            }
        );
        // Reserva pedida e ocupada: só uma tentativa.
        let mut n = 0;
        let err = register_with_fallback(&HotkeySpec::fallback(), |_| {
            n += 1;
            Err(HotkeyError::RegistrationFailed {
                detail: Some("x".into()),
            })
        })
        .unwrap_err();
        assert_eq!(n, 1);
        assert_eq!(
            err,
            HotkeyError::RequestedFallbackFailed {
                requested: HotkeySpec::fallback(),
                detail: Some("x".into()),
            }
        );
    }

    #[test]
    fn paste_mode_and_uipi_rules() {
        assert_eq!(PasteMode::from_pref("ctrl-shift-v"), PasteMode::CtrlShiftV);
        assert_eq!(PasteMode::from_pref("ctrl-v"), PasteMode::CtrlV);
        assert_eq!(PasteMode::from_pref("???"), PasteMode::CtrlV);
        assert!(uipi_blocks(true, false));
        assert!(
            !uipi_blocks(true, true) && !uipi_blocks(false, false) && !uipi_blocks(false, true)
        );
    }

    #[test]
    fn paste_policy_parses_and_defaults_to_auto() {
        assert_eq!(PastePolicy::default(), PastePolicy::Auto);
        assert_eq!(PastePolicy::from_pref("auto"), PastePolicy::Auto);
        assert_eq!(PastePolicy::from_pref(" AUTO "), PastePolicy::Auto);
        assert_eq!(PastePolicy::from_pref("ctrl-v"), PastePolicy::CtrlV);
        assert_eq!(PastePolicy::from_pref(" CTRL-V "), PastePolicy::CtrlV);
        assert_eq!(
            PastePolicy::from_pref("ctrl-shift-v"),
            PastePolicy::CtrlShiftV
        );
        assert_eq!(
            PastePolicy::from_pref("Ctrl-Shift-V"),
            PastePolicy::CtrlShiftV
        );
        assert_eq!(PastePolicy::from_pref(""), PastePolicy::Auto);
        assert_eq!(PastePolicy::from_pref("unknown"), PastePolicy::Auto);
        assert_eq!(PastePolicy::Auto.as_pref(), "auto");
        assert_eq!(PastePolicy::CtrlV.as_pref(), "ctrl-v");
        assert_eq!(PastePolicy::CtrlShiftV.as_pref(), "ctrl-shift-v");
    }

    #[test]
    fn auto_policy_detects_builtin_terminals_case_insensitively() {
        for app in BUILTIN_CTRL_SHIFT_V_APPS {
            assert_eq!(
                resolve_paste_mode(PastePolicy::Auto, Some(app), &[]),
                PasteMode::CtrlShiftV,
                "expected built-in terminal {app} to use Ctrl+Shift+V"
            );
            let upper = app.to_ascii_uppercase();
            assert_eq!(
                resolve_paste_mode(PastePolicy::Auto, Some(&upper), &[]),
                PasteMode::CtrlShiftV,
                "expected uppercase {upper} to use Ctrl+Shift+V"
            );
            let full_path = format!(r"C:\Program Files\Term\{app}");
            assert_eq!(
                resolve_paste_mode(PastePolicy::Auto, Some(&full_path), &[]),
                PasteMode::CtrlShiftV
            );
        }
        assert_eq!(
            resolve_paste_mode(PastePolicy::Auto, Some("code.exe"), &[]),
            PasteMode::CtrlV
        );
        assert_eq!(
            resolve_paste_mode(PastePolicy::Auto, Some("chrome.exe"), &[]),
            PasteMode::CtrlV
        );
    }

    #[test]
    fn auto_policy_matches_custom_overrides_and_falls_back_safely() {
        let custom = vec![
            "  MyTerm.EXE ".to_string(),
            r"C:\Tools\CustomShell\shell.exe".to_string(),
            "".to_string(),
            "   ".to_string(),
        ];
        assert_eq!(
            resolve_paste_mode(PastePolicy::Auto, Some("myterm.exe"), &custom),
            PasteMode::CtrlShiftV
        );
        assert_eq!(
            resolve_paste_mode(PastePolicy::Auto, Some("SHELL.EXE"), &custom),
            PasteMode::CtrlShiftV
        );
        assert_eq!(
            resolve_paste_mode(PastePolicy::Auto, Some("notepad.exe"), &custom),
            PasteMode::CtrlV
        );
        // Missing, empty, or directory-only target names fall back safely to Ctrl+V.
        assert_eq!(
            resolve_paste_mode(PastePolicy::Auto, None, &custom),
            PasteMode::CtrlV
        );
        assert_eq!(
            resolve_paste_mode(PastePolicy::Auto, Some(""), &custom),
            PasteMode::CtrlV
        );
        assert_eq!(
            resolve_paste_mode(PastePolicy::Auto, Some("   "), &custom),
            PasteMode::CtrlV
        );
        assert_eq!(
            resolve_paste_mode(PastePolicy::Auto, Some(r"C:\Windows\"), &custom),
            PasteMode::CtrlV
        );
    }

    #[test]
    fn explicit_policies_override_target_detection_and_skip_lookup() {
        let custom = vec!["myterm.exe".to_string()];
        let mut called = false;
        assert_eq!(
            resolve_paste_mode_with(PastePolicy::CtrlV, &custom, || {
                called = true;
                Some("windowsterminal.exe".to_string())
            }),
            PasteMode::CtrlV
        );
        assert!(!called);

        assert_eq!(
            resolve_paste_mode_with(PastePolicy::CtrlShiftV, &custom, || {
                called = true;
                Some("code.exe".to_string())
            }),
            PasteMode::CtrlShiftV
        );
        assert!(!called);

        assert_eq!(
            resolve_paste_mode_with(PastePolicy::Auto, &custom, || {
                called = true;
                Some("myterm.exe".to_string())
            }),
            PasteMode::CtrlShiftV
        );
        assert!(called);
    }

    #[test]
    fn parses_and_formats_custom_override_app_lists() {
        let parsed = parse_paste_override_apps(
            "  myterm.exe, C:\\Tools\\Custom.EXE ; MYTERM.EXE\n \"/usr/bin/foo.exe\" , , C:\\dir\\ ",
        );
        assert_eq!(parsed, vec!["myterm.exe", "Custom.EXE", "foo.exe"]);
        assert_eq!(
            format_paste_override_apps(&parsed),
            "myterm.exe, Custom.EXE, foo.exe"
        );
        assert!(parse_paste_override_apps(" , ; \n ").is_empty());
    }

    #[test]
    fn trigger_app_blocklist_matches_builtin_and_custom_apps_case_insensitively() {
        assert!(is_trigger_app_blocked(Some("1Password.exe"), &[]));
        assert!(is_trigger_app_blocked(
            Some(r"C:\Program Files\KeePassXC\KeePassXC.exe"),
            &[]
        ));
        assert!(is_trigger_app_blocked(Some("bitwarden.exe"), &[]));
        assert!(is_trigger_app_blocked(Some("CredentialUIBroker.exe"), &[]));
        assert!(!is_trigger_app_blocked(Some("Code.exe"), &[]));
        assert!(!is_trigger_app_blocked(None, &[]));

        let custom = vec!["myvault.exe".to_string(), r"C:\Apps\SecretPad.EXE".into()];
        assert!(is_trigger_app_blocked(Some("MYVAULT.EXE"), &custom));
        assert!(is_trigger_app_blocked(
            Some(r"D:\Tools\secretpad.exe"),
            &custom
        ));
        assert!(!is_trigger_app_blocked(Some("notepad.exe"), &custom));
    }
}
