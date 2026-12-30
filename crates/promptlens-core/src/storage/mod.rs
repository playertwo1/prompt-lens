//! Persistência local em `%APPDATA%\PromptLens` (D5/D11).
//!
//! - configurações, perfis, regras, estruturas, projetos e telemetria em JSON (escrita atômica);
//! - histórico em SQLite com FTS5 (`history`);
//! - anexos em `attachments/` (módulo `attachments`);
//! - **nenhuma chave de API**: elas vivem só no `SecretStore` do sistema. Os tipos salvos nem têm
//!   campo para isso e `save_json` ainda recusa qualquer coisa que pareça um segredo.
//!
//! O diretório é sempre configurável; os testes usam pastas temporárias. Um diretório dentro de um
//! repositório Git é recusado (o app nunca escreve configuração em repositórios do usuário).

pub mod agent_history;
pub mod history;
pub mod retention;
pub mod sync;

use crate::context::secrets::contains_secret;
use crate::eval_structure::{
    EvalCase, default_eval_cases, merge_eval_cases, parse_eval_cases_json, sanitize_eval_cases,
};
use crate::fallback::{FallbackOn, Telemetry};
use crate::presets::{Profile, normalize_profile};
use crate::quick::{QuickLibrary, sanitize_library};
use crate::rules::{Rule, Structure, sanitize_rules, sanitize_structures};
use crate::tokens::TokenEncoding;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

pub const MAX_RECENT_PROJECTS: usize = 20;
pub const SESSION_DRAFT_FILE: &str = "session-draft.json";
pub const SWARM_DRAFT_FILE: &str = "swarm-draft.json";

/// Qual arquivo protegido foi recusado pela guarda de segredos em texto claro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretGuardTarget {
    Settings,
    Profiles,
    Prefs,
    SyncFile,
    SessionDraft,
    SwarmDraft,
    McpServers,
}

impl fmt::Display for SecretGuardTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Settings => write!(f, "settings.json"),
            Self::Profiles => write!(f, "profiles.json"),
            Self::Prefs => write!(f, "ui-prefs.json"),
            Self::SyncFile => write!(f, "sync.json"),
            Self::SessionDraft => write!(f, "session-draft.json"),
            Self::SwarmDraft => write!(f, "swarm-draft.json"),
            Self::McpServers => write!(f, "mcp-servers.json"),
        }
    }
}

#[derive(Debug)]
pub enum StorageError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Sql(rusqlite::Error),
    /// O diretório de dados estaria dentro de um repositório Git.
    InsideRepository(PathBuf),
    /// O conteúdo a gravar parece conter uma chave/segredo em texto puro.
    SecretDetected(SecretGuardTarget),
    InvalidProfile(String),
    NotFound,
    /// O arquivo de sync foi gravado por uma versão mais nova do PromptLens.
    UnsupportedSyncVersion(u32),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StorageError::Io(e) => write!(f, "storage I/O error: {e}"),
            StorageError::Json(e) => write!(f, "invalid JSON: {e}"),
            StorageError::Sql(e) => write!(f, "SQLite history error: {e}"),
            StorageError::InsideRepository(p) => write!(
                f,
                "data directory cannot be inside a Git repository: {}",
                p.display()
            ),
            StorageError::SecretDetected(target) => {
                write!(f, "refused to write plaintext secret to {target}")
            }
            StorageError::InvalidProfile(id) => write!(f, "invalid profile: {id}"),
            StorageError::NotFound => write!(f, "not found"),
            StorageError::UnsupportedSyncVersion(v) => {
                write!(f, "unsupported sync file version: {v}")
            }
        }
    }
}

impl std::error::Error for StorageError {}

impl From<std::io::Error> for StorageError {
    fn from(e: std::io::Error) -> Self {
        StorageError::Io(e)
    }
}
impl From<serde_json::Error> for StorageError {
    fn from(e: serde_json::Error) -> Self {
        StorageError::Json(e)
    }
}
impl From<rusqlite::Error> for StorageError {
    fn from(e: rusqlite::Error) -> Self {
        StorageError::Sql(e)
    }
}

pub type Result<T> = std::result::Result<T, StorageError>;

/// Normalização pura de um caminho de projeto (sem I/O de disco): `/` como separador,
/// sem `\\?\`, sem barra final (preservando `/` e `C:/`) e em minúsculas no Windows.
pub fn normalize_project_key(path: &Path) -> String {
    let mut s = path.to_string_lossy().replace('\\', "/");
    if let Some(rest) = s.strip_prefix("//?/") {
        s = rest.to_string();
    }
    while s.len() > 1 && s.ends_with('/') && !s.ends_with(":/") {
        s.pop();
    }
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// Chave canônica de um projeto: caminho real, `/` como separador, sem `\\?\`, sem barra final e
/// em minúsculas no Windows (sistema de arquivos sem distinção de caixa).
pub fn canonical_project_key(path: &Path) -> String {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    normalize_project_key(&real)
}

/// Lê um arquivo JSON opcional. Devolve `Ok(None)` quando o arquivo não existe ou está vazio/só espaços.
pub fn read_json_optional<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(None),
        Ok(text) => Ok(Some(serde_json::from_str(&text)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn absolutize_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|c| c.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

fn normalized_write_lock_key(path: &Path) -> String {
    let resolved = match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => {
            let parent_dir = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            std::fs::canonicalize(parent_dir)
                .map(|real_parent| real_parent.join(name))
                .unwrap_or_else(|_| absolutize_path(path))
        }
        _ => std::fs::canonicalize(path).unwrap_or_else(|_| absolutize_path(path)),
    };
    normalize_project_key(&resolved)
}

fn atomic_write_lock(path: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    let key = normalized_write_lock_key(path);
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    Arc::clone(guard.entry(key).or_insert_with(|| Arc::new(Mutex::new(()))))
}

fn create_unique_tmp_file(path: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    let pid = std::process::id();
    loop {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".{pid}.{seq}.tmp"));
        let tmp = PathBuf::from(tmp);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Grava texto de forma atômica (arquivo temporário único + `sync_all` + `rename`), criando
/// diretórios pai quando necessário e serializando gravações concorrentes no mesmo caminho.
/// Quando `secret_guard` é `Some(target)`, recusa gravar conteúdo com cara de segredo antes de tocar o disco.
pub fn write_text_atomic(
    path: &Path,
    text: &str,
    secret_guard: Option<SecretGuardTarget>,
) -> Result<()> {
    if let Some(target) = secret_guard
        && contains_secret(text)
    {
        return Err(StorageError::SecretDetected(target));
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let path_lock = atomic_write_lock(path);
    let _path_guard = path_lock.lock().unwrap_or_else(|e| e.into_inner());

    let (tmp, mut file) = create_unique_tmp_file(path)?;
    let write_res = (|| -> std::io::Result<()> {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err.into());
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

/// Grava JSON de forma atômica (arquivo temporário único + `sync_all` + `rename`), criando
/// diretórios pai quando necessário e serializando gravações concorrentes no mesmo caminho.
/// Quando `secret_guard` é `Some(target)`, recusa gravar conteúdo com cara de segredo antes de tocar o disco.
pub fn write_json_atomic<T: Serialize>(
    path: &Path,
    value: &T,
    secret_guard: Option<SecretGuardTarget>,
) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    write_text_atomic(path, &text, secret_guard)
}

/// Copia um arquivo corrompido para `<arquivo>.<timestamp>.corrupt.bak` antes de cair nos padrões.
pub fn backup_corrupt_file(path: &Path) -> Option<PathBuf> {
    if !path.is_file() {
        return None;
    }
    let mut backup = path.as_os_str().to_owned();
    backup.push(format!(".{}.corrupt.bak", now_ms()));
    let backup = PathBuf::from(backup);
    std::fs::copy(path, &backup).ok()?;
    Some(backup)
}

static ID_SEQ: AtomicU64 = AtomicU64::new(0);

/// Id curto único (relógio + contador), sem depender de `uuid`.
pub fn new_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!(
        "{:x}{:03x}",
        nanos,
        ID_SEQ.fetch_add(1, Ordering::Relaxed) & 0xfff
    )
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn inside_git_repo(dir: &Path) -> bool {
    let abs = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|c| c.join(dir))
            .unwrap_or_else(|_| dir.to_path_buf())
    };
    abs.ancestors().any(|a| a.join(".git").exists())
}

// ---------------------------------------------------------------------------
// Tipos salvos
// ---------------------------------------------------------------------------

/// Quais domínios participam do Sync multi-máquina e do Export/Import JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncScope {
    pub rules: bool,
    pub structures: bool,
    pub quick_prompts: bool,
}

impl Default for SyncScope {
    fn default() -> Self {
        Self {
            rules: true,
            structures: true,
            quick_prompts: true,
        }
    }
}

impl SyncScope {
    pub fn any(self) -> bool {
        self.rules || self.structures || self.quick_prompts
    }
}

/// Prefixo usado em `Settings::style` para referenciar um estilo personalizado salvo por ID.
pub const CUSTOM_STYLE_PREFIX: &str = "custom:";

/// Formata a tag persistida em `Settings::style` para o estilo personalizado `id`.
pub fn custom_style_tag(id: &str) -> String {
    format!("{CUSTOM_STYLE_PREFIX}{id}")
}

/// Extrai o `id` de uma tag `"custom:<id>"`, rejeitando IDs vazios.
pub fn parse_custom_style_tag(tag: &str) -> Option<&str> {
    tag.strip_prefix(CUSTOM_STYLE_PREFIX)
        .filter(|id| !id.is_empty())
}

/// Cor segura para o tema (Dark/Light) associada a um estilo personalizado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CustomStyleColor {
    Tangerine,
    #[default]
    Amber,
    Emerald,
    Coral,
    Slate,
}

impl CustomStyleColor {
    pub const ALL: [CustomStyleColor; 5] = [
        CustomStyleColor::Tangerine,
        CustomStyleColor::Amber,
        CustomStyleColor::Emerald,
        CustomStyleColor::Coral,
        CustomStyleColor::Slate,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CustomStyleColor::Tangerine => "tangerine",
            CustomStyleColor::Amber => "amber",
            CustomStyleColor::Emerald => "emerald",
            CustomStyleColor::Coral => "coral",
            CustomStyleColor::Slate => "slate",
        }
    }

    pub fn parse(tag: &str) -> Self {
        match tag.trim().to_ascii_lowercase().as_str() {
            "tangerine" => CustomStyleColor::Tangerine,
            "amber" => CustomStyleColor::Amber,
            "emerald" => CustomStyleColor::Emerald,
            "coral" => CustomStyleColor::Coral,
            "slate" => CustomStyleColor::Slate,
            _ => CustomStyleColor::Amber,
        }
    }
}

impl Serialize for CustomStyleColor {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for CustomStyleColor {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::parse(&raw))
    }
}

/// Preset de estilo personalizado nomeado e identificado por cor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomStyle {
    pub id: String,
    pub name: String,
    pub instructions: String,
    #[serde(default)]
    pub color: CustomStyleColor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Idioma da interface: `pt-BR` ou `en`.
    pub ui_language: String,
    /// Idioma de saída do prompt: `auto` ou código (`en`, `pt`...).
    pub output_language: String,
    /// Alvo de otimização: `user_prompt` (padrão) ou `system_prompt`.
    pub optimization_target: crate::prompts::OptimizationTarget,
    pub style: String,
    pub structure_id: Option<String>,
    pub agent: Option<String>,
    pub context_level: String,
    /// Codificação BPE usada para contagem e orçamento de tokens (`o200k_base` ou `cl100k_base`).
    #[serde(rename = "bpeEncoding")]
    pub token_encoding: TokenEncoding,
    pub fallback_enabled: bool,
    pub fallback_on: FallbackOn,
    pub timeout_seconds: u64,
    /// Opt-in: ler `OPENAI_API_KEY` etc. do ambiente quando não há chave salva.
    pub allow_env_keys: bool,
    pub preferred_profile_id: Option<String>,
    pub custom_instructions: String,
    /// Presets de estilo personalizados nomeados e com cor.
    pub custom_styles: Vec<CustomStyle>,
    /// Arquivo JSON compartilhado para o Sync multi-máquina (`None` = sync desligado).
    pub sync_file_path: Option<String>,
    /// Quais domínios são incluídos no Sync multi-máquina e no Export/Import JSON.
    pub sync_scope: SyncScope,
}

/// Maps an OS locale tag (e.g. `pt-BR`, `pt_PT.UTF-8`, `en-US`) to a PromptLens UI language.
/// Portuguese locales map to `"pt-BR"`; all other or missing locales map to `"en"`.
pub fn ui_language_for_locale(locale: Option<&str>) -> &'static str {
    let Some(raw) = locale else {
        return "en";
    };
    let tag = raw.trim().to_ascii_lowercase();
    if tag == "pt"
        || tag
            .strip_prefix("pt")
            .is_some_and(|rest| rest.starts_with(['-', '_', '.', '@']))
    {
        "pt-BR"
    } else {
        "en"
    }
}

/// Queries the OS user locale (Win32 `GetUserDefaultLocaleName` on Windows; `LC_ALL`/`LANG` elsewhere).
/// Call only on a background thread so UI threads never block.
#[cfg(windows)]
pub fn detect_os_locale() -> Option<String> {
    const LOCALE_NAME_MAX_LENGTH: usize = 85;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }
    let mut buf = [0u16; LOCALE_NAME_MAX_LENGTH];
    // SAFETY: `buf` is a valid writable UTF-16 buffer of length `LOCALE_NAME_MAX_LENGTH`.
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 1 {
        return None;
    }
    let tag = String::from_utf16_lossy(&buf[..(len as usize - 1)])
        .trim()
        .to_string();
    (!tag.is_empty()).then_some(tag)
}

/// Queries the OS user locale on non-Windows platforms via standard POSIX locale variables.
#[cfg(not(windows))]
pub fn detect_os_locale() -> Option<String> {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Default UI language for a fresh installation based on the current OS locale.
pub fn detect_default_ui_language() -> &'static str {
    ui_language_for_locale(detect_os_locale().as_deref())
}

impl Settings {
    /// First-run defaults used when `settings.json` does not exist yet: detects OS locale
    /// (`pt-BR` for Portuguese locales, `en` otherwise) while keeping `allow_env_keys = false`.
    pub fn first_run() -> Self {
        Self {
            ui_language: detect_default_ui_language().into(),
            ..Self::default()
        }
    }

    /// Migra `custom_instructions` legado para um preset inicial em `custom_styles` quando a lista
    /// ainda está vazia. Limpa `custom_instructions` após migrar para que apagar o preset não o
    /// ressuscite na próxima abertura.
    pub fn migrate_legacy_custom_instructions(&mut self) -> bool {
        if !self.custom_styles.is_empty() {
            return false;
        }
        let trimmed = self.custom_instructions.trim();
        if trimmed.is_empty() {
            return false;
        }
        const LEGACY_ID: &str = "legacy-custom";
        let name = if self.ui_language.eq_ignore_ascii_case("pt-BR") {
            "Personalizado"
        } else {
            "Custom"
        };
        self.custom_styles.push(CustomStyle {
            id: LEGACY_ID.to_string(),
            name: name.to_string(),
            instructions: trimmed.to_string(),
            color: CustomStyleColor::Amber,
        });
        self.custom_instructions.clear();
        if self.style == crate::prompts::Style::Custom.as_str() {
            self.style = custom_style_tag(LEGACY_ID);
        }
        true
    }

    /// Procura um preset personalizado pelo `id`.
    pub fn find_custom_style(&self, id: &str) -> Option<&CustomStyle> {
        self.custom_styles.iter().find(|s| s.id == id)
    }

    /// Retorna o preset personalizado ativo quando `self.style` aponta para `"custom:<id>"` válido.
    pub fn active_custom_style(&self) -> Option<&CustomStyle> {
        parse_custom_style_tag(&self.style).and_then(|id| self.find_custom_style(id))
    }

    /// Resolve `style_tag` (`"balanced"`, `"custom:<id>"`, etc.) para `(Style, instructions)`.
    /// IDs ausentes em `"custom:<id>"` caem com segurança em `Style::Balanced`.
    pub fn resolve_style(&self, style_tag: &str) -> (crate::prompts::Style, &str) {
        if let Some(id) = parse_custom_style_tag(style_tag) {
            return match self.find_custom_style(id) {
                Some(preset) => (crate::prompts::Style::Custom, preset.instructions.as_str()),
                None => (crate::prompts::Style::Balanced, ""),
            };
        }
        if style_tag == crate::prompts::Style::Custom.as_str() {
            if let Some(first) = self.custom_styles.first() {
                return (crate::prompts::Style::Custom, first.instructions.as_str());
            }
            if !self.custom_instructions.trim().is_empty() {
                return (
                    crate::prompts::Style::Custom,
                    self.custom_instructions.as_str(),
                );
            }
            return (crate::prompts::Style::Balanced, "");
        }
        let style =
            crate::prompts::Style::parse(style_tag).unwrap_or(crate::prompts::Style::Balanced);
        (style, self.custom_instructions.as_str())
    }

    /// Resolve o estilo atualmente salvo em `self.style`.
    pub fn resolve_active_style(&self) -> (crate::prompts::Style, &str) {
        self.resolve_style(&self.style)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ui_language: "pt-BR".into(),
            output_language: "auto".into(),
            optimization_target: crate::prompts::OptimizationTarget::default(),
            style: "balanced".into(),
            structure_id: None,
            agent: None,
            context_level: "standard".into(),
            token_encoding: TokenEncoding::default(),
            fallback_enabled: true,
            fallback_on: FallbackOn::Transient,
            timeout_seconds: 60,
            allow_env_keys: false,
            preferred_profile_id: None,
            custom_instructions: String::new(),
            custom_styles: Vec::new(),
            sync_file_path: None,
            sync_scope: SyncScope::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct ProfilesFile {
    profiles: Vec<Profile>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct RulesFile {
    rules: Vec<Rule>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct StructuresFile {
    structures: Vec<Structure>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct EvalCasesFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    cases: Vec<EvalCase>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    /// Chave canônica (`canonical_project_key`).
    pub key: String,
    /// Nome para exibir (último componente do caminho).
    pub name: String,
    /// Caminho como o usuário o conhece (canônico, sem `\\?\`).
    pub path: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub last_used_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectsFile {
    projects: Vec<Project>,
}

/// Filtros de contexto por projeto (salvos em `%APPDATA%\PromptLens`, nunca no repositório).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectFilters {
    /// Caminhos relativos ou globs fixados (`always_include`).
    pub always_include: Vec<String>,
    /// Padrões de exclusão adicionais (além de `DEFAULT_EXCLUDES` quando ativo).
    pub exclude_patterns: Vec<String>,
    /// Quando `true` (padrão), inclui `DEFAULT_EXCLUDES`.
    pub use_default_excludes: bool,
}

impl Default for ProjectFilters {
    fn default() -> Self {
        Self {
            always_include: Vec::new(),
            exclude_patterns: Vec::new(),
            use_default_excludes: true,
        }
    }
}

impl ProjectFilters {
    pub fn is_default(&self) -> bool {
        self.always_include.is_empty()
            && self.exclude_patterns.is_empty()
            && self.use_default_excludes
    }
}

fn sanitize_pattern_list(list: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in list {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let s = trimmed.to_string();
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

pub fn sanitize_project_filters(filters: ProjectFilters) -> ProjectFilters {
    ProjectFilters {
        always_include: sanitize_pattern_list(filters.always_include),
        exclude_patterns: sanitize_pattern_list(filters.exclude_patterns),
        use_default_excludes: filters.use_default_excludes,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectFiltersFile {
    filters: BTreeMap<String, ProjectFilters>,
}

/// Rascunho não enviado do composer salvo em `session-draft.json` para sobreviver a reinícios.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionDraft {
    pub composer: String,
    pub project: Option<Project>,
    pub context_level: String,
    pub quick_mode: String,
}

/// Lê o rascunho persistido em `session-draft.json`, se existir.
pub fn load_session_draft(dir: &Path) -> Result<Option<SessionDraft>> {
    read_json_optional(&dir.join(SESSION_DRAFT_FILE))
}

/// Salva o rascunho do composer atomicamente com verificação de segredos (`SecretGuardTarget::SessionDraft`).
/// Quando o composer está vazio, remove eventual arquivo anterior.
pub fn save_session_draft(dir: &Path, draft: &SessionDraft) -> Result<()> {
    if draft.composer.trim().is_empty() {
        return clear_session_draft(dir);
    }
    write_json_atomic(
        &dir.join(SESSION_DRAFT_FILE),
        draft,
        Some(SecretGuardTarget::SessionDraft),
    )
}

/// Remove `session-draft.json` após entrega bem-sucedida ou limpeza explícita.
pub fn clear_session_draft(dir: &Path) -> Result<()> {
    let path = dir.join(SESSION_DRAFT_FILE);
    let path_lock = atomic_write_lock(&path);
    let _path_guard = path_lock.lock().unwrap_or_else(|e| e.into_inner());
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Lê o último rascunho não-privado do Criador de Enxame em `swarm-draft.json`, se existir.
pub fn load_swarm_draft(dir: &Path) -> Result<Option<crate::swarm::SwarmPromptDraft>> {
    read_json_optional(&dir.join(SWARM_DRAFT_FILE))
}

/// Salva o rascunho do Criador de Enxame atomicamente (sem `context_notes` e com guarda de segredos).
/// Quando o rascunho volta ao padrão vazio, remove eventual arquivo anterior.
pub fn save_swarm_draft(dir: &Path, draft: &crate::swarm::SwarmPromptDraft) -> Result<()> {
    let sanitized = draft.without_context_notes();
    if sanitized.is_effectively_empty() {
        return clear_swarm_draft(dir);
    }
    write_json_atomic(
        &dir.join(SWARM_DRAFT_FILE),
        &sanitized,
        Some(SecretGuardTarget::SwarmDraft),
    )
}

/// Remove `swarm-draft.json` do diretório de dados local.
pub fn clear_swarm_draft(dir: &Path) -> Result<()> {
    let path = dir.join(SWARM_DRAFT_FILE);
    let path_lock = atomic_write_lock(&path);
    let _path_guard = path_lock.lock().unwrap_or_else(|e| e.into_inner());
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
// ---------------------------------------------------------------------------
// Storage
// ---------------------------------------------------------------------------

pub struct Storage {
    dir: PathBuf,
    history: Mutex<Option<Arc<history::History>>>,
    json_lock: Mutex<()>,
}

impl Storage {
    /// `%APPDATA%\PromptLens` (ou `~/.config/PromptLens` fora do Windows). Não cria nada.
    pub fn default_dir() -> PathBuf {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(appdata).join("PromptLens");
        }
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join(".config").join("PromptLens")
    }

    /// Abre (e cria) o diretório de dados. Recusa pastas dentro de repositórios Git.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        if inside_git_repo(&dir) {
            return Err(StorageError::InsideRepository(dir));
        }
        std::fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            history: Mutex::new(None),
            json_lock: Mutex::new(()),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn attachments_dir(&self) -> PathBuf {
        self.dir.join("attachments")
    }

    pub fn history_path(&self) -> PathBuf {
        self.dir.join("history.sqlite")
    }

    /// Retorna o histórico já aberto em cache, sem abrir o SQLite na thread chamadora.
    pub fn cached_history(&self) -> Option<Arc<history::History>> {
        let slot = self.history.lock().unwrap_or_else(|e| e.into_inner());
        slot.as_ref().map(Arc::clone)
    }

    /// Abre (ou reutiliza) o histórico em SQLite (cria o esquema na primeira vez).
    pub fn history(&self) -> Result<Arc<history::History>> {
        let mut slot = self.history.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = slot.as_ref() {
            return Ok(Arc::clone(existing));
        }
        let opened = Arc::new(history::History::open(&self.history_path())?);
        *slot = Some(Arc::clone(&opened));
        Ok(opened)
    }

    fn lock_json(&self) -> MutexGuard<'_, ()> {
        self.json_lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn load_json<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T> {
        Ok(read_json_optional(&self.path(name))?.unwrap_or_default())
    }

    /// Grava atomicamente (arquivo temporário único + rename). Com `guard_secrets`, recusa conteúdo com cara de segredo.
    fn save_json<T: Serialize>(
        &self,
        name: &'static str,
        value: &T,
        guard_secrets: Option<SecretGuardTarget>,
    ) -> Result<()> {
        write_json_atomic(&self.path(name), value, guard_secrets)
    }

    // --- configurações ---------------------------------------------------------------------

    pub fn settings(&self) -> Result<Settings> {
        let mut settings: Settings =
            read_json_optional(&self.path("settings.json"))?.unwrap_or_else(Settings::first_run);
        settings.migrate_legacy_custom_instructions();
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let _guard = self.lock_json();
        self.save_json("settings.json", settings, Some(SecretGuardTarget::Settings))
    }

    // --- perfis (sem chaves!) --------------------------------------------------------------

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        Ok(self.load_json::<ProfilesFile>("profiles.json")?.profiles)
    }

    pub fn save_profiles(&self, profiles: Vec<Profile>) -> Result<()> {
        let _guard = self.lock_json();
        let mut seen: Vec<String> = Vec::new();
        let mut clean = Vec::new();
        for p in profiles {
            let id = p.id.clone();
            let p = normalize_profile(p).map_err(|_| StorageError::InvalidProfile(id.clone()))?;
            if !seen.contains(&p.id) {
                seen.push(p.id.clone());
                clean.push(p);
            }
        }
        self.save_json(
            "profiles.json",
            &ProfilesFile { profiles: clean },
            Some(SecretGuardTarget::Profiles),
        )
    }

    // --- regras ----------------------------------------------------------------------------

    fn rules_unlocked(&self) -> Result<Vec<Rule>> {
        Ok(self.load_json::<RulesFile>("rules.json")?.rules)
    }

    fn save_rules_unlocked(&self, rules: Vec<Rule>) -> Result<()> {
        self.save_json(
            "rules.json",
            &RulesFile {
                rules: sanitize_rules(rules),
            },
            None,
        )
    }

    pub fn rules(&self) -> Result<Vec<Rule>> {
        self.rules_unlocked()
    }

    pub fn save_rules(&self, rules: Vec<Rule>) -> Result<()> {
        let _guard = self.lock_json();
        self.save_rules_unlocked(rules)
    }

    // --- estruturas personalizadas ---------------------------------------------------------

    fn structures_unlocked(&self) -> Result<Vec<Structure>> {
        Ok(self
            .load_json::<StructuresFile>("structures.json")?
            .structures)
    }

    fn save_structures_unlocked(&self, list: Vec<Structure>) -> Result<()> {
        self.save_json(
            "structures.json",
            &StructuresFile {
                structures: sanitize_structures(list),
            },
            None,
        )
    }

    pub fn structures(&self) -> Result<Vec<Structure>> {
        self.structures_unlocked()
    }

    pub fn save_structures(&self, list: Vec<Structure>) -> Result<()> {
        let _guard = self.lock_json();
        self.save_structures_unlocked(list)
    }

    // --- casos de avaliação offline --------------------------------------------------------

    fn eval_cases_unlocked(&self) -> Result<Vec<EvalCase>> {
        let path = self.dir.join("eval_cases.json");
        match read_json_optional::<EvalCasesFile>(&path)? {
            Some(file) => Ok(sanitize_eval_cases(file.cases)),
            None => Ok(default_eval_cases()),
        }
    }

    fn save_eval_cases_unlocked(&self, list: Vec<EvalCase>) -> Result<()> {
        self.save_json(
            "eval_cases.json",
            &EvalCasesFile {
                version: 1,
                cases: sanitize_eval_cases(list),
            },
            None,
        )
    }

    pub fn eval_cases(&self) -> Result<Vec<EvalCase>> {
        self.eval_cases_unlocked()
    }

    pub fn save_eval_cases(&self, list: Vec<EvalCase>) -> Result<()> {
        let _guard = self.lock_json();
        self.save_eval_cases_unlocked(list)
    }

    /// Exporta casos de avaliação para JSON ignorando entradas que contenham segredos.
    /// Não grava o arquivo quando não há casos exportáveis.
    pub fn export_eval_cases_json(&self, path: &Path) -> Result<sync::SyncReport> {
        let _guard = self.lock_json();
        let all = self.eval_cases_unlocked()?;
        let mut safe_cases = Vec::with_capacity(all.len());
        let mut skipped_secrets = 0usize;
        for case in all {
            let serialized = serde_json::to_string(&case).unwrap_or_default();
            if contains_secret(&serialized) {
                skipped_secrets += 1;
                continue;
            }
            safe_cases.push(case);
        }
        let exported = safe_cases.len();
        if exported > 0 {
            let payload = EvalCasesFile {
                version: 1,
                cases: safe_cases,
            };
            write_json_atomic(path, &payload, Some(SecretGuardTarget::SyncFile))?;
        }
        Ok(sync::SyncReport {
            pulled: 0,
            pushed: exported,
            skipped_secrets,
            ..sync::SyncReport::default()
        })
    }

    /// Importa casos de avaliação de um arquivo JSON, ignorando entradas com segredos e
    /// mesclando por ID com a suíte local existente.
    pub fn import_eval_cases_json(&self, path: &Path) -> Result<sync::SyncReport> {
        let _guard = self.lock_json();
        let raw = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(StorageError::NotFound);
            }
            Err(err) => return Err(err.into()),
        };
        let parsed = parse_eval_cases_json(&raw)?;
        let mut safe_incoming = Vec::with_capacity(parsed.len());
        let mut skipped_secrets = 0usize;
        for case in parsed {
            let serialized = serde_json::to_string(&case).unwrap_or_default();
            if contains_secret(&serialized) {
                skipped_secrets += 1;
                continue;
            }
            safe_incoming.push(case);
        }
        let existing = self.eval_cases_unlocked()?;
        let (merged, pulled) = merge_eval_cases(&existing, safe_incoming);
        if pulled > 0 {
            self.save_eval_cases_unlocked(merged)?;
        }
        Ok(sync::SyncReport {
            pulled,
            pushed: 0,
            skipped_secrets,
            ..sync::SyncReport::default()
        })
    }

    // --- Quick Prompts e pastas (P5.1) -----------------------------------------------------

    fn quick_unlocked(&self) -> Result<QuickLibrary> {
        self.load_json("quick.json")
    }

    fn save_quick_unlocked(&self, lib: QuickLibrary) -> Result<()> {
        self.save_json("quick.json", &sanitize_library(lib), None)
    }

    pub fn quick(&self) -> Result<QuickLibrary> {
        self.quick_unlocked()
    }

    /// Grava a biblioteca já sanitizada (limites, slots `1..=8` únicos por escopo). Sem guarda de
    /// segredos aqui (como nas regras): o Sync é quem nunca deixa um segredo sair da máquina.
    pub fn save_quick(&self, lib: QuickLibrary) -> Result<()> {
        let _guard = self.lock_json();
        self.save_quick_unlocked(lib)
    }

    // --- projetos recentes e fixados -------------------------------------------------------

    /// Fixados primeiro, depois do mais recente para o mais antigo.
    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut list = self.load_json::<ProjectsFile>("projects.json")?.projects;
        list.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then(b.last_used_ms.cmp(&a.last_used_ms))
        });
        Ok(list)
    }

    fn save_projects_unlocked(&self, mut list: Vec<Project>) -> Result<()> {
        list.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then(b.last_used_ms.cmp(&a.last_used_ms))
        });
        let mut recents = 0;
        list.retain(|p| {
            if p.pinned {
                return true;
            }
            recents += 1;
            recents <= MAX_RECENT_PROJECTS
        });
        self.save_json("projects.json", &ProjectsFile { projects: list }, None)
    }

    /// Registra o uso de um projeto (cria ou atualiza). Mantém o estado de fixado.
    pub fn touch_project(&self, path: &Path) -> Result<Project> {
        self.touch_project_at(path, now_ms())
    }

    pub fn touch_project_at(&self, path: &Path, at_ms: i64) -> Result<Project> {
        let _guard = self.lock_json();
        let key = canonical_project_key(path);
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let display = real
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string();
        let name = real
            .file_name()
            .map_or_else(|| display.clone(), |n| n.to_string_lossy().into_owned());
        let mut list = self.load_json::<ProjectsFile>("projects.json")?.projects;
        let project = match list.iter_mut().find(|p| p.key == key) {
            Some(existing) => {
                existing.last_used_ms = at_ms;
                existing.clone()
            }
            None => {
                let p = Project {
                    key,
                    name,
                    path: display,
                    pinned: false,
                    last_used_ms: at_ms,
                };
                list.push(p.clone());
                p
            }
        };
        self.save_projects_unlocked(list)?;
        Ok(project)
    }

    pub fn set_project_pinned(&self, path: &Path, pinned: bool) -> Result<()> {
        let _guard = self.lock_json();
        let key = canonical_project_key(path);
        let mut list = self.load_json::<ProjectsFile>("projects.json")?.projects;
        list.iter_mut()
            .find(|p| p.key == key)
            .ok_or(StorageError::NotFound)?
            .pinned = pinned;
        self.save_projects_unlocked(list)
    }

    // --- filtros de contexto por projeto ---------------------------------------------------

    fn project_filters_unlocked(&self) -> Result<BTreeMap<String, ProjectFilters>> {
        Ok(self
            .load_json::<ProjectFiltersFile>("project_filters.json")?
            .filters)
    }

    fn save_project_filters_unlocked(
        &self,
        filters: BTreeMap<String, ProjectFilters>,
    ) -> Result<()> {
        let mut clean_map = BTreeMap::new();
        for (key, value) in filters {
            let trimmed = key.trim();
            if trimmed.is_empty() {
                continue;
            }
            let clean = sanitize_project_filters(value);
            if !clean.is_default() {
                clean_map.insert(trimmed.to_string(), clean);
            }
        }
        self.save_json(
            "project_filters.json",
            &ProjectFiltersFile { filters: clean_map },
            None,
        )
    }

    pub fn all_project_filters(&self) -> Result<BTreeMap<String, ProjectFilters>> {
        self.project_filters_unlocked()
    }

    pub fn project_filters_by_key(&self, key: &str) -> Result<ProjectFilters> {
        Ok(self.all_project_filters()?.remove(key).unwrap_or_default())
    }
    pub fn save_project_filters_by_key(&self, key: &str, filters: ProjectFilters) -> Result<()> {
        let _guard = self.lock_json();
        let clean = sanitize_project_filters(filters);
        let mut file = self.load_json::<ProjectFiltersFile>("project_filters.json")?;
        if clean.is_default() {
            file.filters.remove(key);
        } else {
            file.filters.insert(key.to_string(), clean);
        }
        self.save_json("project_filters.json", &file, None)
    }

    // --- telemetria ------------------------------------------------------------------------

    pub fn telemetry(&self) -> Result<Telemetry> {
        self.load_json("telemetry.json")
    }

    pub fn save_telemetry(&self, t: &Telemetry) -> Result<()> {
        let _guard = self.lock_json();
        self.save_json("telemetry.json", t, None)
    }
    pub fn merge_telemetry(&self, delta: &Telemetry) -> Result<Telemetry> {
        let _guard = self.lock_json();
        let mut current: Telemetry = self.load_json("telemetry.json")?;
        if delta.profiles.values().any(|s| s.runs > 0) {
            current.merge(delta);
            self.save_json("telemetry.json", &current, None)?;
        }
        Ok(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::Profile;
    use crate::rules::{Structure, applicable_rules, project_scope};

    fn store() -> (tempfile::TempDir, Storage) {
        let dir = tempfile::tempdir().unwrap();
        let s = Storage::open(dir.path().join("PromptLens")).unwrap();
        (dir, s)
    }

    fn project(dir: &tempfile::TempDir, name: &str) -> PathBuf {
        let p = dir.path().join(name);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn default_dir_is_under_appdata() {
        let d = Storage::default_dir();
        assert!(d.ends_with("PromptLens"));
        if let Some(appdata) = std::env::var_os("APPDATA") {
            assert_eq!(d, PathBuf::from(appdata).join("PromptLens"));
        }
    }

    #[test]
    fn open_creates_the_directory_but_refuses_git_repositories() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a").join("b");
        let s = Storage::open(&target).unwrap();
        assert!(s.dir().is_dir());

        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        let inside = repo.join("config");
        match Storage::open(&inside) {
            Err(StorageError::InsideRepository(_)) => {}
            Err(other) => panic!("erro inesperado: {other}"),
            Ok(_) => panic!("não deveria abrir dentro de um repositório"),
        }
        assert!(
            !inside.exists(),
            "nada pode ser criado dentro do repositório"
        );
    }

    #[test]
    fn settings_roundtrip_and_defaults() {
        let (_d, s) = store();
        let defaults = s.settings().unwrap();
        assert_eq!(defaults.ui_language, detect_default_ui_language());
        assert!(!defaults.allow_env_keys, "fallback de ambiente é opt-in");
        assert!(defaults.fallback_enabled);
        let changed = Settings {
            ui_language: "en".into(),
            allow_env_keys: true,
            timeout_seconds: 30,
            ..defaults
        };
        s.save_settings(&changed).unwrap();
        assert_eq!(s.settings().unwrap(), changed);
        // arquivo parcial usa os padrões
        std::fs::write(s.dir().join("settings.json"), r#"{"style":"bugfix"}"#).unwrap();
        let partial = s.settings().unwrap();
        assert_eq!(
            (partial.style.as_str(), partial.ui_language.as_str()),
            ("bugfix", "pt-BR")
        );
        assert_eq!(
            partial.sync_scope,
            SyncScope::default(),
            "existing settings.json without syncScope must default all domains to enabled"
        );
    }

    #[test]
    fn settings_sync_scope_roundtrip_and_partial_deserialization() {
        let (_d, s) = store();
        let custom = Settings {
            sync_scope: SyncScope {
                rules: true,
                structures: false,
                quick_prompts: false,
            },
            ..Settings::default()
        };
        s.save_settings(&custom).unwrap();
        let raw = std::fs::read_to_string(s.dir().join("settings.json")).unwrap();
        assert!(
            raw.contains("\"syncScope\""),
            "camelCase field expected: {raw}"
        );
        assert!(
            raw.contains("\"quickPrompts\": false"),
            "camelCase nested field expected: {raw}"
        );
        assert_eq!(s.settings().unwrap().sync_scope, custom.sync_scope);

        // Partial syncScope object preserves defaults (true) for omitted keys.
        std::fs::write(
            s.dir().join("settings.json"),
            r#"{"syncScope":{"quickPrompts":false}}"#,
        )
        .unwrap();
        assert_eq!(
            s.settings().unwrap().sync_scope,
            SyncScope {
                rules: true,
                structures: true,
                quick_prompts: false,
            }
        );
    }

    #[test]
    fn ui_language_for_locale_maps_portuguese_to_pt_br_and_others_to_en() {
        for pt in [
            "pt",
            "pt-BR",
            "pt-PT",
            "PT_br.UTF-8",
            "pt_BR@euro",
            " pt-br ",
        ] {
            assert_eq!(ui_language_for_locale(Some(pt)), "pt-BR", "locale={pt}");
        }
        for en in [
            "en",
            "en-US",
            "en_GB.UTF-8",
            "fr-FR",
            "es-ES",
            "C",
            "POSIX",
            "",
        ] {
            assert_eq!(ui_language_for_locale(Some(en)), "en", "locale={en}");
        }
        assert_eq!(ui_language_for_locale(None), "en");
        assert!(!Settings::first_run().allow_env_keys);
    }

    #[test]
    fn profiles_are_normalized_deduplicated_and_never_carry_keys() {
        let (_d, s) = store();
        let mut a = Profile::from_preset("openai-1", "openai");
        a.max_tokens = 5;
        let dup = Profile::from_preset("openai-1", "openai");
        s.save_profiles(vec![a, dup, Profile::from_preset("cc", "claude-code")])
            .unwrap();
        let back = s.profiles().unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].max_tokens, crate::presets::MIN_MAX_TOKENS);
        let raw = std::fs::read_to_string(s.dir().join("profiles.json")).unwrap();
        assert!(!raw.to_lowercase().contains("apikey"));
        let bad = Profile::from_preset("Bad Id!", "openai");
        assert!(matches!(
            s.save_profiles(vec![bad]),
            Err(StorageError::InvalidProfile(_))
        ));
    }

    #[test]
    fn save_json_refuses_anything_that_looks_like_a_secret() {
        let (_d, s) = store();
        let mut p = Profile::from_preset("leak", "custom");
        p.custom_args = "--token sk-abcdefghijklmnopqrstuvwxyz123456".into();
        let before = s.dir().join("profiles.json").exists();
        assert!(matches!(
            s.save_profiles(vec![p]),
            Err(StorageError::SecretDetected(SecretGuardTarget::Profiles))
        ));
        assert_eq!(s.dir().join("profiles.json").exists(), before);
        let settings = Settings {
            custom_instructions: "OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz123456".into(),
            ..Settings::default()
        };
        assert!(matches!(
            s.save_settings(&settings),
            Err(StorageError::SecretDetected(SecretGuardTarget::Settings))
        ));
        let custom_style_leak = Settings {
            custom_styles: vec![CustomStyle {
                id: "s1".into(),
                name: "Leaked".into(),
                instructions: "Use token sk-abcdefghijklmnopqrstuvwxyz123456".into(),
                color: CustomStyleColor::Coral,
            }],
            ..Settings::default()
        };
        assert!(matches!(
            s.save_settings(&custom_style_leak),
            Err(StorageError::SecretDetected(SecretGuardTarget::Settings))
        ));
    }

    #[test]
    fn legacy_custom_instructions_migrates_once_and_preserves_active_selection() {
        let (_d, s) = store();
        let legacy_json = r#"{
            "uiLanguage": "en",
            "style": "custom",
            "customInstructions": "  Always reply in 3 bullets.  "
        }"#;
        std::fs::write(s.dir().join("settings.json"), legacy_json).unwrap();

        let loaded = s.settings().unwrap();
        assert_eq!(loaded.custom_styles.len(), 1);
        assert_eq!(loaded.custom_styles[0].id, "legacy-custom");
        assert_eq!(loaded.custom_styles[0].name, "Custom");
        assert_eq!(
            loaded.custom_styles[0].instructions,
            "Always reply in 3 bullets."
        );
        assert_eq!(loaded.custom_styles[0].color, CustomStyleColor::Amber);
        assert!(loaded.custom_instructions.is_empty());
        assert_eq!(loaded.style, "custom:legacy-custom");
        assert_eq!(
            loaded.resolve_active_style(),
            (crate::prompts::Style::Custom, "Always reply in 3 bullets.")
        );

        // Saving after deleting the migrated preset must not resurrect it on reload.
        let mut after_delete = loaded;
        after_delete.custom_styles.clear();
        after_delete.style = "balanced".into();
        s.save_settings(&after_delete).unwrap();
        let reloaded = s.settings().unwrap();
        assert!(reloaded.custom_styles.is_empty());
        assert!(reloaded.custom_instructions.is_empty());
    }

    #[test]
    fn custom_style_resolution_and_missing_id_fallback() {
        let mut settings = Settings::default();
        settings.custom_styles.push(CustomStyle {
            id: "pr-review".into(),
            name: "PR Review".into(),
            instructions: "List risks by severity with file and line.".into(),
            color: CustomStyleColor::Emerald,
        });
        settings.style = custom_style_tag("pr-review");
        assert_eq!(
            settings.resolve_active_style(),
            (
                crate::prompts::Style::Custom,
                "List risks by severity with file and line."
            )
        );
        assert_eq!(
            settings.active_custom_style().map(|c| c.name.as_str()),
            Some("PR Review")
        );

        // Deleted or unknown custom style ID falls back safely to Balanced.
        settings.style = custom_style_tag("deleted-id");
        assert_eq!(
            settings.resolve_active_style(),
            (crate::prompts::Style::Balanced, "")
        );
        assert!(settings.active_custom_style().is_none());
    }

    #[test]
    fn unknown_custom_style_color_deserializes_to_amber() {
        let raw = r#"{
            "id": "p1",
            "name": "Preset",
            "instructions": "Be direct.",
            "color": "ultraviolet"
        }"#;
        let parsed: CustomStyle = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.color, CustomStyleColor::Amber);
    }

    #[test]
    fn optimization_target_defaults_for_legacy_settings_and_roundtrips() {
        let legacy: Settings = serde_json::from_str(r#"{"style":"concise"}"#).unwrap();
        assert_eq!(
            legacy.optimization_target,
            crate::prompts::OptimizationTarget::UserPrompt
        );

        let (_d, s) = store();
        let saved = Settings {
            optimization_target: crate::prompts::OptimizationTarget::SystemPrompt,
            ..Settings::default()
        };
        s.save_settings(&saved).unwrap();
        let reloaded = s.settings().unwrap();
        assert_eq!(
            reloaded.optimization_target,
            crate::prompts::OptimizationTarget::SystemPrompt
        );
    }

    #[test]
    fn writes_are_atomic_and_leave_no_tmp_files() {
        let (_d, s) = store();
        s.save_settings(&Settings::default()).unwrap();
        s.save_settings(&Settings {
            style: "plan".into(),
            ..Settings::default()
        })
        .unwrap();
        let names: Vec<String> = std::fs::read_dir(s.dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
    }

    #[test]
    fn rules_are_global_or_scoped_to_the_canonical_project_path() {
        let (d, s) = store();
        let app = project(&d, "app");
        let other = project(&d, "other");
        s.save_rules(vec![
            Rule {
                id: new_id(),
                text: "use pnpm".into(),
                scope: String::new(),
                enabled: true,
            },
            Rule {
                id: new_id(),
                text: "only app".into(),
                scope: project_scope(&canonical_project_key(&app)),
                enabled: true,
            },
            Rule {
                id: new_id(),
                text: "only other".into(),
                scope: project_scope(&canonical_project_key(&other)),
                enabled: true,
            },
        ])
        .unwrap();
        let active = |ws: &str, proj: Option<&Path>| {
            let key = proj.map(canonical_project_key);
            applicable_rules(&s.rules().unwrap(), ws, key.as_deref())
        };
        assert_eq!(active("ws", Some(&app)), ["use pnpm", "only app"]);
        assert_eq!(active("ws", Some(&other)), ["use pnpm", "only other"]);
        assert_eq!(active("ws", None), ["use pnpm"]);
        // o mesmo projeto por um caminho equivalente (com `..`) acha as mesmas regras
        let alias = app.join("..").join("app");
        assert_eq!(active("ws", Some(&alias)), ["use pnpm", "only app"]);
        // remover via save_rules (mesmo caminho usado em produção)
        let mut all = s.rules().unwrap();
        let id = all[0].id.clone();
        all.retain(|r| r.id != id);
        s.save_rules(all).unwrap();
        assert_eq!(active("ws", Some(&app)), ["only app"]);
    }

    #[test]
    fn disabled_rules_do_not_apply() {
        let (_d, s) = store();
        let r = Rule {
            id: new_id(),
            text: "off".into(),
            scope: String::new(),
            enabled: false,
        };
        s.save_rules(vec![r]).unwrap();
        assert!(applicable_rules(&s.rules().unwrap(), "ws", None).is_empty());
    }

    #[test]
    fn custom_structures_roundtrip_and_cannot_shadow_built_ins() {
        let (_d, s) = store();
        let mine = Structure {
            id: "mine".into(),
            label: "Mine".into(),
            sections: vec!["A".into(), "B".into()],
        };
        let clash = Structure {
            id: "brief".into(),
            label: "x".into(),
            sections: vec!["A".into()],
        };
        s.save_structures(vec![mine.clone(), clash]).unwrap();
        assert_eq!(s.structures().unwrap(), vec![mine]);
    }

    #[test]
    fn recent_and_pinned_projects() {
        let (d, s) = store();
        let a = project(&d, "alpha");
        let b = project(&d, "beta");
        let c = project(&d, "gamma");
        s.touch_project_at(&a, 100).unwrap();
        s.touch_project_at(&b, 200).unwrap();
        s.touch_project_at(&c, 300).unwrap();
        let names = |s: &Storage| {
            s.projects()
                .unwrap()
                .into_iter()
                .map(|p| p.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&s), ["gamma", "beta", "alpha"]);
        s.set_project_pinned(&a, true).unwrap();
        assert_eq!(names(&s), ["alpha", "gamma", "beta"]);
        s.touch_project_at(&b, 400).unwrap();
        assert_eq!(names(&s), ["alpha", "beta", "gamma"]);
        // tocar de novo não desafixa nem duplica
        s.touch_project_at(&a, 500).unwrap();
        assert_eq!(s.projects().unwrap().len(), 3);
        assert!(s.projects().unwrap()[0].pinned);
        let unknown = project(&d, "delta");
        assert!(matches!(
            s.set_project_pinned(&unknown, true),
            Err(StorageError::NotFound)
        ));
    }

    #[test]
    fn recent_projects_are_capped_but_pinned_are_kept() {
        let (d, s) = store();
        let pinned = project(&d, "pinned");
        s.touch_project_at(&pinned, 1).unwrap();
        s.set_project_pinned(&pinned, true).unwrap();
        for i in 0..(MAX_RECENT_PROJECTS + 5) {
            let p = project(&d, &format!("p{i}"));
            s.touch_project_at(&p, 10 + i as i64).unwrap();
        }
        let list = s.projects().unwrap();
        assert_eq!(list.len(), MAX_RECENT_PROJECTS + 1);
        assert_eq!(list[0].name, "pinned");
        assert!(list.iter().all(|p| p.name != "p0"), "o mais antigo saiu");
    }

    #[test]
    fn canonical_key_is_stable_across_spellings() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("Proj");
        std::fs::create_dir_all(&p).unwrap();
        let k1 = canonical_project_key(&p);
        let k2 = canonical_project_key(&p.join(".").join("..").join("Proj"));
        assert_eq!(k1, k2);
        assert!(!k1.contains('\\') && !k1.starts_with("//?/"));
        // caminho inexistente não quebra
        assert!(!canonical_project_key(Path::new("C:/not/here/")).ends_with('/'));
    }

    #[test]
    fn telemetry_persists() {
        let (_d, s) = store();
        let mut t = Telemetry::default();
        t.record("a", 120, None);
        s.save_telemetry(&t).unwrap();
        assert_eq!(s.telemetry().unwrap(), t);
    }

    #[test]
    fn quick_library_roundtrips_and_keeps_slots_positional() {
        use crate::quick::{
            DeliveryMode, QuickFolder, QuickPrompt, QuickScope, assign_slot, resolve_slots,
        };
        let (_d, s) = store();
        assert!(s.quick().unwrap().prompts.is_empty());
        let mut lib = s.quick().unwrap();
        lib.folders.push(QuickFolder::new("f", "Git", 1));
        for (id, slot) in [("a", 4u8), ("b", 5)] {
            let mut p = QuickPrompt::new(id, id, format!("texto {id}"), 1);
            p.pin_slot = Some(slot);
            p.folder_id = Some("f".into());
            p.scope = QuickScope::project("c:/app");
            p.delivery_mode = DeliveryMode::Send;
            lib.prompts.push(p);
            assign_slot(&mut lib.prompts, id, Some(slot), 1);
        }
        s.save_quick(lib).unwrap();
        // um novo snippet no slot 4 desafixa só o ocupante anterior
        let mut lib = s.quick().unwrap();
        let mut c = QuickPrompt::new("c", "c", "x", 1);
        c.pin_slot = Some(4);
        c.scope = QuickScope::project("c:/app");
        lib.prompts.push(c);
        assign_slot(&mut lib.prompts, "c", Some(4), 2);
        s.save_quick(lib).unwrap();
        let prompts = s.quick().unwrap().prompts;
        let slots = resolve_slots(&prompts, Some("c:/app"));
        assert_eq!(slots[3].unwrap().id, "c");
        assert_eq!(slots[4].unwrap().id, "b");
        assert!(
            prompts
                .iter()
                .find(|p| p.id == "a")
                .unwrap()
                .pin_slot
                .is_none()
        );
    }

    #[test]
    fn ids_are_unique() {
        let ids: std::collections::HashSet<String> = (0..500).map(|_| new_id()).collect();
        assert_eq!(ids.len(), 500);
    }

    #[test]
    fn legacy_settings_with_selector_profile_id_deserializes_cleanly() {
        let raw = r#"{"style":"concise","selectorProfileId":"prof-1","timeoutSeconds":45}"#;
        let parsed: Settings =
            serde_json::from_str(raw).expect("legacy selectorProfileId must be ignored");
        assert_eq!(parsed.style, "concise");
        assert_eq!(parsed.timeout_seconds, 45);
        assert_eq!(parsed.context_level, "standard");
    }

    #[test]
    fn normalize_project_key_matches_canonical_rules_without_io() {
        let expected_drive = if cfg!(windows) { "c:/" } else { "C:/" };
        assert_eq!(
            normalize_project_key(Path::new(r"\\?\C:\Work\App\")),
            if cfg!(windows) {
                "c:/work/app"
            } else {
                "C:/Work/App"
            }
        );
        assert_eq!(normalize_project_key(Path::new(r"C:\")), expected_drive);
        assert_eq!(normalize_project_key(Path::new("/")), "/");
        assert_eq!(
            normalize_project_key(Path::new("/tmp/demo///")),
            "/tmp/demo"
        );
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("Sub");
        std::fs::create_dir_all(&p).unwrap();
        let real = std::fs::canonicalize(&p).unwrap();
        assert_eq!(normalize_project_key(&real), canonical_project_key(&p));
    }

    #[test]
    fn shared_json_helpers_handle_missing_empty_parents_atomic_and_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("nested").join("dir").join("data.json");
        assert_eq!(read_json_optional::<Settings>(&missing).unwrap(), None);

        write_json_atomic(
            &missing,
            &Settings {
                style: "plan".into(),
                ..Settings::default()
            },
            Some(SecretGuardTarget::Settings),
        )
        .unwrap();
        assert_eq!(
            read_json_optional::<Settings>(&missing)
                .unwrap()
                .unwrap()
                .style,
            "plan"
        );
        // No leftover .tmp file
        let tmp_exists = std::fs::read_dir(missing.parent().unwrap())
            .unwrap()
            .any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!tmp_exists);

        // Whitespace-only file returns Ok(None)
        std::fs::write(&missing, "   \n\t ").unwrap();
        assert_eq!(read_json_optional::<Settings>(&missing).unwrap(), None);

        // Secret rejection does not touch disk
        let clean = Settings {
            style: "clean".into(),
            ..Settings::default()
        };
        write_json_atomic(&missing, &clean, Some(SecretGuardTarget::Settings)).unwrap();
        let leaky = Settings {
            custom_instructions: "OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz123456".into(),
            ..Settings::default()
        };
        assert!(matches!(
            write_json_atomic(&missing, &leaky, Some(SecretGuardTarget::Settings)),
            Err(StorageError::SecretDetected(SecretGuardTarget::Settings))
        ));
        assert_eq!(
            read_json_optional::<Settings>(&missing)
                .unwrap()
                .unwrap()
                .style,
            "clean"
        );
    }

    #[test]
    fn backup_corrupt_file_preserves_original_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rules.json");
        std::fs::write(&path, "{broken json").unwrap();
        let bak = backup_corrupt_file(&path).expect("backup created");
        assert!(bak.to_string_lossy().ends_with(".corrupt.bak"));
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), "{broken json");
        assert!(backup_corrupt_file(&dir.path().join("missing.json")).is_none());
    }

    #[test]
    fn storage_history_caches_handle_and_retries_after_error() {
        let (_d, s) = store();
        assert!(s.cached_history().is_none());
        // Blocking history.sqlite with a directory causes open() to fail; cache must remain None
        std::fs::create_dir_all(s.history_path()).unwrap();
        assert!(s.history().is_err());
        assert!(s.cached_history().is_none());
        std::fs::remove_dir(s.history_path()).unwrap();

        let h1 = s.history().unwrap();
        let h2 = s.history().unwrap();
        let cached = s.cached_history().expect("cached history after open");
        assert!(
            Arc::ptr_eq(&h1, &h2),
            "Storage::history deve reutilizar a mesma conexão"
        );
        assert!(Arc::ptr_eq(&h1, &cached));
    }

    #[test]
    fn project_filters_roundtrip_and_canonical_key() {
        let (dir, s) = store();
        let proj = project(&dir, "my-repo");
        let key = canonical_project_key(&proj);
        assert!(s.all_project_filters().unwrap().is_empty());

        let filters = ProjectFilters {
            always_include: vec![
                " src/auth/*.rs ".into(),
                "src/auth/*.rs".into(),
                "  ".into(),
                "Cargo.toml".into(),
            ],
            exclude_patterns: vec![
                "*.generated.ts".into(),
                "# comment".into(),
                "fixtures/".into(),
                "fixtures/".into(),
            ],
            use_default_excludes: false,
        };
        s.save_project_filters_by_key(&key, filters).unwrap();

        let loaded = s
            .all_project_filters()
            .unwrap()
            .remove(&key)
            .expect("filters persisted under canonical project key");
        assert_eq!(
            loaded,
            ProjectFilters {
                always_include: vec!["src/auth/*.rs".into(), "Cargo.toml".into()],
                exclude_patterns: vec!["*.generated.ts".into(), "fixtures/".into()],
                use_default_excludes: false,
            }
        );
        // Persisted under Storage::dir(), never inside the project folder
        assert!(s.dir().join("project_filters.json").is_file());
        assert!(!proj.join("project_filters.json").exists());

        // Resetting to defaults removes the key from project_filters.json
        s.save_project_filters_by_key(&key, ProjectFilters::default())
            .unwrap();
        assert!(s.all_project_filters().unwrap().is_empty());
    }

    #[test]
    fn write_json_atomic_cleans_up_tmp_file_when_rename_fails() {
        let dir = tempfile::tempdir().unwrap();
        // A target path that is an existing directory forces rename() to fail on Unix and Windows.
        let target_dir = dir.path().join("target.json");
        std::fs::create_dir_all(&target_dir).unwrap();

        let err = write_json_atomic(
            &target_dir,
            &Settings::default(),
            Some(SecretGuardTarget::Settings),
        );
        assert!(err.is_err());

        let leftovers: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "leftover tmp files after rename failure: {leftovers:?}"
        );
    }

    #[test]
    fn concurrent_write_json_atomic_succeeds_with_valid_json_and_no_tmp_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let target = Arc::new(dir.path().join("concurrent.json"));
        let barrier = Arc::new(std::sync::Barrier::new(8));

        let handles: Vec<_> = (0..8)
            .map(|t| {
                let target = Arc::clone(&target);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    for i in 0..20 {
                        let settings = Settings {
                            style: format!("thread-{t}-iter-{i}"),
                            timeout_seconds: (t * 100 + i) as u64,
                            ..Settings::default()
                        };
                        write_json_atomic(&target, &settings, Some(SecretGuardTarget::Settings))
                            .unwrap();
                    }
                })
            })
            .collect();

        for h in handles {
            h.join().unwrap();
        }

        let loaded = read_json_optional::<Settings>(&target)
            .unwrap()
            .expect("target file must exist and parse as valid Settings JSON");
        assert!(loaded.style.starts_with("thread-"));

        let leftovers: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
    }

    #[test]
    fn concurrent_storage_read_modify_write_preserves_all_updates() {
        let (dir, storage) = store();
        let storage = Arc::new(storage);
        let threads = 6usize;
        let per_thread = 5usize;
        let barrier = Arc::new(std::sync::Barrier::new(threads));

        // Pre-create project dirs so touch_project_at canonicalizes real paths.
        let project_dirs: Vec<PathBuf> = (0..threads)
            .map(|t| project(&dir, &format!("proj-{t}")))
            .collect();

        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let storage = Arc::clone(&storage);
                let barrier = Arc::clone(&barrier);
                let proj_dir = project_dirs[t].clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    storage
                        .touch_project_at(&proj_dir, 1_000 + t as i64)
                        .unwrap();
                    for i in 0..per_thread {
                        storage
                            .save_project_filters_by_key(
                                &format!("key-{t}-{i}"),
                                ProjectFilters {
                                    always_include: vec![format!("file-{t}-{i}.rs")],
                                    ..ProjectFilters::default()
                                },
                            )
                            .unwrap();
                    }
                    let mut delta = Telemetry::default();
                    delta.record("shared", 10 + t as u64, None);
                    delta.record(
                        &format!("prof-{t}"),
                        25,
                        Some(crate::fallback::ErrorClass::Timeout),
                    );
                    storage.merge_telemetry(&delta).unwrap();
                })
            })
            .collect();

        for h in handles {
            h.join().unwrap();
        }

        assert_eq!(storage.projects().unwrap().len(), threads);
        assert_eq!(
            storage.all_project_filters().unwrap().len(),
            threads * per_thread
        );
        let telemetry = storage.telemetry().unwrap();
        let shared = telemetry.stats("shared").unwrap();
        assert_eq!(shared.runs, threads as u64);
        assert_eq!(shared.failures, 0);
        let expected_shared_ms: u64 = (0..threads).map(|t| 10 + t as u64).sum();
        assert_eq!(shared.total_ms, expected_shared_ms);
        for t in 0..threads {
            let stats = telemetry.stats(&format!("prof-{t}")).unwrap();
            assert_eq!(stats.runs, 1);
            assert_eq!(stats.failures, 1);
            assert_eq!(stats.total_ms, 25);
        }

        let leftovers: Vec<String> = std::fs::read_dir(storage.dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
    }

    #[test]
    fn merge_telemetry_combines_with_disk_and_skips_empty_delta() {
        let (_d, s) = store();
        let empty = s.merge_telemetry(&Telemetry::default()).unwrap();
        assert!(empty.profiles.is_empty());
        assert!(!s.dir().join("telemetry.json").exists());

        let mut d1 = Telemetry::default();
        d1.record("openai", 120, None);
        let merged1 = s.merge_telemetry(&d1).unwrap();
        assert_eq!(merged1.stats("openai").unwrap().runs, 1);
        assert_eq!(merged1.stats("openai").unwrap().total_ms, 120);

        let mut d2 = Telemetry::default();
        d2.record("openai", 80, Some(crate::fallback::ErrorClass::ServerError));
        d2.record("groq", 45, None);
        let merged2 = s.merge_telemetry(&d2).unwrap();
        let openai = merged2.stats("openai").unwrap();
        assert_eq!(openai.runs, 2);
        assert_eq!(openai.failures, 1);
        assert_eq!(openai.total_ms, 200);
        assert_eq!(openai.last_ms, 80);
        assert_eq!(
            openai.last_error,
            Some(crate::fallback::ErrorClass::ServerError)
        );
        assert_eq!(merged2.stats("groq").unwrap().runs, 1);
        assert_eq!(s.telemetry().unwrap(), merged2);
    }

    #[test]
    fn session_draft_round_trips_clears_and_blocks_secrets() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_session_draft(dir.path()).unwrap(), None);

        let draft = SessionDraft {
            composer: "Refatore o parser mantendo compatibilidade.".into(),
            project: Some(Project {
                key: "/tmp/demo".into(),
                name: "demo".into(),
                path: "/tmp/demo".into(),
                pinned: false,
                last_used_ms: 42,
            }),
            context_level: "deep".into(),
            quick_mode: "style:refactor".into(),
        };
        save_session_draft(dir.path(), &draft).unwrap();
        assert_eq!(load_session_draft(dir.path()).unwrap(), Some(draft));

        // Secret text must be refused before touching disk.
        let secret_dir = tempfile::tempdir().unwrap();
        let leaky = SessionDraft {
            composer: "Use token sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789".into(),
            ..SessionDraft::default()
        };
        assert!(matches!(
            save_session_draft(secret_dir.path(), &leaky),
            Err(StorageError::SecretDetected(
                SecretGuardTarget::SessionDraft
            ))
        ));
        assert!(!secret_dir.path().join(SESSION_DRAFT_FILE).exists());

        // Saving an empty composer removes any existing draft file.
        save_session_draft(dir.path(), &SessionDraft::default()).unwrap();
        assert!(!dir.path().join(SESSION_DRAFT_FILE).exists());
        assert_eq!(load_session_draft(dir.path()).unwrap(), None);

        // Explicit clear on missing file is a no-op.
        clear_session_draft(dir.path()).unwrap();
    }

    #[test]
    fn eval_cases_persist_and_transfer_with_secret_scanning() {
        let dir = tempfile::tempdir().unwrap();
        let s = Storage::open(dir.path().to_path_buf()).unwrap();

        // Fresh storage seeds the two default cases.
        let initial = s.eval_cases().unwrap();
        assert_eq!(initial.len(), 2);

        let secret_token = concat!("sk-ant-", "api03-abcdefghijklmnopqrstuvwxyz0123456789");
        let custom = EvalCase {
            id: "custom-auth".into(),
            name: "Auth bug".into(),
            request: "Fix src/auth.rs without breaking API".into(),
            language: "en".into(),
            must_keep: vec!["src/auth.rs".into()],
            forbidden_patterns: vec!["(?i)todo".into()],
            expected_lead_command: None,
            max_chars: Some(12000),
            enabled: true,
            output_assertions: crate::eval_structure::OutputAssertions {
                contains: vec!["src/auth.rs".into()],
                max_chars: Some(4000),
                ..Default::default()
            },
        };
        let leaky = EvalCase {
            id: "leaky".into(),
            name: "Leaky".into(),
            request: format!("Use key {secret_token} to deploy"),
            language: "en".into(),
            must_keep: Vec::new(),
            forbidden_patterns: Vec::new(),
            expected_lead_command: None,
            max_chars: None,
            enabled: true,
            output_assertions: Default::default(),
        };
        s.save_eval_cases(vec![custom.clone(), leaky]).unwrap();
        assert_eq!(s.eval_cases().unwrap().len(), 2);

        // Export skips the secret-bearing case and writes only the clean case.
        let export_path = dir.path().join("exported-eval-cases.json");
        let exp = s.export_eval_cases_json(&export_path).unwrap();
        assert_eq!(exp.pushed, 1);
        assert_eq!(exp.skipped_secrets, 1);
        assert!(export_path.is_file());

        // Import into a second storage brings in the clean case while skipping secrets.
        let dir_b = tempfile::tempdir().unwrap();
        let s_b = Storage::open(dir_b.path().to_path_buf()).unwrap();
        let imp = s_b.import_eval_cases_json(&export_path).unwrap();
        assert_eq!(imp.pulled, 1);
        assert_eq!(imp.skipped_secrets, 0);
        let loaded_b = s_b.eval_cases().unwrap();
        assert!(loaded_b.iter().any(|c| c.id == custom.id));

        // Importing a file with a secret entry skips it.
        let leaky_file = dir_b.path().join("leaky-import.json");
        let leaky_json = format!(
            r#"{{"cases":[{{"id":"bad","request":"token {secret_token}"}},{{"id":"good","request":"Keep src/lib.rs"}}]}}"#
        );
        std::fs::write(&leaky_file, leaky_json).unwrap();
        let imp2 = s_b.import_eval_cases_json(&leaky_file).unwrap();
        assert_eq!(imp2.pulled, 1);
        assert_eq!(imp2.skipped_secrets, 1);
    }

    #[test]
    fn swarm_draft_round_trips_strips_context_notes_clears_and_blocks_secrets() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_swarm_draft(dir.path()).unwrap().is_none());

        let mut draft =
            crate::swarm::SwarmPromptDraft::for_template(crate::swarm::SwarmTemplateId::Teamwork);
        draft.target = crate::swarm::SwarmTarget::CodexSubagents;
        draft.goal = "Refactor auth pipeline".into();
        draft.slices = vec![crate::swarm::WorkerSlice {
            name: "auth".into(),
            owns: "crates/auth".into(),
            avoid: "crates/ui".into(),
            depends_on: "".into(),
            done_when: "tests pass".into(),
            returns: "summary".into(),
        }];
        draft.constraints = vec!["No new deps".into()];
        draft.verification = "cargo test".into();
        draft.teamwork_done = "All green".into();
        draft.context_notes = vec![crate::swarm::SwarmContextNote {
            label: "Sensitive attachment".into(),
            text: "Must never be persisted to disk".into(),
            source: None,
        }];

        save_swarm_draft(dir.path(), &draft).unwrap();
        assert!(dir.path().join(SWARM_DRAFT_FILE).is_file());

        let loaded = load_swarm_draft(dir.path()).unwrap().unwrap();
        assert_eq!(loaded.template, draft.template);
        assert_eq!(loaded.target, draft.target);
        assert_eq!(loaded.goal, draft.goal);
        assert_eq!(loaded.slices, draft.slices);
        assert_eq!(loaded.constraints, draft.constraints);
        assert_eq!(loaded.verification, draft.verification);
        assert_eq!(loaded.teamwork_done, draft.teamwork_done);
        assert!(
            loaded.context_notes.is_empty(),
            "context_notes must never be persisted"
        );

        let raw = std::fs::read_to_string(dir.path().join(SWARM_DRAFT_FILE)).unwrap();
        assert!(!raw.contains("Sensitive attachment"));
        assert!(!raw.contains("Must never be persisted"));

        // Secret guard rejects secret-bearing swarm draft.
        let secret = concat!("sk-ant-", "api03-abcdefghijklmnopqrstuvwxyz0123456789");
        let mut leaky = draft.clone();
        leaky.goal = format!("Use key {secret}");
        let err = save_swarm_draft(dir.path(), &leaky).unwrap_err();
        assert!(matches!(
            err,
            StorageError::SecretDetected(SecretGuardTarget::SwarmDraft)
        ));

        // Saving an empty default draft removes swarm-draft.json.
        save_swarm_draft(dir.path(), &crate::swarm::SwarmPromptDraft::default()).unwrap();
        assert!(!dir.path().join(SWARM_DRAFT_FILE).exists());
        assert!(load_swarm_draft(dir.path()).unwrap().is_none());

        // Clearing a missing file is a no-op.
        clear_swarm_draft(dir.path()).unwrap();
    }
}
