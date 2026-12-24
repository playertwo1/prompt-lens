use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::Url;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{oneshot, watch};
use tokio::time::Instant;

use crate::context::secrets::redact_secrets;
use crate::storage::{
    SecretGuardTarget, StorageError, backup_corrupt_file, read_json_optional, write_json_atomic,
};
use crate::stream::Utf8Decoder;

/// Protocol version advertised during MCP Streamable HTTP `initialize`.
pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// Required `Accept` header for MCP Streamable HTTP JSON-RPC POST requests.
pub const MCP_ACCEPT_HEADER: &str = "application/json, text/event-stream";

/// Header name used to propagate MCP Streamable HTTP sessions.
pub const MCP_SESSION_ID_HEADER: &str = "Mcp-Session-Id";

/// Maximum number of pages fetched during paginated `tools/list` discovery.
pub const MAX_MCP_TOOLS_LIST_PAGES: usize = 20;

/// Maximum buffered byte size for an MCP Streamable HTTP SSE response or event payload.
pub const MAX_MCP_SSE_BUFFER_BYTES: usize = 2 * 1024 * 1024;

/// Maximum allowed byte length for a single SSE line in MCP Streamable HTTP responses.
pub const MAX_MCP_SSE_LINE_BYTES: usize = 512 * 1024;

/// Maximum allowed byte size for an MCP Streamable HTTP JSON response body or SSE event payload.
pub const MAX_MCP_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Maximum allowed byte length for a single newline-delimited JSON-RPC line over stdio.
pub const MAX_MCP_STDIO_LINE_BYTES: usize = MAX_MCP_BODY_BYTES;

/// Maximum retained bytes of child `stderr` diagnostics per stdio MCP session.
pub const MAX_MCP_STDERR_BYTES: usize = 16 * 1024;

const MCP_CLIENT_NAME: &str = "PromptLens";
const MCP_CLIENT_VERSION: &str = "0.3.0";
const MCP_DELETE_TIMEOUT: Duration = Duration::from_secs(5);
const MCP_KILL_GRACE: Duration = Duration::from_millis(200);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Maximum allowed size in bytes for a skill's markdown content.
pub const MAX_SKILL_CONTENT_BYTES: usize = 64 * 1024;

/// Visibility scope for a skill definition.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SkillScope {
    /// Available across all projects.
    Global,
    /// Isolated to a specific project identifier.
    Project(String),
}

/// A slash-command skill stored as inert markdown data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillItem {
    pub id: String,
    pub name: String,
    pub command: String,
    pub scope: SkillScope,
    pub content_md: String,
    pub enabled: bool,
}

/// Errors returned by [`SkillLibrary`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillError {
    EmptyField(&'static str),
    InvalidCommand(String),
    ContentTooLarge { size: usize, max: usize },
    DuplicateId(String),
    NotFound(String),
}

impl fmt::Display for SkillError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyField(field) => write!(f, "skill field `{field}` must not be empty"),
            Self::InvalidCommand(cmd) => {
                write!(
                    f,
                    "skill command `{cmd}` must start with `/` and contain no whitespace"
                )
            }
            Self::ContentTooLarge { size, max } => {
                write!(
                    f,
                    "skill content size {size} bytes exceeds limit of {max} bytes"
                )
            }
            Self::DuplicateId(id) => write!(f, "skill `{id}` already exists"),
            Self::NotFound(id) => write!(f, "skill `{id}` not found"),
        }
    }
}

impl std::error::Error for SkillError {}

/// In-memory library of skills with project isolation and size validation.
///
/// Embedded scripts in `content_md` are never executed; content is treated strictly as data.
#[derive(Debug, Default, Clone)]
pub struct SkillLibrary {
    items: HashMap<String, SkillItem>,
}

impl SkillLibrary {
    /// Creates an empty [`SkillLibrary`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn validate_item(item: &SkillItem) -> Result<(), SkillError> {
        if item.id.trim().is_empty() {
            return Err(SkillError::EmptyField("id"));
        }
        if item.name.trim().is_empty() {
            return Err(SkillError::EmptyField("name"));
        }
        if !item.command.starts_with('/')
            || item.command.len() < 2
            || item.command.chars().any(char::is_whitespace)
        {
            return Err(SkillError::InvalidCommand(item.command.clone()));
        }
        if item.content_md.len() > MAX_SKILL_CONTENT_BYTES {
            return Err(SkillError::ContentTooLarge {
                size: item.content_md.len(),
                max: MAX_SKILL_CONTENT_BYTES,
            });
        }
        Ok(())
    }

    /// Inserts a new skill into the library after validating its fields and size.
    pub fn add(&mut self, item: SkillItem) -> Result<(), SkillError> {
        Self::validate_item(&item)?;
        if self.items.contains_key(&item.id) {
            return Err(SkillError::DuplicateId(item.id));
        }
        self.items.insert(item.id.clone(), item);
        Ok(())
    }

    /// Returns a skill by its unique `id`.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&SkillItem> {
        self.items.get(id)
    }

    /// Updates an existing skill in place after validating its fields and size.
    pub fn update(&mut self, item: SkillItem) -> Result<(), SkillError> {
        Self::validate_item(&item)?;
        if !self.items.contains_key(&item.id) {
            return Err(SkillError::NotFound(item.id));
        }
        self.items.insert(item.id.clone(), item);
        Ok(())
    }

    /// Removes a skill by `id`, returning it if it existed.
    pub fn remove(&mut self, id: &str) -> Result<SkillItem, SkillError> {
        self.items
            .remove(id)
            .ok_or_else(|| SkillError::NotFound(id.to_owned()))
    }

    /// Lists all skills visible to `project_id` (global skills plus that project's skills).
    #[must_use]
    pub fn list_for_project(&self, project_id: Option<&str>) -> Vec<&SkillItem> {
        self.items
            .values()
            .filter(|item| match (&item.scope, project_id) {
                (SkillScope::Global, _) => true,
                (SkillScope::Project(owner), Some(current)) => owner == current,
                (SkillScope::Project(_), None) => false,
            })
            .collect()
    }

    /// Finds enabled skills matching a `/` command prefix within `project_id`'s scope.
    ///
    /// Project-scoped skills are ordered before global skills.
    #[must_use]
    pub fn find_by_command(&self, command: &str, project_id: Option<&str>) -> Vec<&SkillItem> {
        let mut matches: Vec<&SkillItem> = self
            .list_for_project(project_id)
            .into_iter()
            .filter(|item| item.enabled && item.command.starts_with(command))
            .collect();
        matches.sort_by_key(|item| match item.scope {
            SkillScope::Project(_) => 0,
            SkillScope::Global => 1,
        });
        matches
    }
}

/// Transport mechanism for an MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpTransport {
    /// Remote HTTPS endpoint (or loopback HTTP for local testing).
    HttpsRemote,
    /// Restricted local process endpoint (stdio).
    LocalRestricted,
}

/// Visibility scope for a registered MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum McpServerScope {
    /// Available across all projects (e.g. manual JSON import).
    #[default]
    Global,
    /// Isolated to a specific project identifier (e.g. workspace `.mcp.json`).
    Project(String),
}

impl McpServerScope {
    /// Returns `true` when this server belongs to a project workspace.
    #[must_use]
    pub fn is_project(&self) -> bool {
        matches!(self, Self::Project(_))
    }
}

/// Origin metadata describing how an MCP server was registered.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum McpServerOrigin {
    /// Registered programmatically or manually.
    #[default]
    Manual,
    /// Imported from a user-selected JSON file.
    JsonImport(String),
    /// Automatically discovered from a workspace config file (e.g. `.mcp.json`).
    WorkspaceDiscovery(String),
}

impl McpServerOrigin {
    /// Short redacted display label suitable for UI tags and warnings.
    #[must_use]
    pub fn display_label(&self) -> String {
        match self {
            Self::Manual => "manual".to_owned(),
            Self::JsonImport(path) => {
                let name = Path::new(path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(path.as_str());
                redact_secrets(name)
            }
            Self::WorkspaceDiscovery(rel) => redact_secrets(rel),
        }
    }

    /// Raw source path/label (redacted) for warning reporting.
    #[must_use]
    pub fn source_label(&self) -> String {
        match self {
            Self::Manual => "manual".to_owned(),
            Self::JsonImport(path) | Self::WorkspaceDiscovery(path) => redact_secrets(path),
        }
    }
}

/// Configuration for a registered MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub transport: McpTransport,
    pub endpoint: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub env_file: Option<String>,
    #[serde(default)]
    pub origin: McpServerOrigin,
    #[serde(default)]
    pub scope: McpServerScope,
}

/// Persisted MCP server configuration store (`mcp-servers.json`).
///
/// Stores user-imported global MCP servers and per-project opt-out overrides for
/// workspace-discovered MCP servers without modifying repository config files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpConfigStore {
    /// Persisted globally-scoped MCP server configurations.
    #[serde(default)]
    pub global_servers: Vec<McpServerConfig>,
    /// Per-project disabled workspace MCP server IDs (`project_key -> set of server IDs`).
    #[serde(default)]
    pub disabled_workspace_servers: BTreeMap<String, BTreeSet<String>>,
}

impl McpConfigStore {
    /// Filename inside the PromptLens data directory.
    pub const FILE: &'static str = "mcp-servers.json";

    /// Loads `mcp-servers.json` from `dir`, returning an empty store when absent.
    pub fn load(dir: &Path) -> crate::storage::Result<Self> {
        let path = dir.join(Self::FILE);
        Ok(read_json_optional(&path)?.unwrap_or_default())
    }

    /// Loads `mcp-servers.json` from `dir`, backing up corrupt files to `.corrupt.bak`
    /// and returning an empty store alongside the load error for user-visible warnings.
    #[must_use]
    pub fn load_with_backup(dir: &Path) -> (Self, Option<StorageError>) {
        let path = dir.join(Self::FILE);
        match read_json_optional(&path) {
            Ok(Some(store)) => (store, None),
            Ok(None) => (Self::default(), None),
            Err(err) => {
                backup_corrupt_file(&path);
                (Self::default(), Some(err))
            }
        }
    }

    /// Atomically persists `mcp-servers.json` after validating every global server config
    /// and running secret-guard checks before touching disk.
    pub fn save(&self, dir: &Path) -> crate::storage::Result<()> {
        for cfg in &self.global_servers {
            if let Err(err) = McpCatalog::validate_config(cfg) {
                return match err {
                    McpCatalogError::HardcodedSecret(_) => {
                        Err(StorageError::SecretDetected(SecretGuardTarget::McpServers))
                    }
                    other => Err(StorageError::Io(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        other.to_string(),
                    ))),
                };
            }
            let origin_raw = match &cfg.origin {
                McpServerOrigin::Manual => "",
                McpServerOrigin::JsonImport(p) | McpServerOrigin::WorkspaceDiscovery(p) => {
                    p.as_str()
                }
            };
            let scope_raw = match &cfg.scope {
                McpServerScope::Global => "",
                McpServerScope::Project(k) => k.as_str(),
            };
            if crate::context::secrets::contains_secret(&cfg.id)
                || crate::context::secrets::contains_secret(origin_raw)
                || crate::context::secrets::contains_secret(scope_raw)
            {
                return Err(StorageError::SecretDetected(SecretGuardTarget::McpServers));
            }
        }
        for (project_key, server_ids) in &self.disabled_workspace_servers {
            if crate::context::secrets::contains_secret(project_key)
                || server_ids
                    .iter()
                    .any(|id| crate::context::secrets::contains_secret(id))
            {
                return Err(StorageError::SecretDetected(SecretGuardTarget::McpServers));
            }
        }
        write_json_atomic(&dir.join(Self::FILE), self, None)
    }

    /// Returns `true` when `server_id` is disabled for `project_key`.
    #[must_use]
    pub fn is_workspace_server_disabled(&self, project_key: &str, server_id: &str) -> bool {
        self.disabled_workspace_servers
            .get(project_key)
            .is_some_and(|ids| ids.contains(server_id))
    }

    /// Updates the disabled override for `server_id` under `project_key`.
    /// Returns `true` if the override changed.
    pub fn set_workspace_server_disabled(
        &mut self,
        project_key: &str,
        server_id: &str,
        disabled: bool,
    ) -> bool {
        if disabled {
            self.disabled_workspace_servers
                .entry(project_key.to_owned())
                .or_default()
                .insert(server_id.to_owned())
        } else if let Some(ids) = self.disabled_workspace_servers.get_mut(project_key) {
            let removed = ids.remove(server_id);
            if ids.is_empty() {
                self.disabled_workspace_servers.remove(project_key);
            }
            removed
        } else {
            false
        }
    }
}

impl McpServerConfig {
    /// Creates a minimal [`McpServerConfig`] with default empty `args`, `env`, `headers`,
    /// `Manual` origin, and `Global` scope.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        transport: McpTransport,
        endpoint: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            transport,
            endpoint: endpoint.into(),
            args: Vec::new(),
            env: BTreeMap::new(),
            headers: BTreeMap::new(),
            env_file: None,
            origin: McpServerOrigin::Manual,
            scope: McpServerScope::Global,
        }
    }

    /// Returns a safe, secret-redacted single-line summary of the server's transport parameters
    /// suitable for UI inspection.
    #[must_use]
    pub fn redacted_detail_preview(&self) -> String {
        let mut parts = Vec::new();
        let endpoint = redact_secrets(&self.endpoint);
        if self.args.is_empty() {
            parts.push(endpoint);
        } else {
            let safe_args: Vec<String> = self
                .args
                .iter()
                .map(|arg| redact_preview_arg(arg))
                .collect();
            parts.push(format!("{endpoint} {}", safe_args.join(" ")));
        }

        if let Some(env_file) = &self.env_file {
            parts.push(format!("envFile={}", redact_secrets(env_file)));
        }
        if !self.env.is_empty() {
            let env_items: Vec<String> = self
                .env
                .iter()
                .map(|(k, v)| format!("{k}={}", redact_preview_kv(k, v)))
                .collect();
            parts.push(format!("env: {}", env_items.join(", ")));
        }
        if !self.headers.is_empty() {
            let header_items: Vec<String> = self
                .headers
                .iter()
                .map(|(k, v)| format!("{k}: {}", redact_preview_kv(k, v)))
                .collect();
            parts.push(format!("headers: {}", header_items.join(", ")));
        }
        parts.join(" · ")
    }
}

/// Non-fatal warning produced while parsing, discovering, or importing MCP servers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpImportWarning {
    pub source: String,
    pub server_name: Option<String>,
    pub message: String,
    pub scope: McpServerScope,
}

impl McpImportWarning {
    /// Creates a new warning with all text fields sanitized through [`redact_secrets`].
    #[must_use]
    pub fn new(
        source: impl AsRef<str>,
        server_name: Option<&str>,
        message: impl AsRef<str>,
        scope: McpServerScope,
    ) -> Self {
        Self {
            source: redact_secrets(source.as_ref()),
            server_name: server_name.map(redact_secrets),
            message: redact_secrets(message.as_ref()),
            scope,
        }
    }

    /// Formats the warning into a concise, redacted single-line message for UI display.
    #[must_use]
    pub fn display_line(&self) -> String {
        match &self.server_name {
            Some(name) => format!("{} ({name}): {}", self.source, self.message),
            None => format!("{}: {}", self.source, self.message),
        }
    }
}

/// Batch result returned when parsing or importing MCP server configurations.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpImportReport {
    pub imported: Vec<McpServerConfig>,
    pub warnings: Vec<McpImportWarning>,
}

/// Connection lifecycle state for an MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpServerState {
    Disabled,
    Paused,
    Connected,
    Error,
}

/// Descriptor for a tool discovered via MCP `tools/list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpToolDescriptor {
    pub name: String,
    pub description: String,
    pub is_write_operation: bool,
}

/// Errors returned by [`McpCatalog`] validation and registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpCatalogError {
    EmptyField(&'static str),
    InsecureEndpoint(String),
    HardcodedSecret(&'static str),
    DuplicateServer(String),
    NotFound(String),
    InvalidJson(String),
    MissingTransport(String),
}

impl fmt::Display for McpCatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyField(field) => write!(f, "MCP config field `{field}` must not be empty"),
            Self::InsecureEndpoint(ep) => {
                write!(
                    f,
                    "insecure MCP endpoint `{}`: HTTPS is required",
                    redact_secrets(ep)
                )
            }
            Self::HardcodedSecret(field) => {
                write!(f, "hardcoded secret detected in MCP config `{field}`")
            }
            Self::DuplicateServer(id) => write!(f, "MCP server `{id}` is already registered"),
            Self::NotFound(id) => write!(f, "MCP server `{id}` not found"),
            Self::InvalidJson(msg) => write!(f, "invalid MCP JSON: {}", redact_secrets(msg)),
            Self::MissingTransport(name) => {
                write!(
                    f,
                    "MCP server `{name}` must specify either `command` (stdio) or `url` (HTTP/SSE)"
                )
            }
        }
    }
}

impl std::error::Error for McpCatalogError {}

/// Catalog of validated MCP server configurations, states, and discovered tools.
#[derive(Debug, Default, Clone)]
pub struct McpCatalog {
    servers: HashMap<String, McpServerConfig>,
    server_states: HashMap<String, McpServerState>,
    discovered_tools: HashMap<String, Vec<McpToolDescriptor>>,
}

impl McpCatalog {
    /// Creates an empty [`McpCatalog`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates an [`McpServerConfig`] without mutating the catalog.
    pub fn validate_config(config: &McpServerConfig) -> Result<(), McpCatalogError> {
        if config.id.trim().is_empty() {
            return Err(McpCatalogError::EmptyField("id"));
        }
        if config.name.trim().is_empty() {
            return Err(McpCatalogError::EmptyField("name"));
        }
        if config.endpoint.trim().is_empty() {
            return Err(McpCatalogError::EmptyField("endpoint"));
        }

        if contains_hardcoded_secret(&config.endpoint) || value_has_literal_token(&config.endpoint)
        {
            return Err(McpCatalogError::HardcodedSecret("endpoint"));
        }
        if contains_hardcoded_secret(&config.name) {
            return Err(McpCatalogError::HardcodedSecret("name"));
        }

        validate_args_secrets(&config.args)?;
        validate_map_secrets(&config.env, "env")?;
        validate_map_secrets(&config.headers, "headers")?;

        if let Some(env_file) = &config.env_file
            && contains_hardcoded_secret(env_file)
        {
            return Err(McpCatalogError::HardcodedSecret("env_file"));
        }

        if config.transport == McpTransport::HttpsRemote && !is_allowed_remote_url(&config.endpoint)
        {
            return Err(McpCatalogError::InsecureEndpoint(config.endpoint.clone()));
        }

        Ok(())
    }

    /// Registers an MCP server after validating transport security and secret hygiene.
    pub fn register(&mut self, config: McpServerConfig) -> Result<(), McpCatalogError> {
        Self::validate_config(&config)?;

        if self.servers.contains_key(&config.id) {
            return Err(McpCatalogError::DuplicateServer(config.id));
        }

        let id = config.id.clone();
        self.servers.insert(id.clone(), config);
        self.server_states
            .insert(id.clone(), McpServerState::Disabled);
        self.discovered_tools.insert(id, Vec::new());
        Ok(())
    }

    /// Parses and batch-imports servers from a standard `mcpServers` JSON/JSONC document
    /// (Claude Desktop, Claude Code, Continue, or single-server JSON format).
    ///
    /// Invalid or duplicate entries are skipped with per-server redacted warnings so valid
    /// servers in the same file are still registered.
    pub fn import_json(
        &mut self,
        raw: &str,
        scope: McpServerScope,
        origin: McpServerOrigin,
    ) -> McpImportReport {
        let parsed = parse_mcp_servers_json(raw, scope.clone(), origin.clone(), false);
        let source = origin.source_label();
        let mut report = McpImportReport {
            imported: Vec::new(),
            warnings: parsed.warnings,
        };

        for config in parsed.imported {
            let name = config.name.clone();
            match self.register(config.clone()) {
                Ok(()) => report.imported.push(config),
                Err(err) => report.warnings.push(McpImportWarning::new(
                    &source,
                    Some(&name),
                    err.to_string(),
                    scope.clone(),
                )),
            }
        }

        report
    }

    /// Validates a raw JSON/config snippet for hardcoded secrets.
    pub fn validate_raw_config(raw: &str) -> Result<(), McpCatalogError> {
        if contains_hardcoded_secret(raw) {
            return Err(McpCatalogError::HardcodedSecret("raw_config"));
        }
        Ok(())
    }

    /// Returns a registered server by `id`.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&McpServerConfig> {
        self.servers.get(id)
    }

    /// Updates the connection state for a registered server.
    pub fn set_state(&mut self, id: &str, state: McpServerState) -> Result<(), McpCatalogError> {
        if !self.servers.contains_key(id) {
            return Err(McpCatalogError::NotFound(id.to_owned()));
        }
        self.server_states.insert(id.to_owned(), state);
        Ok(())
    }

    /// Stores discovered tools for a registered server and updates its state.
    pub fn update_discovered_tools(
        &mut self,
        id: &str,
        tools: Vec<McpToolDescriptor>,
        state: McpServerState,
    ) -> Result<(), McpCatalogError> {
        if !self.servers.contains_key(id) {
            return Err(McpCatalogError::NotFound(id.to_owned()));
        }
        self.discovered_tools.insert(id.to_owned(), tools);
        self.server_states.insert(id.to_owned(), state);
        Ok(())
    }

    /// Returns the current connection state for `id`.
    #[must_use]
    pub fn state(&self, id: &str) -> Option<McpServerState> {
        self.server_states.get(id).copied()
    }

    /// Returns the discovered tools for `id`.
    #[must_use]
    pub fn discovered_tools(&self, id: &str) -> &[McpToolDescriptor] {
        self.discovered_tools
            .get(id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Returns the total number of registered MCP servers.
    #[must_use]
    pub fn server_count(&self) -> usize {
        self.servers.len()
    }

    /// Returns the number of MCP servers currently in [`McpServerState::Connected`].
    #[must_use]
    pub fn connected_server_count(&self) -> usize {
        self.server_states
            .values()
            .filter(|&&state| state == McpServerState::Connected)
            .count()
    }

    /// Returns the total number of discovered tools across all registered servers.
    #[must_use]
    pub fn total_discovered_tool_count(&self) -> usize {
        self.discovered_tools.values().map(Vec::len).sum()
    }

    /// Removes a server from the catalog.
    pub fn remove(&mut self, id: &str) -> Option<McpServerConfig> {
        self.server_states.remove(id);
        self.discovered_tools.remove(id);
        self.servers.remove(id)
    }

    /// Returns the total number of registered MCP servers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.servers.len()
    }

    /// Returns `true` when no MCP servers are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
    }

    /// Returns an iterator over all registered MCP server configurations without allocating or
    /// sorting.
    pub fn iter(&self) -> impl Iterator<Item = &McpServerConfig> {
        self.servers.values()
    }

    /// Returns all registered servers sorted deterministically (project-scoped first, then global,
    /// then by name and id).
    #[must_use]
    pub fn list(&self) -> Vec<&McpServerConfig> {
        let mut items: Vec<&McpServerConfig> = self.servers.values().collect();
        items.sort_by(|a, b| {
            let scope_rank = |s: &McpServerScope| match s {
                McpServerScope::Project(_) => 0u8,
                McpServerScope::Global => 1u8,
            };
            scope_rank(&a.scope)
                .cmp(&scope_rank(&b.scope))
                .then_with(|| {
                    a.name
                        .to_ascii_lowercase()
                        .cmp(&b.name.to_ascii_lowercase())
                })
                .then_with(|| a.id.cmp(&b.id))
        });
        items
    }

    /// Lists all servers visible to `project_id` (global servers plus that project's servers).
    #[must_use]
    pub fn list_for_project(&self, project_id: Option<&str>) -> Vec<&McpServerConfig> {
        self.list()
            .into_iter()
            .filter(|srv| match (&srv.scope, project_id) {
                (McpServerScope::Global, _) => true,
                (McpServerScope::Project(owner), Some(current)) => owner == current,
                (McpServerScope::Project(_), None) => false,
            })
            .collect()
    }

    /// Removes all project-scoped servers, returning the removed server IDs, while preserving
    /// all globally scoped servers.
    pub fn remove_project_servers(&mut self) -> Vec<String> {
        let removed: Vec<String> = self
            .servers
            .iter()
            .filter(|(_, cfg)| cfg.scope.is_project())
            .map(|(id, _)| id.clone())
            .collect();
        for id in &removed {
            self.servers.remove(id);
            self.server_states.remove(id);
            self.discovered_tools.remove(id);
        }
        removed
    }

    /// Removes all globally scoped servers, returning the removed server IDs, while preserving
    /// all project-scoped servers.
    pub fn remove_global_servers(&mut self) -> Vec<String> {
        let removed: Vec<String> = self
            .servers
            .iter()
            .filter(|(_, cfg)| !cfg.scope.is_project())
            .map(|(id, _)| id.clone())
            .collect();
        for id in &removed {
            self.remove(id);
        }
        removed
    }

    /// Replaces all project-scoped servers with `servers` while preserving globally scoped
    /// servers. Returns `(removed_ids, warnings)` for any invalid or duplicate incoming entries.
    pub fn replace_project_servers(
        &mut self,
        servers: Vec<McpServerConfig>,
    ) -> (Vec<String>, Vec<McpImportWarning>) {
        let removed = self.remove_project_servers();
        let mut warnings = Vec::new();
        for cfg in servers {
            let source = cfg.origin.source_label();
            let name = cfg.name.clone();
            let scope = cfg.scope.clone();
            if let Err(err) = self.register(cfg) {
                warnings.push(McpImportWarning::new(
                    source,
                    Some(&name),
                    err.to_string(),
                    scope,
                ));
            }
        }
        (removed, warnings)
    }
}

/// Generates a deterministic scoped server ID from `scope` and `name`.
#[must_use]
pub fn scoped_server_id(scope: &McpServerScope, name: &str) -> String {
    let trimmed = name.trim();
    match scope {
        McpServerScope::Global => format!("global:{trimmed}"),
        McpServerScope::Project(project_id) => format!("project:{project_id}:{trimmed}"),
    }
}

/// Parses an `mcpServers` JSON/JSONC document into validated [`McpServerConfig`] entries
/// without modifying any [`McpCatalog`].
///
/// Supports:
/// - Claude Desktop / Claude Code / Continue format: `{ "mcpServers": { "<name>": { ... } } }`
/// - Single-server JSON format: `{ "name": "...", "command" | "url": "...", ... }`
///
/// When `allow_missing_mcp_servers` is `true` (e.g. `.claude/settings.json`), a valid JSON
/// object without `mcpServers`, `command`, or `url` is silently ignored with no warning.
#[must_use]
pub fn parse_mcp_servers_json(
    raw: &str,
    scope: McpServerScope,
    origin: McpServerOrigin,
    allow_missing_mcp_servers: bool,
) -> McpImportReport {
    let source = origin.source_label();
    let mut report = McpImportReport::default();

    let cleaned = strip_jsonc(raw);
    let root: serde_json::Value = match serde_json::from_str(&cleaned) {
        Ok(v) => v,
        Err(err) => {
            report.warnings.push(McpImportWarning::new(
                &source,
                None,
                McpCatalogError::InvalidJson(err.to_string()).to_string(),
                scope,
            ));
            return report;
        }
    };

    let Some(root_obj) = root.as_object() else {
        report.warnings.push(McpImportWarning::new(
            &source,
            None,
            "expected a top-level JSON object",
            scope,
        ));
        return report;
    };

    if let Some(mcp_servers_val) = root_obj.get("mcpServers") {
        let Some(servers_obj) = mcp_servers_val.as_object() else {
            report.warnings.push(McpImportWarning::new(
                &source,
                None,
                "`mcpServers` must be a JSON object",
                scope,
            ));
            return report;
        };

        let mut keys: Vec<&String> = servers_obj.keys().collect();
        keys.sort();
        for name in keys {
            let entry_val = &servers_obj[name];
            match parse_single_server_entry(name, entry_val, &scope, &origin) {
                Ok(cfg) => report.imported.push(cfg),
                Err(msg) => report.warnings.push(McpImportWarning::new(
                    &source,
                    Some(name),
                    msg,
                    scope.clone(),
                )),
            }
        }
        return report;
    }

    // Single-server JSON format (e.g. Continue single-server config with `command` or `url`).
    if root_obj.contains_key("command") || root_obj.contains_key("url") {
        let inferred_name = root_obj
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| infer_name_from_origin(&origin));

        match inferred_name {
            Some(name) => match parse_single_server_entry(&name, &root, &scope, &origin) {
                Ok(cfg) => report.imported.push(cfg),
                Err(msg) => {
                    report
                        .warnings
                        .push(McpImportWarning::new(&source, Some(&name), msg, scope))
                }
            },
            None => report.warnings.push(McpImportWarning::new(
                &source,
                None,
                "single-server MCP JSON is missing a `name` field",
                scope,
            )),
        }
        return report;
    }

    if !allow_missing_mcp_servers {
        report.warnings.push(McpImportWarning::new(
            &source,
            None,
            "missing `mcpServers` object (or single-server `command`/`url`)",
            scope,
        ));
    }

    report
}

fn infer_name_from_origin(origin: &McpServerOrigin) -> Option<String> {
    let raw = match origin {
        McpServerOrigin::Manual => return None,
        McpServerOrigin::JsonImport(p) | McpServerOrigin::WorkspaceDiscovery(p) => p.as_str(),
    };
    Path::new(raw)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".mcp")
        .map(str::to_owned)
}

const TOP_LEVEL_SENSITIVE_KEYS: &[&str] = &[
    "token",
    "apikey",
    "api_key",
    "secret",
    "password",
    "authorization",
];

fn parse_single_server_entry(
    name: &str,
    value: &serde_json::Value,
    scope: &McpServerScope,
    origin: &McpServerOrigin,
) -> Result<McpServerConfig, String> {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        return Err(McpCatalogError::EmptyField("name").to_string());
    }
    let Some(obj) = value.as_object() else {
        return Err("server entry must be a JSON object".to_owned());
    };

    // Reject hardcoded top-level sensitive keys (aligned with Android McpCatalogStore.kt).
    for (k, v) in obj {
        let lower = k.to_ascii_lowercase();
        if TOP_LEVEL_SENSITIVE_KEYS.contains(&lower.as_str()) {
            let raw_val = v.as_str().unwrap_or("");
            if !is_placeholder_value(raw_val) {
                return Err(format!("hardcoded secret detected in field `{k}`"));
            }
        }
    }

    let command = obj
        .get("command")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let url = obj
        .get("url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (transport, endpoint) = match (command, url) {
        (Some(cmd), _) => (McpTransport::LocalRestricted, cmd.to_owned()),
        (None, Some(u)) => (McpTransport::HttpsRemote, u.to_owned()),
        (None, None) => {
            return Err(McpCatalogError::MissingTransport(trimmed_name.to_owned()).to_string());
        }
    };

    let args = parse_string_array(obj.get("args"), "args")?;
    let env = parse_string_map(obj.get("env"), "env")?;
    let headers = parse_string_map(obj.get("headers"), "headers")?;
    let env_file = obj
        .get("envFile")
        .or_else(|| obj.get("env_file"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let config = McpServerConfig {
        id: scoped_server_id(scope, trimmed_name),
        name: trimmed_name.to_owned(),
        transport,
        endpoint,
        args,
        env,
        headers,
        env_file,
        origin: origin.clone(),
        scope: scope.clone(),
    };

    McpCatalog::validate_config(&config).map_err(|err| err.to_string())?;
    Ok(config)
}

fn parse_string_array(
    value: Option<&serde_json::Value>,
    field: &'static str,
) -> Result<Vec<String>, String> {
    let Some(val) = value else {
        return Ok(Vec::new());
    };
    let Some(arr) = val.as_array() else {
        return Err(format!("field `{field}` must be an array of strings"));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(s) = item.as_str() else {
            return Err(format!("field `{field}` must contain only strings"));
        };
        out.push(s.to_owned());
    }
    Ok(out)
}

fn parse_string_map(
    value: Option<&serde_json::Value>,
    field: &'static str,
) -> Result<BTreeMap<String, String>, String> {
    let Some(val) = value else {
        return Ok(BTreeMap::new());
    };
    let Some(obj) = val.as_object() else {
        return Err(format!("field `{field}` must be a JSON object"));
    };
    let mut out = BTreeMap::new();
    for (k, v) in obj {
        let s = match v {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => b.to_string(),
            _ => {
                return Err(format!(
                    "field `{field}.{k}` must be a string, number, or boolean"
                ));
            }
        };
        out.insert(k.clone(), s);
    }
    Ok(out)
}

/// Strips `//` line comments, `/* ... */` block comments, and trailing commas outside JSON
/// string literals so JSONC configs (like Continue / VS Code / Claude configs) parse cleanly.
fn strip_jsonc(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut no_comments = String::with_capacity(len);
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;

    while i < len {
        let b = bytes[i];
        if in_string {
            if b < 0x80 {
                no_comments.push(b as char);
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == b'"' {
                    in_string = false;
                }
                i += 1;
            } else {
                let ch = input[i..].chars().next().unwrap_or('\u{FFFD}');
                no_comments.push(ch);
                escaped = false;
                i += ch.len_utf8();
            }
            continue;
        }

        if b == b'"' {
            in_string = true;
            no_comments.push('"');
            i += 1;
            continue;
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    no_comments.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }

        // Preserve UTF-8 characters intact outside ASCII comments.
        if b < 0x80 {
            no_comments.push(b as char);
            i += 1;
        } else {
            let ch = input[i..].chars().next().unwrap_or('\u{FFFD}');
            no_comments.push(ch);
            i += ch.len_utf8();
        }
    }

    // Second pass: remove trailing commas before `}` or `]` outside strings.
    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let mut idx = 0;
    in_string = false;
    escaped = false;
    while idx < chars.len() {
        let ch = chars[idx];
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            idx += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            idx += 1;
            continue;
        }
        if ch == ',' {
            let mut look = idx + 1;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if look < chars.len() && matches!(chars[look], '}' | ']') {
                idx += 1;
                continue;
            }
        }
        out.push(ch);
        idx += 1;
    }

    out
}

fn is_allowed_remote_url(endpoint: &str) -> bool {
    let Ok(url) = Url::parse(endpoint.trim()) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    match url.scheme() {
        "https" => !host.is_empty(),
        "http" => matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]"),
        _ => false,
    }
}

fn contains_hardcoded_secret(input: &str) -> bool {
    redact_secrets(input) != input
}

/// Returns `true` for empty strings or placeholder values like `${ENV_VAR}` or `<placeholder>`.
fn is_placeholder_value(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.starts_with("${") && trimmed.ends_with('}') && trimmed.len() > 3 {
        return true;
    }
    if trimmed.starts_with('<') && trimmed.ends_with('>') && trimmed.len() > 2 {
        return true;
    }
    false
}

/// Checks whether `key` looks like a secret/credential name (matching Android `McpCatalogStore.kt`).
fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.contains("token")
        || lower.contains("secret")
        || lower.contains("key")
        || lower.contains("auth")
        || lower.contains("pass")
        || lower.contains("credential")
}

/// Strips a case-insensitive `"Bearer "` prefix without slicing inside a UTF-8 character,
/// returning the trimmed remainder if the prefix matched.
fn strip_bearer_prefix(value: &str) -> Option<&str> {
    let prefix = value.get(..7)?;
    if prefix.eq_ignore_ascii_case("bearer ") {
        Some(value.get(7..)?.trim())
    } else {
        None
    }
}

/// Checks whether a standalone value contains a literal token prefix (`sk-`, `ghp_`, `Bearer ...`)
/// while allowing placeholders such as `Bearer ${TOKEN}` or `Bearer <token>`.
fn value_has_literal_token(value: &str) -> bool {
    let trimmed = value.trim();
    if is_placeholder_value(trimmed) {
        return false;
    }
    if trimmed.starts_with("sk-") || trimmed.starts_with("ghp_") {
        return true;
    }
    if let Some(rest) = strip_bearer_prefix(trimmed) {
        return !rest.is_empty() && !is_placeholder_value(rest);
    }
    false
}

fn looks_like_hardcoded_secret(key: &str, value: &str) -> bool {
    let trimmed = value.trim();
    if is_placeholder_value(trimmed) {
        return false;
    }
    if let Some(rest) = strip_bearer_prefix(trimmed) {
        return !rest.is_empty() && !is_placeholder_value(rest);
    }
    if value_has_literal_token(trimmed) || contains_hardcoded_secret(trimmed) {
        return true;
    }
    is_sensitive_key(key)
}

fn validate_map_secrets(
    map: &BTreeMap<String, String>,
    field: &'static str,
) -> Result<(), McpCatalogError> {
    for (k, v) in map {
        if looks_like_hardcoded_secret(k, v) {
            return Err(McpCatalogError::HardcodedSecret(field));
        }
    }
    Ok(())
}

fn validate_args_secrets(args: &[String]) -> Result<(), McpCatalogError> {
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].trim();
        if !is_placeholder_value(arg) {
            if let Some((flag, val)) = arg.split_once('=') {
                if looks_like_hardcoded_secret(flag, val) {
                    return Err(McpCatalogError::HardcodedSecret("args"));
                }
            } else {
                if value_has_literal_token(arg) || contains_hardcoded_secret(arg) {
                    return Err(McpCatalogError::HardcodedSecret("args"));
                }
                if arg.starts_with('-')
                    && is_sensitive_key(arg)
                    && let Some(next) = args.get(i + 1)
                    && looks_like_hardcoded_secret(arg, next)
                {
                    return Err(McpCatalogError::HardcodedSecret("args"));
                }
            }
        }
        i += 1;
    }
    Ok(())
}

fn redact_preview_kv(key: &str, value: &str) -> String {
    let trimmed = value.trim();
    if is_placeholder_value(trimmed) {
        return trimmed.to_owned();
    }
    if let Some(rest) = strip_bearer_prefix(trimmed) {
        if is_placeholder_value(rest) {
            return format!("Bearer {rest}");
        }
        return "Bearer [redacted]".to_owned();
    }
    if is_sensitive_key(key) || value_has_literal_token(trimmed) {
        return "[redacted]".to_owned();
    }
    redact_secrets(trimmed)
}

fn redact_preview_arg(arg: &str) -> String {
    let trimmed = arg.trim();
    if is_placeholder_value(trimmed) {
        return trimmed.to_owned();
    }
    if let Some((flag, val)) = trimmed.split_once('=') {
        return format!("{flag}={}", redact_preview_kv(flag, val));
    }
    if value_has_literal_token(trimmed) {
        return "[redacted]".to_owned();
    }
    redact_secrets(trimmed)
}

/// Permission level for an MCP tool invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpPermission {
    /// Allows exactly one execution, then blocks subsequent calls.
    AllowOnce,
    /// Allows executions for the remainder of the session (until revoked).
    AllowSession,
    /// Explicitly denies execution.
    Deny,
}

/// Composite key scoping an MCP permission.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct McpPermissionKey {
    pub server_id: String,
    pub tool_name: String,
    pub project_id: String,
}

impl McpPermissionKey {
    /// Creates a new [`McpPermissionKey`].
    #[must_use]
    pub fn new(
        server_id: impl Into<String>,
        tool_name: impl Into<String>,
        project_id: impl Into<String>,
    ) -> Self {
        Self {
            server_id: server_id.into(),
            tool_name: tool_name.into(),
            project_id: project_id.into(),
        }
    }
}

/// Sanitized audit log entry for an MCP tool authorization check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpAuditRecord {
    pub server_id: String,
    pub tool_name: String,
    pub project_id: String,
    pub allowed: bool,
    pub summary: String,
}

/// Gatekeeper enforcing per-(server, tool, project) MCP permissions and sanitized auditing.
#[derive(Debug, Default, Clone)]
pub struct McpGate {
    permissions: HashMap<McpPermissionKey, McpPermission>,
    audit_log: Vec<McpAuditRecord>,
}

impl McpGate {
    /// Creates a new [`McpGate`] with no granted permissions.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the permission for a `(server_id, tool_name, project_id)` tuple.
    pub fn set_permission(&mut self, key: McpPermissionKey, permission: McpPermission) {
        self.permissions.insert(key, permission);
    }

    /// Checks and consumes permission for an MCP tool call, recording a sanitized audit entry.
    pub fn check_and_record(&mut self, key: &McpPermissionKey, detail: &str) -> bool {
        let allowed = match self.permissions.get(key).copied() {
            Some(McpPermission::AllowOnce) => {
                self.permissions.remove(key);
                true
            }
            Some(McpPermission::AllowSession) => true,
            Some(McpPermission::Deny) | None => false,
        };

        self.audit_log.push(McpAuditRecord {
            server_id: redact_secrets(&key.server_id),
            tool_name: redact_secrets(&key.tool_name),
            project_id: redact_secrets(&key.project_id),
            allowed,
            summary: redact_secrets(detail),
        });

        allowed
    }

    /// Immediately invalidates all permissions associated with `server_id`.
    pub fn revoke_server(&mut self, server_id: &str) {
        self.permissions.retain(|key, _| key.server_id != server_id);
    }

    /// Returns the sanitized audit log records.
    #[must_use]
    pub fn audit_log(&self) -> &[McpAuditRecord] {
        &self.audit_log
    }

    /// Returns the number of denied tool authorization checks recorded in the audit log.
    #[must_use]
    pub fn denied_count(&self) -> usize {
        self.audit_log.iter().filter(|r| !r.allowed).count()
    }
}

/// Errors returned by [`McpHttpClient`] Streamable HTTP operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpClientError {
    EmptyCredential,
    InvalidTransport(String),
    InsecureEndpoint(String),
    PermissionDenied {
        server_id: String,
        tool_name: String,
    },
    HttpStatus {
        status: u16,
        message: String,
    },
    JsonRpc {
        code: Option<i64>,
        message: String,
    },
    Protocol(String),
    PageLimitExceeded {
        max_pages: usize,
    },
    Timeout,
    Cancelled,
    Transport(String),
}

impl fmt::Display for McpClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCredential => write!(f, "MCP credential token must not be empty"),
            Self::InvalidTransport(id) => {
                write!(f, "MCP server `{id}` does not use HTTPS remote transport")
            }
            Self::InsecureEndpoint(ep) => {
                write!(f, "insecure MCP endpoint `{ep}`: HTTPS is required")
            }
            Self::PermissionDenied {
                server_id,
                tool_name,
            } => write!(
                f,
                "permission denied for MCP tool `{tool_name}` on server `{server_id}`"
            ),
            Self::HttpStatus { status, message } => {
                write!(f, "MCP HTTP {status}: {message}")
            }
            Self::JsonRpc { code, message } => match code {
                Some(code) => write!(f, "MCP JSON-RPC error ({code}): {message}"),
                None => write!(f, "MCP JSON-RPC error: {message}"),
            },
            Self::Protocol(msg) => write!(f, "MCP protocol error: {msg}"),
            Self::PageLimitExceeded { max_pages } => {
                write!(
                    f,
                    "MCP tools/list exceeded maximum page limit of {max_pages}"
                )
            }
            Self::Timeout => write!(f, "MCP request timed out"),
            Self::Cancelled => write!(f, "MCP request cancelled"),
            Self::Transport(msg) => write!(f, "MCP transport error: {msg}"),
        }
    }
}

impl std::error::Error for McpClientError {}

#[derive(Debug, Default, Clone)]
struct ServerSession {
    initialized: bool,
    session_id: Option<String>,
    endpoint: String,
    headers: BTreeMap<String, String>,
}

struct CancelGuard<'a> {
    client: &'a McpHttpClient,
    server_id: String,
    tx: watch::Sender<bool>,
}

impl Drop for CancelGuard<'_> {
    fn drop(&mut self) {
        self.client.unregister_cancel(&self.server_id, &self.tx);
    }
}

/// Async MCP Streamable HTTP (2025-03-26) client built on `reqwest` and `tokio`.
///
/// - Sends `Accept: application/json, text/event-stream` and `Content-Type: application/json`.
/// - Runs `initialize` (`protocolVersion: "2025-03-26"`) + `notifications/initialized` before
///   `tools/list` or `tools/call`, capturing and propagating `Mcp-Session-Id`.
/// - Parses both `application/json` and `text/event-stream` (SSE) responses by matching JSON-RPC `id`.
/// - Recovers once from HTTP 404 expired sessions by re-initializing and retrying.
/// - Enforces HTTPS-only endpoints (allowing loopback HTTP for local tests) and mandatory [`McpGate`]
///   permission gating on every `tools/call`.
#[derive(Debug)]
pub struct McpHttpClient {
    client: reqwest::Client,
    request_id: AtomicU64,
    credentials: Mutex<HashMap<String, String>>,
    sessions: Mutex<HashMap<String, ServerSession>>,
    active_cancels: Mutex<HashMap<String, Vec<watch::Sender<bool>>>>,
    init_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    disconnect_gens: Mutex<HashMap<String, u64>>,
    disconnect_all_gen: AtomicU64,
}

impl Default for McpHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl McpHttpClient {
    /// Creates a new [`McpHttpClient`] with a default `reqwest::Client`.
    #[must_use]
    pub fn new() -> Self {
        Self::with_client(reqwest::Client::new())
    }

    /// Creates a new [`McpHttpClient`] using a caller-supplied `reqwest::Client`.
    #[must_use]
    pub fn with_client(client: reqwest::Client) -> Self {
        Self {
            client,
            request_id: AtomicU64::new(1),
            credentials: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
            active_cancels: Mutex::new(HashMap::new()),
            init_locks: Mutex::new(HashMap::new()),
            disconnect_gens: Mutex::new(HashMap::new()),
            disconnect_all_gen: AtomicU64::new(0),
        }
    }

    /// Associates a Bearer token with `server_id` in isolated per-server storage.
    pub fn set_credential(&self, server_id: &str, token: &str) -> Result<(), McpClientError> {
        if token.trim().is_empty() {
            return Err(McpClientError::EmptyCredential);
        }
        let mut creds = self
            .credentials
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        creds.insert(server_id.to_owned(), token.to_owned());
        Ok(())
    }

    /// Removes any stored Bearer token for `server_id`.
    pub fn clear_credential(&self, server_id: &str) {
        let mut creds = self
            .credentials
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        creds.remove(server_id);
    }

    /// Returns the currently tracked `Mcp-Session-Id` for `server_id`, if any.
    #[must_use]
    pub fn session_id(&self, server_id: &str) -> Option<String> {
        let sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sessions.get(server_id).and_then(|s| s.session_id.clone())
    }

    /// Cancels all in-flight HTTP requests associated with `server_id`.
    pub fn cancel_server_calls(&self, server_id: &str) {
        let senders = {
            let mut cancels = self
                .active_cancels
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            cancels.remove(server_id).unwrap_or_default()
        };
        for tx in senders {
            let _ = tx.send(true);
        }
    }

    /// Cancels active requests, clears stored `Mcp-Session-Id`, and sends a best-effort
    /// HTTP `DELETE` when a session ID was active.
    pub async fn disconnect(&self, server_id: &str) {
        self.bump_disconnect_gen(server_id);
        self.cancel_server_calls(server_id);
        let lock = self.init_lock_for(server_id);
        let removed = {
            let _guard = lock.lock().await;
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            sessions.remove(server_id)
        };
        if let Some(session) = removed {
            self.send_delete_session(server_id, session).await;
        }
    }

    async fn send_delete_session(&self, server_id: &str, session: ServerSession) {
        let Some(session_id) = session.session_id.filter(|s| !s.trim().is_empty()) else {
            return;
        };
        if !is_allowed_remote_url(&session.endpoint) {
            return;
        }

        let token = self.credential_for(server_id);
        let mut req = self
            .client
            .delete(&session.endpoint)
            .header(ACCEPT, MCP_ACCEPT_HEADER)
            .header(MCP_SESSION_ID_HEADER, session_id.as_str());
        if let Ok(with_headers) = apply_server_headers(req, &session.headers, token.is_some()) {
            req = with_headers;
        } else {
            req = self
                .client
                .delete(&session.endpoint)
                .header(ACCEPT, MCP_ACCEPT_HEADER)
                .header(MCP_SESSION_ID_HEADER, session_id.as_str());
        }
        if let Some(token) = token {
            req = req.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        let _ = tokio::time::timeout(MCP_DELETE_TIMEOUT, req.send()).await;
    }

    /// Revokes all permissions for `server_id` on `gate` and disconnects the remote session.
    pub async fn revoke_server(&self, server_id: &str, gate: &mut McpGate) {
        gate.revoke_server(server_id);
        self.disconnect(server_id).await;
    }

    /// Cancels all active HTTP requests and disconnects every tracked remote session.
    pub async fn disconnect_all(&self) {
        self.disconnect_all_gen.fetch_add(1, Ordering::AcqRel);
        let mut server_ids = HashSet::new();
        {
            let sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            server_ids.extend(sessions.keys().cloned());
        }
        {
            let cancels = self
                .active_cancels
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            server_ids.extend(cancels.keys().cloned());
        }
        {
            let locks = self
                .init_locks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            server_ids.extend(locks.keys().cloned());
        }
        for server_id in &server_ids {
            self.cancel_server_calls(server_id);
        }
        for server_id in server_ids {
            self.disconnect(&server_id).await;
        }
    }

    /// Establishes an MCP Streamable HTTP session (`initialize` + `notifications/initialized`).
    pub async fn initialize(
        &self,
        server: &McpServerConfig,
        timeout: Duration,
    ) -> Result<(), McpClientError> {
        validate_remote_server(server)?;
        self.initialize_session_inner(server, timeout, true).await
    }

    /// Lists all tools exposed by `server`, following `nextCursor` pagination up to
    /// [`MAX_MCP_TOOLS_LIST_PAGES`].
    pub async fn list_tools(
        &self,
        server: &McpServerConfig,
        timeout: Duration,
    ) -> Result<Vec<McpToolDescriptor>, McpClientError> {
        validate_remote_server(server)?;
        let mut tools = Vec::new();
        let mut seen_cursors = HashSet::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0usize;

        loop {
            if pages >= MAX_MCP_TOOLS_LIST_PAGES {
                return Err(McpClientError::PageLimitExceeded {
                    max_pages: MAX_MCP_TOOLS_LIST_PAGES,
                });
            }
            pages += 1;

            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };

            let response = self
                .execute_rpc_with_recovery(server, "tools/list", params, timeout)
                .await?;

            let result = response
                .get("result")
                .and_then(Value::as_object)
                .ok_or_else(|| {
                    McpClientError::Protocol("tools/list response missing `result` object".into())
                })?;

            if let Some(arr) = result.get("tools").and_then(Value::as_array) {
                for item in arr {
                    if let Some(desc) = parse_tool_descriptor(item) {
                        tools.push(desc);
                    }
                }
            }

            let next_cursor = result
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);

            let Some(next) = next_cursor else {
                break;
            };
            if !seen_cursors.insert(next.clone()) {
                return Err(McpClientError::Protocol(
                    "repeated nextCursor detected in tools/list pagination".into(),
                ));
            }
            cursor = Some(next);
        }

        Ok(tools)
    }

    /// Discovers tools from `server` and updates `catalog` with the discovered tools and
    /// [`McpServerState::Connected`] (or [`McpServerState::Error`] on failure).
    pub async fn discover_tools(
        &self,
        server: &McpServerConfig,
        catalog: &mut McpCatalog,
        timeout: Duration,
    ) -> Result<Vec<McpToolDescriptor>, McpClientError> {
        match self.list_tools(server, timeout).await {
            Ok(tools) => {
                let _ = catalog.update_discovered_tools(
                    &server.id,
                    tools.clone(),
                    McpServerState::Connected,
                );
                Ok(tools)
            }
            Err(err) => {
                let _ = catalog.set_state(&server.id, McpServerState::Error);
                Err(err)
            }
        }
    }

    /// Invokes an MCP tool via `tools/call` after enforcing [`McpGate`] authorization.
    pub async fn call_tool(
        &self,
        server: &McpServerConfig,
        gate: &mut McpGate,
        project_id: &str,
        tool_name: &str,
        arguments: Value,
        timeout: Duration,
    ) -> Result<Value, McpClientError> {
        validate_remote_server(server)?;
        let key = McpPermissionKey::new(&server.id, tool_name, project_id);
        let audit_detail = format!("tools/call {tool_name}");
        if !gate.check_and_record(&key, &audit_detail) {
            return Err(McpClientError::PermissionDenied {
                server_id: server.id.clone(),
                tool_name: tool_name.to_owned(),
            });
        }

        let params = json!({
            "name": tool_name,
            "arguments": arguments,
        });
        let response = self
            .execute_rpc_with_recovery(server, "tools/call", params, timeout)
            .await?;

        Ok(response.get("result").cloned().unwrap_or(response))
    }

    async fn execute_rpc_with_recovery(
        &self,
        server: &McpServerConfig,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, McpClientError> {
        self.initialize_session_inner(server, timeout, false)
            .await?;
        let attempted_session_id = self.session_id(&server.id);

        match self
            .send_json_rpc_request(server, method, params.clone(), timeout, false)
            .await
        {
            Ok(val) => Ok(val),
            Err(McpClientError::HttpStatus { status: 404, .. }) => {
                let init_gens = self.disconnect_generations(&server.id);
                let lock = self.init_lock_for(&server.id);
                let _guard = lock.lock().await;
                if self.has_disconnect_since(&server.id, init_gens) {
                    return Err(McpClientError::Cancelled);
                }
                let current_session_id = self.session_id(&server.id);
                let already_recovered = self.is_initialized(&server.id, &server.endpoint)
                    && current_session_id.is_some()
                    && current_session_id != attempted_session_id;
                if !already_recovered {
                    self.initialize_session_locked(server, timeout, init_gens)
                        .await?;
                }
                drop(_guard);
                self.send_json_rpc_request(server, method, params, timeout, false)
                    .await
            }
            Err(err) => Err(err),
        }
    }

    async fn initialize_session_inner(
        &self,
        server: &McpServerConfig,
        timeout: Duration,
        force_reinit: bool,
    ) -> Result<(), McpClientError> {
        if !force_reinit && self.is_initialized(&server.id, &server.endpoint) {
            return Ok(());
        }
        let init_gens = self.disconnect_generations(&server.id);
        let lock = self.init_lock_for(&server.id);
        let _guard = lock.lock().await;
        if self.has_disconnect_since(&server.id, init_gens) {
            return Err(McpClientError::Cancelled);
        }
        if !force_reinit && self.is_initialized(&server.id, &server.endpoint) {
            return Ok(());
        }
        self.initialize_session_locked(server, timeout, init_gens)
            .await
    }

    async fn initialize_session_locked(
        &self,
        server: &McpServerConfig,
        timeout: Duration,
        init_gens: (u64, u64),
    ) -> Result<(), McpClientError> {
        self.clear_session_state(&server.id);

        let init_params = json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": MCP_CLIENT_NAME,
                "version": MCP_CLIENT_VERSION,
            }
        });

        let init_res = self
            .send_json_rpc_request_inner(
                server,
                "initialize",
                init_params,
                timeout,
                true,
                Some(init_gens),
            )
            .await;
        if let Err(err) = init_res {
            if self.has_disconnect_since(&server.id, init_gens) {
                self.abort_disconnected_session(&server.id).await;
                return Err(McpClientError::Cancelled);
            }
            return Err(err);
        }

        let notif_res = self
            .send_notification(
                server,
                "notifications/initialized",
                timeout,
                Some(init_gens),
            )
            .await;
        if let Err(err) = notif_res {
            if self.has_disconnect_since(&server.id, init_gens) {
                self.abort_disconnected_session(&server.id).await;
                return Err(McpClientError::Cancelled);
            }
            return Err(err);
        }

        if self.has_disconnect_since(&server.id, init_gens) {
            self.abort_disconnected_session(&server.id).await;
            return Err(McpClientError::Cancelled);
        }

        let mut sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = sessions.entry(server.id.clone()).or_default();
        entry.initialized = true;
        entry.endpoint = server.endpoint.clone();
        entry.headers = server.headers.clone();
        Ok(())
    }

    async fn abort_disconnected_session(&self, server_id: &str) {
        let removed = {
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            sessions.remove(server_id)
        };
        if let Some(session) = removed {
            self.send_delete_session(server_id, session).await;
        }
    }

    async fn send_json_rpc_request(
        &self,
        server: &McpServerConfig,
        method: &str,
        params: Value,
        timeout: Duration,
        capture_session_id: bool,
    ) -> Result<Value, McpClientError> {
        self.send_json_rpc_request_inner(server, method, params, timeout, capture_session_id, None)
            .await
    }

    async fn send_json_rpc_request_inner(
        &self,
        server: &McpServerConfig,
        method: &str,
        params: Value,
        timeout: Duration,
        capture_session_id: bool,
        disconnect_gens: Option<(u64, u64)>,
    ) -> Result<Value, McpClientError> {
        let req_id = self.request_id.fetch_add(1, Ordering::Relaxed);
        let payload = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": method,
            "params": params,
        });

        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        self.register_cancel(&server.id, cancel_tx.clone());
        let _cancel_guard = CancelGuard {
            client: self,
            server_id: server.id.clone(),
            tx: cancel_tx,
        };
        if let Some(gens) = disconnect_gens
            && self.has_disconnect_since(&server.id, gens)
        {
            return Err(McpClientError::Cancelled);
        }
        let deadline = Instant::now() + timeout;

        let token = self.credential_for(&server.id);
        let mut req = self
            .client
            .post(&server.endpoint)
            .header(ACCEPT, MCP_ACCEPT_HEADER)
            .header(CONTENT_TYPE, "application/json")
            .json(&payload);
        req = apply_server_headers(req, &server.headers, token.is_some())?;

        if let Some(token) = token {
            req = req.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        if !capture_session_id && let Some(sid) = self.session_id(&server.id) {
            req = req.header(MCP_SESSION_ID_HEADER, sid);
        }

        let mut resp = tokio::select! {
            biased;
            _ = cancel_rx.changed() => return Err(McpClientError::Cancelled),
            () = tokio::time::sleep_until(deadline) => return Err(McpClientError::Timeout),
            res = req.send() => res.map_err(|e| McpClientError::Transport(redact_secrets(&e.to_string())))?,
        };

        if capture_session_id
            && let Some(sid) = resp
                .headers()
                .get(MCP_SESSION_ID_HEADER)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = sessions.entry(server.id.clone()).or_default();
            entry.session_id = Some(sid.to_owned());
            entry.endpoint = server.endpoint.clone();
            entry.headers = server.headers.clone();
        }

        let status = resp.status();
        if !status.is_success() {
            let reason = status.canonical_reason().unwrap_or("HTTP error");
            return Err(McpClientError::HttpStatus {
                status: status.as_u16(),
                message: reason.to_owned(),
            });
        }

        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();

        let rpc_obj = if content_type.contains("text/event-stream") {
            read_sse_json_rpc_response(&mut resp, req_id, &mut cancel_rx, deadline).await?
        } else {
            let body = read_bounded_json_body(&mut resp, &mut cancel_rx, deadline).await?;
            parse_json_rpc_body(&body, req_id)?
        };

        if let Some(err_val) = rpc_obj.get("error").filter(|v| !v.is_null()) {
            let code = err_val.get("code").and_then(Value::as_i64);
            let message = err_val
                .get("message")
                .and_then(Value::as_str)
                .map(redact_secrets)
                .unwrap_or_else(|| redact_secrets(&err_val.to_string()));
            return Err(McpClientError::JsonRpc { code, message });
        }

        Ok(rpc_obj)
    }

    async fn send_notification(
        &self,
        server: &McpServerConfig,
        method: &str,
        timeout: Duration,
        disconnect_gens: Option<(u64, u64)>,
    ) -> Result<(), McpClientError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
        });

        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        self.register_cancel(&server.id, cancel_tx.clone());
        let _cancel_guard = CancelGuard {
            client: self,
            server_id: server.id.clone(),
            tx: cancel_tx,
        };
        if let Some(gens) = disconnect_gens
            && self.has_disconnect_since(&server.id, gens)
        {
            return Err(McpClientError::Cancelled);
        }
        let deadline = Instant::now() + timeout;

        let token = self.credential_for(&server.id);
        let mut req = self
            .client
            .post(&server.endpoint)
            .header(ACCEPT, MCP_ACCEPT_HEADER)
            .header(CONTENT_TYPE, "application/json")
            .json(&payload);
        req = apply_server_headers(req, &server.headers, token.is_some())?;

        if let Some(token) = token {
            req = req.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        if let Some(sid) = self.session_id(&server.id) {
            req = req.header(MCP_SESSION_ID_HEADER, sid);
        }

        let resp = tokio::select! {
            biased;
            _ = cancel_rx.changed() => return Err(McpClientError::Cancelled),
            () = tokio::time::sleep_until(deadline) => return Err(McpClientError::Timeout),
            res = req.send() => res.map_err(|e| McpClientError::Transport(redact_secrets(&e.to_string())))?,
        };

        let status = resp.status();
        if !status.is_success() {
            let reason = status.canonical_reason().unwrap_or("HTTP error");
            return Err(McpClientError::HttpStatus {
                status: status.as_u16(),
                message: reason.to_owned(),
            });
        }
        Ok(())
    }

    fn init_lock_for(&self, server_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self
            .init_locks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        locks
            .entry(server_id.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    fn disconnect_generations(&self, server_id: &str) -> (u64, u64) {
        let all_gen = self.disconnect_all_gen.load(Ordering::Acquire);
        let server_gen = self
            .disconnect_gens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(server_id)
            .copied()
            .unwrap_or(0);
        (server_gen, all_gen)
    }

    fn bump_disconnect_gen(&self, server_id: &str) {
        let mut gens = self
            .disconnect_gens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        gens.entry(server_id.to_owned())
            .and_modify(|g| *g = g.wrapping_add(1))
            .or_insert(1);
    }

    fn has_disconnect_since(&self, server_id: &str, gens: (u64, u64)) -> bool {
        self.disconnect_generations(server_id) != gens
    }

    fn credential_for(&self, server_id: &str) -> Option<String> {
        let creds = self
            .credentials
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        creds.get(server_id).cloned()
    }

    fn is_initialized(&self, server_id: &str, endpoint: &str) -> bool {
        let sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sessions
            .get(server_id)
            .is_some_and(|s| s.initialized && s.endpoint == endpoint)
    }

    fn clear_session_state(&self, server_id: &str) {
        let mut sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(session) = sessions.get_mut(server_id) {
            session.initialized = false;
            session.session_id = None;
        }
    }

    fn register_cancel(&self, server_id: &str, tx: watch::Sender<bool>) {
        let mut cancels = self
            .active_cancels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cancels.entry(server_id.to_owned()).or_default().push(tx);
    }

    fn unregister_cancel(&self, server_id: &str, tx: &watch::Sender<bool>) {
        let mut cancels = self
            .active_cancels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(list) = cancels.get_mut(server_id) {
            list.retain(|entry| !entry.same_channel(tx));
            if list.is_empty() {
                cancels.remove(server_id);
            }
        }
    }
}

fn apply_server_headers(
    mut req: reqwest::RequestBuilder,
    headers: &BTreeMap<String, String>,
    has_credential: bool,
) -> Result<reqwest::RequestBuilder, McpClientError> {
    for (name, value) in headers {
        let header_name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| {
            McpClientError::Protocol(format!(
                "invalid MCP header name `{}`",
                redact_secrets(name)
            ))
        })?;
        if header_name == ACCEPT
            || header_name == CONTENT_TYPE
            || header_name
                .as_str()
                .eq_ignore_ascii_case(MCP_SESSION_ID_HEADER)
        {
            continue;
        }
        if has_credential && header_name == AUTHORIZATION {
            continue;
        }
        let header_value = HeaderValue::from_str(value).map_err(|_| {
            McpClientError::Protocol(format!(
                "invalid MCP header value for `{}`",
                redact_secrets(name)
            ))
        })?;
        req = req.header(header_name, header_value);
    }
    Ok(req)
}

fn validate_remote_server(server: &McpServerConfig) -> Result<(), McpClientError> {
    if server.transport != McpTransport::HttpsRemote {
        return Err(McpClientError::InvalidTransport(server.id.clone()));
    }
    if !is_allowed_remote_url(&server.endpoint) {
        return Err(McpClientError::InsecureEndpoint(server.endpoint.clone()));
    }
    Ok(())
}

fn parse_tool_descriptor(value: &Value) -> Option<McpToolDescriptor> {
    let obj = value.as_object()?;
    let name = obj.get("name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let description = obj
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let is_write_operation = extract_write_hint(obj);
    Some(McpToolDescriptor {
        name: name.to_owned(),
        description,
        is_write_operation,
    })
}

fn extract_write_hint(obj: &serde_json::Map<String, Value>) -> bool {
    if let Some(annotations) = obj.get("annotations").and_then(Value::as_object) {
        if annotations.get("destructiveHint").and_then(Value::as_bool) == Some(true) {
            return true;
        }
        if let Some(read_only) = annotations.get("readOnlyHint").and_then(Value::as_bool) {
            return !read_only;
        }
    }
    obj.get("isWriteOperation")
        .or_else(|| obj.get("is_write_operation"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn matches_request_id(obj: &serde_json::Map<String, Value>, request_id: u64) -> bool {
    match obj.get("id") {
        Some(Value::Number(n)) => n.as_u64() == Some(request_id),
        Some(Value::String(s)) => s == &request_id.to_string(),
        _ => false,
    }
}

fn extract_matching_from_value(value: Value, request_id: u64) -> Option<Value> {
    match value {
        Value::Object(map) => {
            if matches_request_id(&map, request_id) {
                Some(Value::Object(map))
            } else {
                None
            }
        }
        Value::Array(items) => items.into_iter().find(|item| {
            item.as_object()
                .is_some_and(|map| matches_request_id(map, request_id))
        }),
        _ => None,
    }
}

fn parse_json_rpc_body(body: &str, request_id: u64) -> Result<Value, McpClientError> {
    let parsed: Value = serde_json::from_str(body)
        .map_err(|_| McpClientError::Protocol("invalid JSON-RPC response body".into()))?;
    match parsed {
        Value::Object(map) => {
            if matches_request_id(&map, request_id)
                || map.contains_key("result")
                || map.contains_key("error")
            {
                Ok(Value::Object(map))
            } else {
                Err(McpClientError::Protocol(format!(
                    "JSON-RPC response missing matching id={request_id}"
                )))
            }
        }
        Value::Array(items) => extract_matching_from_value(Value::Array(items), request_id)
            .ok_or_else(|| {
                McpClientError::Protocol(format!(
                    "JSON-RPC batch response missing matching id={request_id}"
                ))
            }),
        _ => Err(McpClientError::Protocol(
            "unexpected JSON-RPC response payload".into(),
        )),
    }
}

async fn read_bounded_json_body(
    resp: &mut reqwest::Response,
    cancel_rx: &mut watch::Receiver<bool>,
    deadline: Instant,
) -> Result<String, McpClientError> {
    if let Some(len) = resp.content_length()
        && len > MAX_MCP_BODY_BYTES as u64
    {
        return Err(McpClientError::Protocol(format!(
            "JSON-RPC response exceeded limit of {MAX_MCP_BODY_BYTES} bytes"
        )));
    }

    let mut raw = Vec::new();
    loop {
        let chunk = tokio::select! {
            biased;
            _ = cancel_rx.changed() => return Err(McpClientError::Cancelled),
            () = tokio::time::sleep_until(deadline) => return Err(McpClientError::Timeout),
            res = resp.chunk() => res.map_err(|e| McpClientError::Transport(redact_secrets(&e.to_string())))?,
        };
        let Some(bytes) = chunk else {
            break;
        };
        if raw.len().saturating_add(bytes.len()) > MAX_MCP_BODY_BYTES {
            return Err(McpClientError::Protocol(format!(
                "JSON-RPC response exceeded limit of {MAX_MCP_BODY_BYTES} bytes"
            )));
        }
        raw.extend_from_slice(&bytes);
    }

    Ok(String::from_utf8(raw)
        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned()))
}

async fn read_sse_json_rpc_response(
    resp: &mut reqwest::Response,
    request_id: u64,
    cancel_rx: &mut watch::Receiver<bool>,
    deadline: Instant,
) -> Result<Value, McpClientError> {
    let mut decoder = Utf8Decoder::new();
    let mut line_buf = String::new();
    let mut data_lines: Vec<String> = Vec::new();
    let mut data_bytes: usize = 0;

    loop {
        let chunk = tokio::select! {
            biased;
            _ = cancel_rx.changed() => return Err(McpClientError::Cancelled),
            () = tokio::time::sleep_until(deadline) => return Err(McpClientError::Timeout),
            res = resp.chunk() => res.map_err(|e| McpClientError::Transport(redact_secrets(&e.to_string())))?,
        };

        let Some(bytes) = chunk else {
            break;
        };

        let decoded = decoder.push(&bytes);
        if let Some(found) = process_sse_chunk(
            &decoded,
            &mut line_buf,
            &mut data_lines,
            &mut data_bytes,
            request_id,
        )? {
            return Ok(found);
        }
    }

    let tail = decoder.finish();
    if !tail.is_empty()
        && let Some(found) = process_sse_chunk(
            &tail,
            &mut line_buf,
            &mut data_lines,
            &mut data_bytes,
            request_id,
        )?
    {
        return Ok(found);
    }

    if !line_buf.is_empty() {
        let trimmed = line_buf.strip_suffix('\r').unwrap_or(&line_buf);
        if let Some(found) =
            process_sse_line(trimmed, &mut data_lines, &mut data_bytes, request_id)?
        {
            return Ok(found);
        }
    }
    if let Some(found) = flush_sse_event(&mut data_lines, &mut data_bytes, request_id) {
        return Ok(found);
    }

    Err(McpClientError::Protocol(format!(
        "SSE stream ended without JSON-RPC response for id={request_id}"
    )))
}

fn process_sse_chunk(
    text: &str,
    line_buf: &mut String,
    data_lines: &mut Vec<String>,
    data_bytes: &mut usize,
    request_id: u64,
) -> Result<Option<Value>, McpClientError> {
    for piece in text.split_inclusive('\n') {
        if line_buf.len().saturating_add(piece.len()) > MAX_MCP_SSE_LINE_BYTES {
            return Err(McpClientError::Protocol(format!(
                "SSE buffer exceeded limit of {MAX_MCP_SSE_LINE_BYTES} bytes"
            )));
        }
        line_buf.push_str(piece);
        if line_buf.ends_with('\n') {
            line_buf.pop();
            let line = line_buf.strip_suffix('\r').unwrap_or(line_buf);
            let found = process_sse_line(line, data_lines, data_bytes, request_id)?;
            line_buf.clear();
            if found.is_some() {
                return Ok(found);
            }
        }
    }
    Ok(None)
}

fn process_sse_line(
    line: &str,
    data_lines: &mut Vec<String>,
    data_bytes: &mut usize,
    request_id: u64,
) -> Result<Option<Value>, McpClientError> {
    if line.is_empty() {
        return Ok(flush_sse_event(data_lines, data_bytes, request_id));
    }
    if line.starts_with(':') {
        return Ok(None);
    }
    if let Some(rest) = line.strip_prefix("data:") {
        let payload = rest.strip_prefix(' ').unwrap_or(rest);
        let next_bytes = data_bytes.saturating_add(payload.len());
        if next_bytes > MAX_MCP_BODY_BYTES {
            return Err(McpClientError::Protocol(format!(
                "SSE event payload exceeded limit of {MAX_MCP_BODY_BYTES} bytes"
            )));
        }
        *data_bytes = next_bytes;
        data_lines.push(payload.to_owned());
    }
    Ok(None)
}

fn flush_sse_event(
    data_lines: &mut Vec<String>,
    data_bytes: &mut usize,
    request_id: u64,
) -> Option<Value> {
    *data_bytes = 0;
    if data_lines.is_empty() {
        return None;
    }
    let payload = data_lines.join("\n");
    data_lines.clear();
    let trimmed = payload.trim();
    if trimmed.is_empty() || trimmed == "[DONE]" {
        return None;
    }
    let parsed: Value = serde_json::from_str(trimmed).ok()?;
    extract_matching_from_value(parsed, request_id)
}

// ---------------------------------------------------------------------------
// Persistent stdio MCP transport + unified MCP client facade
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct StdioConfigFingerprint {
    endpoint: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
    env_file: Option<String>,
}

impl StdioConfigFingerprint {
    fn from_config(server: &McpServerConfig) -> Self {
        Self {
            endpoint: server.endpoint.clone(),
            args: server.args.clone(),
            env: server.env.clone(),
            env_file: server.env_file.clone(),
        }
    }
}

#[derive(Debug, Default)]
struct StderrRingBuffer {
    buf: VecDeque<u8>,
    truncated: bool,
}

impl StderrRingBuffer {
    fn push(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.buf.len() >= MAX_MCP_STDERR_BYTES {
                self.buf.pop_front();
                self.truncated = true;
            }
            self.buf.push_back(b);
        }
    }

    fn redacted_summary(&self) -> Option<String> {
        if self.buf.is_empty() {
            return None;
        }
        let raw: Vec<u8> = self.buf.iter().copied().collect();
        let text = String::from_utf8_lossy(&raw);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        let redacted = redact_secrets(trimmed);
        if self.truncated {
            Some(format!("…{redacted}"))
        } else {
            Some(redacted)
        }
    }
}

type PendingRpcMap = HashMap<u64, oneshot::Sender<Result<Value, McpClientError>>>;

struct StdioSession {
    fingerprint: StdioConfigFingerprint,
    pid: Option<u32>,
    stdin: tokio::sync::Mutex<Option<ChildStdin>>,
    child: tokio::sync::Mutex<Child>,
    pending: Arc<Mutex<PendingRpcMap>>,
    stderr_tail: Arc<Mutex<StderrRingBuffer>>,
    dead: Arc<AtomicBool>,
    dead_reason: Arc<Mutex<Option<String>>>,
    initialized: AtomicBool,
    killed: Arc<AtomicBool>,
    reader_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    stderr_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl fmt::Debug for StdioSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StdioSession")
            .field("pid", &self.pid)
            .field("initialized", &self.initialized.load(Ordering::Acquire))
            .field("dead", &self.dead.load(Ordering::Acquire))
            .finish()
    }
}

impl StdioSession {
    fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Acquire)
    }

    fn is_initialized(&self) -> bool {
        self.initialized.load(Ordering::Acquire)
    }

    fn dead_error(&self) -> McpClientError {
        let reason = self
            .dead_reason
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(msg) = reason {
            return McpClientError::Transport(msg);
        }
        let stderr = self
            .stderr_tail
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .redacted_summary();
        let detail = match stderr {
            Some(s) => format!("local MCP stdio process exited unexpectedly: {s}"),
            None => "local MCP stdio process exited unexpectedly".to_owned(),
        };
        McpClientError::Transport(detail)
    }

    fn fail_all_pending(&self, err: McpClientError) {
        let waiters: Vec<oneshot::Sender<Result<Value, McpClientError>>> = {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            pending.drain().map(|(_, tx)| tx).collect()
        };
        for tx in waiters {
            let _ = tx.send(Err(err.clone()));
        }
    }

    fn abort_tasks(&self) {
        if let Some(handle) = self
            .reader_task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            handle.abort();
        }
        if let Some(handle) = self
            .stderr_task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            handle.abort();
        }
    }

    async fn shutdown(&self) {
        self.dead.store(true, Ordering::Release);
        self.fail_all_pending(McpClientError::Cancelled);
        {
            let mut stdin = self.stdin.lock().await;
            let _ = stdin.take();
        }
        if !self.killed.swap(true, Ordering::AcqRel) {
            let mut child = self.child.lock().await;
            kill_stdio_tree(self.pid, &mut child).await;
        }
        self.abort_tasks();
    }
}

impl Drop for StdioSession {
    fn drop(&mut self) {
        self.dead.store(true, Ordering::Release);
        self.fail_all_pending(McpClientError::Cancelled);
        self.abort_tasks();
        if !self.killed.swap(true, Ordering::AcqRel)
            && let Some(pid) = self.pid
        {
            kill_stdio_tree_sync(pid);
        }
    }
}

struct StdioCancelGuard<'a> {
    client: &'a McpStdioClient,
    server_id: String,
    tx: watch::Sender<bool>,
}

impl Drop for StdioCancelGuard<'_> {
    fn drop(&mut self) {
        self.client.unregister_cancel(&self.server_id, &self.tx);
    }
}

/// Async persistent MCP stdio (JSON-RPC 2.0 over newline-delimited stdin/stdout) client.
///
/// - Spawns `McpTransport::LocalRestricted` commands via `tokio::process::Command` with
///   `kill_on_drop(true)`, Windows `CREATE_NO_WINDOW`, and Unix process-group isolation.
/// - Runs `initialize` (`protocolVersion: "2025-03-26"`) + `notifications/initialized` once per
///   process and reuses the live child for subsequent `tools/list` and `tools/call` requests.
/// - Drains `stderr` into a bounded redacted buffer, enforces bounded stdout line lengths,
///   request timeouts, cancellation via [`McpStdioClient::cancel_server_calls`], and mandatory
///   [`McpGate`] authorization on every `tools/call`.
#[derive(Debug)]
pub struct McpStdioClient {
    request_id: AtomicU64,
    sessions: Mutex<HashMap<String, Arc<StdioSession>>>,
    active_cancels: Mutex<HashMap<String, Vec<watch::Sender<bool>>>>,
    init_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    disconnect_gens: Mutex<HashMap<String, u64>>,
    disconnect_all_gen: AtomicU64,
}

impl Default for McpStdioClient {
    fn default() -> Self {
        Self::new()
    }
}

impl McpStdioClient {
    /// Creates a new [`McpStdioClient`] with no active child sessions.
    #[must_use]
    pub fn new() -> Self {
        Self {
            request_id: AtomicU64::new(1),
            sessions: Mutex::new(HashMap::new()),
            active_cancels: Mutex::new(HashMap::new()),
            init_locks: Mutex::new(HashMap::new()),
            disconnect_gens: Mutex::new(HashMap::new()),
            disconnect_all_gen: AtomicU64::new(0),
        }
    }

    /// Returns `true` when `server_id` currently has a live, initialized stdio child session.
    #[must_use]
    pub fn has_active_session(&self, server_id: &str) -> bool {
        let sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sessions
            .get(server_id)
            .is_some_and(|s| s.is_initialized() && !s.is_dead())
    }

    /// Returns the OS process ID of the active stdio session for `server_id`, if any.
    #[must_use]
    pub fn session_pid(&self, server_id: &str) -> Option<u32> {
        let sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sessions
            .get(server_id)
            .filter(|s| !s.is_dead())
            .and_then(|s| s.pid)
    }

    /// Cancels all in-flight stdio requests associated with `server_id`.
    pub fn cancel_server_calls(&self, server_id: &str) {
        let senders = {
            let mut cancels = self
                .active_cancels
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            cancels.remove(server_id).unwrap_or_default()
        };
        for tx in senders {
            let _ = tx.send(true);
        }
    }

    /// Cancels active requests and terminates the child process tree for `server_id`.
    pub async fn disconnect(&self, server_id: &str) {
        self.bump_disconnect_gen(server_id);
        self.cancel_server_calls(server_id);
        let lock = self.init_lock_for(server_id);
        let _guard = lock.lock().await;
        self.cancel_server_calls(server_id);
        let removed = {
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            sessions.remove(server_id)
        };
        if let Some(session) = removed {
            session.shutdown().await;
        }
    }

    /// Cancels active requests and terminates every live stdio child process tree.
    pub async fn disconnect_all(&self) {
        self.disconnect_all_gen.fetch_add(1, Ordering::AcqRel);
        let mut all_ids = HashSet::new();
        {
            let sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            all_ids.extend(sessions.keys().cloned());
        }
        {
            let cancels = self
                .active_cancels
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            all_ids.extend(cancels.keys().cloned());
        }
        {
            let locks = self
                .init_locks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            all_ids.extend(locks.keys().cloned());
        }
        for server_id in &all_ids {
            self.cancel_server_calls(server_id);
        }
        for server_id in all_ids {
            self.disconnect(&server_id).await;
        }
    }

    /// Revokes all permissions for `server_id` on `gate` and terminates the stdio session.
    pub async fn revoke_server(&self, server_id: &str, gate: &mut McpGate) {
        gate.revoke_server(server_id);
        self.disconnect(server_id).await;
    }

    /// Spawns (or respawns) the local stdio process and completes the MCP `initialize` +
    /// `notifications/initialized` handshake.
    pub async fn initialize(
        &self,
        server: &McpServerConfig,
        timeout: Duration,
    ) -> Result<(), McpClientError> {
        validate_stdio_server(server)?;
        let _ = self.ensure_session(server, timeout, true).await?;
        Ok(())
    }

    /// Lists all tools exposed by a local stdio `server`, following `nextCursor` pagination up to
    /// [`MAX_MCP_TOOLS_LIST_PAGES`], reusing an active initialized session when available.
    pub async fn list_tools(
        &self,
        server: &McpServerConfig,
        timeout: Duration,
    ) -> Result<Vec<McpToolDescriptor>, McpClientError> {
        validate_stdio_server(server)?;
        let session = self.ensure_session(server, timeout, false).await?;

        let mut tools = Vec::new();
        let mut seen_cursors = HashSet::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0usize;

        loop {
            if pages >= MAX_MCP_TOOLS_LIST_PAGES {
                return Err(McpClientError::PageLimitExceeded {
                    max_pages: MAX_MCP_TOOLS_LIST_PAGES,
                });
            }
            pages += 1;

            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };

            let response = self
                .send_json_rpc_request(&session, &server.id, "tools/list", params, timeout, None)
                .await?;

            let result = response
                .get("result")
                .and_then(Value::as_object)
                .ok_or_else(|| {
                    McpClientError::Protocol("tools/list response missing `result` object".into())
                })?;

            if let Some(arr) = result.get("tools").and_then(Value::as_array) {
                for item in arr {
                    if let Some(desc) = parse_tool_descriptor(item) {
                        tools.push(desc);
                    }
                }
            }

            let next_cursor = result
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);

            let Some(next) = next_cursor else {
                break;
            };
            if !seen_cursors.insert(next.clone()) {
                return Err(McpClientError::Protocol(
                    "repeated nextCursor detected in tools/list pagination".into(),
                ));
            }
            cursor = Some(next);
        }

        Ok(tools)
    }

    /// Discovers tools from a local stdio `server` and updates `catalog` with the discovered tools
    /// and [`McpServerState::Connected`] (or [`McpServerState::Error`] on failure).
    pub async fn discover_tools(
        &self,
        server: &McpServerConfig,
        catalog: &mut McpCatalog,
        timeout: Duration,
    ) -> Result<Vec<McpToolDescriptor>, McpClientError> {
        match self.list_tools(server, timeout).await {
            Ok(tools) => {
                let _ = catalog.update_discovered_tools(
                    &server.id,
                    tools.clone(),
                    McpServerState::Connected,
                );
                Ok(tools)
            }
            Err(err) => {
                let _ = catalog.set_state(&server.id, McpServerState::Error);
                Err(err)
            }
        }
    }

    /// Invokes a tool on a local stdio `server` via `tools/call` after enforcing [`McpGate`]
    /// authorization, reusing the active persistent session when available.
    pub async fn call_tool(
        &self,
        server: &McpServerConfig,
        gate: &mut McpGate,
        project_id: &str,
        tool_name: &str,
        arguments: Value,
        timeout: Duration,
    ) -> Result<Value, McpClientError> {
        validate_stdio_server(server)?;
        let key = McpPermissionKey::new(&server.id, tool_name, project_id);
        let audit_detail = format!("tools/call {tool_name}");
        if !gate.check_and_record(&key, &audit_detail) {
            return Err(McpClientError::PermissionDenied {
                server_id: server.id.clone(),
                tool_name: tool_name.to_owned(),
            });
        }

        // If an existing session already died mid-session, surface the failure and evict it so
        // the caller transitions to Error and can explicitly reconnect.
        let dead_session = {
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if sessions.get(&server.id).is_some_and(|s| s.is_dead()) {
                sessions.remove(&server.id)
            } else {
                None
            }
        };
        if let Some(dead) = dead_session {
            let err = dead.dead_error();
            dead.shutdown().await;
            return Err(err);
        }

        let session = self.ensure_session(server, timeout, false).await?;
        let params = json!({
            "name": tool_name,
            "arguments": arguments,
        });
        let response = self
            .send_json_rpc_request(&session, &server.id, "tools/call", params, timeout, None)
            .await?;

        Ok(response.get("result").cloned().unwrap_or(response))
    }

    async fn ensure_session(
        &self,
        server: &McpServerConfig,
        timeout: Duration,
        force_reinit: bool,
    ) -> Result<Arc<StdioSession>, McpClientError> {
        let fingerprint = StdioConfigFingerprint::from_config(server);
        if !force_reinit && let Some(existing) = self.live_session(&server.id, &fingerprint) {
            return Ok(existing);
        }

        let init_gens = self.disconnect_generations(&server.id);
        let lock = self.init_lock_for(&server.id);
        let _guard = lock.lock().await;
        if self.has_disconnect_since(&server.id, init_gens) {
            return Err(McpClientError::Cancelled);
        }
        if !force_reinit && let Some(existing) = self.live_session(&server.id, &fingerprint) {
            return Ok(existing);
        }

        // Tear down any stale or dead previous session before spawning a replacement.
        let stale = {
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            sessions.remove(&server.id)
        };
        if let Some(old) = stale {
            old.shutdown().await;
        }
        if self.has_disconnect_since(&server.id, init_gens) {
            return Err(McpClientError::Cancelled);
        }

        let session = spawn_stdio_session(server, fingerprint)?;

        let init_params = json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": MCP_CLIENT_NAME,
                "version": MCP_CLIENT_VERSION,
            }
        });

        let init_res = self
            .send_json_rpc_request(
                &session,
                &server.id,
                "initialize",
                init_params,
                timeout,
                Some(init_gens),
            )
            .await;
        if let Err(err) = init_res {
            session.shutdown().await;
            return Err(err);
        }

        let notif_res = self
            .send_notification(
                &session,
                &server.id,
                "notifications/initialized",
                timeout,
                Some(init_gens),
            )
            .await;
        if let Err(err) = notif_res {
            session.shutdown().await;
            return Err(err);
        }

        if self.has_disconnect_since(&server.id, init_gens) {
            session.shutdown().await;
            return Err(McpClientError::Cancelled);
        }

        session.initialized.store(true, Ordering::Release);
        {
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            sessions.insert(server.id.clone(), Arc::clone(&session));
        }
        Ok(session)
    }

    async fn evict_and_shutdown_session(&self, server_id: &str, session: &Arc<StdioSession>) {
        {
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if sessions
                .get(server_id)
                .is_some_and(|current| Arc::ptr_eq(current, session))
            {
                sessions.remove(server_id);
            }
        }
        session.shutdown().await;
    }

    fn live_session(
        &self,
        server_id: &str,
        fingerprint: &StdioConfigFingerprint,
    ) -> Option<Arc<StdioSession>> {
        let sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sessions
            .get(server_id)
            .filter(|s| s.is_initialized() && !s.is_dead() && s.fingerprint == *fingerprint)
            .cloned()
    }

    async fn send_json_rpc_request(
        &self,
        session: &Arc<StdioSession>,
        server_id: &str,
        method: &str,
        params: Value,
        timeout: Duration,
        disconnect_gens: Option<(u64, u64)>,
    ) -> Result<Value, McpClientError> {
        if session.is_dead() {
            return Err(session.dead_error());
        }

        let req_id = self.request_id.fetch_add(1, Ordering::Relaxed);
        let payload = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&payload)
            .map_err(|e| McpClientError::Protocol(redact_secrets(&e.to_string())))?;
        line.push('\n');

        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        self.register_cancel(server_id, cancel_tx.clone());
        let _cancel_guard = StdioCancelGuard {
            client: self,
            server_id: server_id.to_owned(),
            tx: cancel_tx,
        };
        if let Some(gens) = disconnect_gens
            && self.has_disconnect_since(server_id, gens)
        {
            return Err(McpClientError::Cancelled);
        }
        let deadline = Instant::now() + timeout;

        let (resp_tx, resp_rx) = oneshot::channel();
        {
            let mut pending = session
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if session.is_dead() {
                return Err(session.dead_error());
            }
            pending.insert(req_id, resp_tx);
        }

        let write_result = tokio::select! {
            biased;
            _ = cancel_rx.changed() => Err(McpClientError::Cancelled),
            () = tokio::time::sleep_until(deadline) => Err(McpClientError::Timeout),
            res = write_stdio_line(&session.stdin, line.as_bytes()) => res,
        };

        if let Err(err) = write_result {
            {
                let mut pending = session
                    .pending
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                pending.remove(&req_id);
            }
            let final_err = if session.is_dead()
                && !matches!(err, McpClientError::Cancelled | McpClientError::Timeout)
            {
                session.dead_error()
            } else {
                err
            };
            self.evict_and_shutdown_session(server_id, session).await;
            return Err(final_err);
        }

        let rpc_obj = tokio::select! {
            biased;
            _ = cancel_rx.changed() => {
                let mut pending = session
                    .pending
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                pending.remove(&req_id);
                return Err(McpClientError::Cancelled);
            }
            () = tokio::time::sleep_until(deadline) => {
                let mut pending = session
                    .pending
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                pending.remove(&req_id);
                return Err(McpClientError::Timeout);
            }
            res = resp_rx => match res {
                Ok(inner) => inner?,
                Err(_) => return Err(session.dead_error()),
            },
        };

        if let Some(err_val) = rpc_obj.get("error").filter(|v| !v.is_null()) {
            let code = err_val.get("code").and_then(Value::as_i64);
            let message = err_val
                .get("message")
                .and_then(Value::as_str)
                .map(redact_secrets)
                .unwrap_or_else(|| redact_secrets(&err_val.to_string()));
            return Err(McpClientError::JsonRpc { code, message });
        }

        Ok(rpc_obj)
    }

    async fn send_notification(
        &self,
        session: &Arc<StdioSession>,
        server_id: &str,
        method: &str,
        timeout: Duration,
        disconnect_gens: Option<(u64, u64)>,
    ) -> Result<(), McpClientError> {
        if session.is_dead() {
            return Err(session.dead_error());
        }

        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
        });
        let mut line = serde_json::to_string(&payload)
            .map_err(|e| McpClientError::Protocol(redact_secrets(&e.to_string())))?;
        line.push('\n');

        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        self.register_cancel(server_id, cancel_tx.clone());
        let _cancel_guard = StdioCancelGuard {
            client: self,
            server_id: server_id.to_owned(),
            tx: cancel_tx,
        };
        if let Some(gens) = disconnect_gens
            && self.has_disconnect_since(server_id, gens)
        {
            return Err(McpClientError::Cancelled);
        }
        let deadline = Instant::now() + timeout;

        let write_result = tokio::select! {
            biased;
            _ = cancel_rx.changed() => Err(McpClientError::Cancelled),
            () = tokio::time::sleep_until(deadline) => Err(McpClientError::Timeout),
            res = write_stdio_line(&session.stdin, line.as_bytes()) => res,
        };
        if let Err(err) = write_result {
            let final_err = if session.is_dead()
                && !matches!(err, McpClientError::Cancelled | McpClientError::Timeout)
            {
                session.dead_error()
            } else {
                err
            };
            self.evict_and_shutdown_session(server_id, session).await;
            return Err(final_err);
        }
        Ok(())
    }

    fn init_lock_for(&self, server_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self
            .init_locks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        locks
            .entry(server_id.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    fn disconnect_generations(&self, server_id: &str) -> (u64, u64) {
        let all_gen = self.disconnect_all_gen.load(Ordering::Acquire);
        let server_gen = self
            .disconnect_gens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(server_id)
            .copied()
            .unwrap_or(0);
        (server_gen, all_gen)
    }

    fn bump_disconnect_gen(&self, server_id: &str) {
        let mut gens = self
            .disconnect_gens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        gens.entry(server_id.to_owned())
            .and_modify(|g| *g = g.wrapping_add(1))
            .or_insert(1);
    }

    fn has_disconnect_since(&self, server_id: &str, gens: (u64, u64)) -> bool {
        self.disconnect_generations(server_id) != gens
    }

    fn register_cancel(&self, server_id: &str, tx: watch::Sender<bool>) {
        let mut cancels = self
            .active_cancels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cancels.entry(server_id.to_owned()).or_default().push(tx);
    }

    fn unregister_cancel(&self, server_id: &str, tx: &watch::Sender<bool>) {
        let mut cancels = self
            .active_cancels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(list) = cancels.get_mut(server_id) {
            list.retain(|entry| !entry.same_channel(tx));
            if list.is_empty() {
                cancels.remove(server_id);
            }
        }
    }
}

impl Drop for McpStdioClient {
    fn drop(&mut self) {
        let sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for session in sessions.values() {
            session.dead.store(true, Ordering::Release);
            session.abort_tasks();
            if !session.killed.swap(true, Ordering::AcqRel)
                && let Some(pid) = session.pid
            {
                kill_stdio_tree_sync(pid);
            }
        }
    }
}

/// Unified MCP client facade dispatching both remote Streamable HTTP (`McpTransport::HttpsRemote`)
/// and persistent local stdio (`McpTransport::LocalRestricted`) servers consistently.
#[derive(Debug)]
pub struct McpClient {
    http: McpHttpClient,
    stdio: McpStdioClient,
}

impl Default for McpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl McpClient {
    /// Creates a new unified [`McpClient`] with a default `reqwest::Client`.
    #[must_use]
    pub fn new() -> Self {
        Self::with_http_client(reqwest::Client::new())
    }

    /// Creates a new unified [`McpClient`] reusing a caller-supplied `reqwest::Client`.
    #[must_use]
    pub fn with_http_client(client: reqwest::Client) -> Self {
        Self {
            http: McpHttpClient::with_client(client),
            stdio: McpStdioClient::new(),
        }
    }

    /// Associates a Bearer token with `server_id` for HTTP remote servers.
    pub fn set_credential(&self, server_id: &str, token: &str) -> Result<(), McpClientError> {
        self.http.set_credential(server_id, token)
    }

    /// Removes any stored Bearer token for `server_id`.
    pub fn clear_credential(&self, server_id: &str) {
        self.http.clear_credential(server_id);
    }

    /// Returns the currently tracked `Mcp-Session-Id` for an HTTP remote `server_id`, if any.
    #[must_use]
    pub fn session_id(&self, server_id: &str) -> Option<String> {
        self.http.session_id(server_id)
    }

    /// Returns `true` when `server_id` has a live, initialized local stdio session.
    #[must_use]
    pub fn has_active_stdio_session(&self, server_id: &str) -> bool {
        self.stdio.has_active_session(server_id)
    }

    /// Returns the OS process ID of the active local stdio session for `server_id`, if any.
    #[must_use]
    pub fn stdio_session_pid(&self, server_id: &str) -> Option<u32> {
        self.stdio.session_pid(server_id)
    }

    /// Cancels all in-flight calls (HTTP or stdio) associated with `server_id`.
    pub fn cancel_server_calls(&self, server_id: &str) {
        self.http.cancel_server_calls(server_id);
        self.stdio.cancel_server_calls(server_id);
    }

    /// Cancels active calls and terminates any HTTP or stdio session for `server_id`.
    pub async fn disconnect(&self, server_id: &str) {
        self.http.disconnect(server_id).await;
        self.stdio.disconnect(server_id).await;
    }

    /// Cancels active calls and terminates all active HTTP and stdio sessions.
    pub async fn disconnect_all(&self) {
        self.http.disconnect_all().await;
        self.stdio.disconnect_all().await;
    }

    /// Cancels active calls and terminates all active HTTP and stdio sessions within `timeout`.
    pub async fn disconnect_all_with_timeout(&self, timeout: Duration) {
        let _ = tokio::time::timeout(timeout, self.disconnect_all()).await;
    }

    /// Revokes all permissions for `server_id` on `gate` and disconnects the server session.
    pub async fn revoke_server(&self, server_id: &str, gate: &mut McpGate) {
        gate.revoke_server(server_id);
        self.disconnect(server_id).await;
    }

    /// Establishes an MCP session (`initialize` + `notifications/initialized`) for `server`.
    pub async fn initialize(
        &self,
        server: &McpServerConfig,
        timeout: Duration,
    ) -> Result<(), McpClientError> {
        match server.transport {
            McpTransport::HttpsRemote => self.http.initialize(server, timeout).await,
            McpTransport::LocalRestricted => self.stdio.initialize(server, timeout).await,
        }
    }

    /// Lists all tools exposed by `server`, following `nextCursor` pagination up to
    /// [`MAX_MCP_TOOLS_LIST_PAGES`].
    pub async fn list_tools(
        &self,
        server: &McpServerConfig,
        timeout: Duration,
    ) -> Result<Vec<McpToolDescriptor>, McpClientError> {
        match server.transport {
            McpTransport::HttpsRemote => self.http.list_tools(server, timeout).await,
            McpTransport::LocalRestricted => self.stdio.list_tools(server, timeout).await,
        }
    }

    /// Discovers tools from `server` and updates `catalog` with the discovered tools and
    /// [`McpServerState::Connected`] (or [`McpServerState::Error`] on failure).
    pub async fn discover_tools(
        &self,
        server: &McpServerConfig,
        catalog: &mut McpCatalog,
        timeout: Duration,
    ) -> Result<Vec<McpToolDescriptor>, McpClientError> {
        match self.list_tools(server, timeout).await {
            Ok(tools) => {
                let _ = catalog.update_discovered_tools(
                    &server.id,
                    tools.clone(),
                    McpServerState::Connected,
                );
                Ok(tools)
            }
            Err(err) => {
                let _ = catalog.set_state(&server.id, McpServerState::Error);
                Err(err)
            }
        }
    }

    /// Invokes an MCP tool via `tools/call` after enforcing [`McpGate`] authorization.
    pub async fn call_tool(
        &self,
        server: &McpServerConfig,
        gate: &mut McpGate,
        project_id: &str,
        tool_name: &str,
        arguments: Value,
        timeout: Duration,
    ) -> Result<Value, McpClientError> {
        match server.transport {
            McpTransport::HttpsRemote => {
                self.http
                    .call_tool(server, gate, project_id, tool_name, arguments, timeout)
                    .await
            }
            McpTransport::LocalRestricted => {
                self.stdio
                    .call_tool(server, gate, project_id, tool_name, arguments, timeout)
                    .await
            }
        }
    }
}

fn validate_stdio_server(server: &McpServerConfig) -> Result<(), McpClientError> {
    if server.transport != McpTransport::LocalRestricted {
        return Err(McpClientError::InvalidTransport(server.id.clone()));
    }
    if server.endpoint.trim().is_empty() {
        return Err(McpClientError::Transport(
            "local MCP server command must not be empty".to_owned(),
        ));
    }
    Ok(())
}

fn resolve_env_file_path(server: &McpServerConfig, raw_env_file: &str) -> PathBuf {
    let candidate = Path::new(raw_env_file);
    if candidate.is_absolute() {
        return candidate.to_path_buf();
    }
    if let McpServerOrigin::JsonImport(origin_path) = &server.origin
        && let Some(parent) = Path::new(origin_path).parent()
        && !parent.as_os_str().is_empty()
    {
        let joined = parent.join(candidate);
        if joined.exists() {
            return joined;
        }
    }
    candidate.to_path_buf()
}

fn parse_dotenv_entries(content: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let line = trimmed
            .strip_prefix("export ")
            .map(str::trim)
            .unwrap_or(trimmed);
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty() {
            continue;
        }
        let val = raw_val.trim();
        let parsed_val = if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
            let inner = &val[1..val.len() - 1];
            let mut out = String::with_capacity(inner.len());
            let mut chars = inner.chars();
            while let Some(ch) = chars.next() {
                if ch == '\\' {
                    match chars.next() {
                        Some('n') => out.push('\n'),
                        Some('r') => out.push('\r'),
                        Some('t') => out.push('\t'),
                        Some('"') => out.push('"'),
                        Some('\\') => out.push('\\'),
                        Some(other) => {
                            out.push('\\');
                            out.push(other);
                        }
                        None => out.push('\\'),
                    }
                } else {
                    out.push(ch);
                }
            }
            out
        } else if val.len() >= 2 && val.starts_with('\'') && val.ends_with('\'') {
            val[1..val.len() - 1].to_owned()
        } else {
            val.to_owned()
        };
        entries.push((key.to_owned(), parsed_val));
    }
    entries
}

fn expand_env_placeholders(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find('}') {
            let var_name = &after[..end];
            if !var_name.is_empty()
                && var_name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
                && let Ok(resolved) = std::env::var(var_name)
            {
                out.push_str(&resolved);
            } else {
                out.push_str(&rest[start..start + 2 + end + 1]);
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn collect_stdio_env(server: &McpServerConfig) -> Result<BTreeMap<String, String>, McpClientError> {
    let mut merged = BTreeMap::new();
    if let Some(raw_env_file) = &server.env_file {
        let path = resolve_env_file_path(server, raw_env_file);
        let content = std::fs::read_to_string(&path).map_err(|e| {
            McpClientError::Transport(format!(
                "failed to read MCP env_file `{}`: {}",
                redact_secrets(&path.to_string_lossy()),
                redact_secrets(&e.to_string())
            ))
        })?;
        for (k, v) in parse_dotenv_entries(&content) {
            merged.insert(k, v);
        }
    }
    for (k, v) in &server.env {
        merged.insert(k.clone(), expand_env_placeholders(v));
    }
    Ok(merged)
}

fn spawn_stdio_session(
    server: &McpServerConfig,
    fingerprint: StdioConfigFingerprint,
) -> Result<Arc<StdioSession>, McpClientError> {
    let extra_env = collect_stdio_env(server)?;
    let mut cmd = Command::new(&server.endpoint);
    cmd.args(&server.args)
        .envs(extra_env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd.spawn().map_err(|e| {
        McpClientError::Transport(format!(
            "failed to launch local MCP server `{}`: {}",
            redact_secrets(&server.endpoint),
            redact_secrets(&e.to_string())
        ))
    })?;

    let pid = child.id();
    let stdin = child.stdin.take().ok_or_else(|| {
        McpClientError::Transport("failed to capture local MCP server stdin".to_owned())
    })?;
    let stdout = child.stdout.take().ok_or_else(|| {
        McpClientError::Transport("failed to capture local MCP server stdout".to_owned())
    })?;
    let stderr = child.stderr.take().ok_or_else(|| {
        McpClientError::Transport("failed to capture local MCP server stderr".to_owned())
    })?;

    let pending: Arc<Mutex<PendingRpcMap>> = Arc::new(Mutex::new(HashMap::new()));
    let stderr_tail = Arc::new(Mutex::new(StderrRingBuffer::default()));
    let (stderr_done_tx, stderr_done_rx) = watch::channel(false);
    let dead = Arc::new(AtomicBool::new(false));
    let dead_reason = Arc::new(Mutex::new(None));
    let killed = Arc::new(AtomicBool::new(false));

    let stderr_task = {
        let stderr_tail = Arc::clone(&stderr_tail);
        tokio::spawn(async move {
            let mut reader = stderr;
            let mut chunk = [0u8; 4096];
            loop {
                match reader.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let mut guard = stderr_tail
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        guard.push(&chunk[..n]);
                    }
                }
            }
            let _ = stderr_done_tx.send(true);
        })
    };

    let reader_task = {
        let pending = Arc::clone(&pending);
        let stderr_tail = Arc::clone(&stderr_tail);
        let dead = Arc::clone(&dead);
        let dead_reason = Arc::clone(&dead_reason);
        tokio::spawn(async move {
            run_stdio_stdout_loop(
                stdout,
                pending,
                stderr_tail,
                stderr_done_rx,
                dead,
                dead_reason,
            )
            .await;
        })
    };

    Ok(Arc::new(StdioSession {
        fingerprint,
        pid,
        stdin: tokio::sync::Mutex::new(Some(stdin)),
        child: tokio::sync::Mutex::new(child),
        pending,
        stderr_tail,
        dead,
        dead_reason,
        initialized: AtomicBool::new(false),
        killed,
        reader_task: Mutex::new(Some(reader_task)),
        stderr_task: Mutex::new(Some(stderr_task)),
    }))
}

async fn write_stdio_line(
    stdin_mutex: &tokio::sync::Mutex<Option<ChildStdin>>,
    bytes: &[u8],
) -> Result<(), McpClientError> {
    let mut guard = stdin_mutex.lock().await;
    let Some(stdin) = guard.as_mut() else {
        return Err(McpClientError::Transport(
            "local MCP stdio stdin is closed".to_owned(),
        ));
    };
    stdin
        .write_all(bytes)
        .await
        .map_err(|e| McpClientError::Transport(redact_secrets(&e.to_string())))?;
    stdin
        .flush()
        .await
        .map_err(|e| McpClientError::Transport(redact_secrets(&e.to_string())))?;
    Ok(())
}

async fn read_bounded_stdio_line(
    reader: &mut BufReader<ChildStdout>,
    buf: &mut Vec<u8>,
    max_bytes: usize,
) -> Result<Option<String>, McpClientError> {
    buf.clear();
    loop {
        let available = reader
            .fill_buf()
            .await
            .map_err(|e| McpClientError::Transport(redact_secrets(&e.to_string())))?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }
        if let Some(pos) = memchr::memchr(b'\n', available) {
            let to_copy = pos;
            if buf.len().saturating_add(to_copy) > max_bytes {
                reader.consume(pos + 1);
                return Err(McpClientError::Protocol(format!(
                    "stdio JSON-RPC line exceeded limit of {max_bytes} bytes"
                )));
            }
            buf.extend_from_slice(&available[..to_copy]);
            reader.consume(pos + 1);
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            break;
        }
        let len = available.len();
        if buf.len().saturating_add(len) > max_bytes {
            reader.consume(len);
            return Err(McpClientError::Protocol(format!(
                "stdio JSON-RPC line exceeded limit of {max_bytes} bytes"
            )));
        }
        buf.extend_from_slice(available);
        reader.consume(len);
    }

    Ok(Some(String::from_utf8(std::mem::take(buf)).unwrap_or_else(
        |err| String::from_utf8_lossy(err.as_bytes()).into_owned(),
    )))
}

async fn run_stdio_stdout_loop(
    stdout: ChildStdout,
    pending: Arc<Mutex<PendingRpcMap>>,
    stderr_tail: Arc<Mutex<StderrRingBuffer>>,
    mut stderr_done: watch::Receiver<bool>,
    dead: Arc<AtomicBool>,
    dead_reason: Arc<Mutex<Option<String>>>,
) {
    let mut reader = BufReader::new(stdout);
    let mut buf = Vec::new();
    let mut failure: Option<McpClientError> = None;

    loop {
        match read_bounded_stdio_line(&mut reader, &mut buf, MAX_MCP_STDIO_LINE_BYTES).await {
            Ok(Some(line)) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let parsed: Value = match serde_json::from_str(trimmed) {
                    Ok(v) => v,
                    Err(_) => {
                        failure = Some(McpClientError::Protocol(
                            "invalid JSON-RPC line from local stdio server".to_owned(),
                        ));
                        break;
                    }
                };
                dispatch_stdio_message(&pending, parsed);
            }
            Ok(None) => break,
            Err(err) => {
                failure = Some(err);
                break;
            }
        }
    }

    // Give the stderr drainer a brief window to flush trailing diagnostics on process exit.
    let _ = tokio::time::timeout(
        Duration::from_millis(100),
        stderr_done.wait_for(|done| *done),
    )
    .await;
    let stderr_summary = stderr_tail
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .redacted_summary();

    let terminal_error = match failure {
        Some(err) => err,
        None => {
            let msg = match stderr_summary {
                Some(s) => format!("local MCP stdio process exited unexpectedly: {s}"),
                None => "local MCP stdio process exited unexpectedly".to_owned(),
            };
            McpClientError::Transport(msg)
        }
    };

    {
        let mut reason = dead_reason
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if reason.is_none() {
            *reason = Some(redact_secrets(&terminal_error.to_string()));
        }
    }
    dead.store(true, Ordering::Release);

    let waiters: Vec<oneshot::Sender<Result<Value, McpClientError>>> = {
        let mut map = pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.drain().map(|(_, tx)| tx).collect()
    };
    for tx in waiters {
        let _ = tx.send(Err(terminal_error.clone()));
    }
}

fn dispatch_stdio_message(pending: &Arc<Mutex<PendingRpcMap>>, message: Value) {
    match message {
        Value::Object(map) => {
            if let Some(req_id) = extract_response_id(&map) {
                let sender = {
                    let mut guard = pending
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    guard.remove(&req_id)
                };
                if let Some(tx) = sender {
                    let _ = tx.send(Ok(Value::Object(map)));
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                if let Value::Object(map) = item {
                    dispatch_stdio_message(pending, Value::Object(map));
                }
            }
        }
        _ => {}
    }
}

fn extract_response_id(obj: &serde_json::Map<String, Value>) -> Option<u64> {
    if !obj.contains_key("result") && !obj.contains_key("error") {
        return None;
    }
    match obj.get("id") {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => s.parse::<u64>().ok(),
        _ => None,
    }
}

#[cfg(unix)]
fn stdio_process_group_alive_sync(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    std::process::Command::new("kill")
        .args(["-s", "0", "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(unix)]
async fn stdio_process_group_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    Command::new("kill")
        .args(["-s", "0", "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success())
}

async fn kill_stdio_tree(pid: Option<u32>, child: &mut Child) {
    let Some(pid) = pid else {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(MCP_KILL_GRACE, child.wait()).await;
        return;
    };
    #[cfg(windows)]
    {
        let mut k = Command::new("taskkill");
        k.args(["/pid", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        k.creation_flags(CREATE_NO_WINDOW);
        let _ = k.status().await;
        let _ = tokio::time::timeout(MCP_KILL_GRACE, child.wait()).await;
    }
    #[cfg(unix)]
    {
        if pid > 0 {
            let pgid = format!("-{pid}");
            let _ = Command::new("kill")
                .args(["-s", "TERM", "--", &pgid])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            let exited = tokio::time::timeout(MCP_KILL_GRACE, child.wait())
                .await
                .is_ok();
            let group_still_alive = stdio_process_group_alive(pid).await;
            if !exited || group_still_alive {
                let _ = Command::new("kill")
                    .args(["-s", "KILL", "--", &pgid])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
                let _ = child.start_kill();
                let _ = tokio::time::timeout(MCP_KILL_GRACE, child.wait()).await;
                let kill_deadline = Instant::now() + Duration::from_millis(100);
                while stdio_process_group_alive(pid).await && Instant::now() < kill_deadline {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
        }
    }
}

fn kill_stdio_tree_sync(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/pid", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(unix)]
    {
        if pid > 0 {
            let pgid = format!("-{pid}");
            let _ = std::process::Command::new("kill")
                .args(["-s", "TERM", "--", &pgid])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let deadline = std::time::Instant::now() + MCP_KILL_GRACE;
            while stdio_process_group_alive_sync(pid) {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                if remaining.is_zero() {
                    let _ = std::process::Command::new("kill")
                        .args(["-s", "KILL", "--", &pgid])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                    let kill_deadline = std::time::Instant::now() + Duration::from_millis(100);
                    while stdio_process_group_alive_sync(pid)
                        && std::time::Instant::now() < kill_deadline
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    break;
                }
                std::thread::sleep(remaining.min(Duration::from_millis(10)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_skill(id: &str, command: &str, scope: SkillScope) -> SkillItem {
        SkillItem {
            id: id.to_owned(),
            name: format!("Skill {id}"),
            command: command.to_owned(),
            scope,
            content_md: "# Safe markdown\n```sh\necho never-executed\n```".to_owned(),
            enabled: true,
        }
    }

    #[test]
    fn skill_library_crud_and_project_isolation() {
        let mut lib = SkillLibrary::new();
        lib.add(make_skill("g1", "/review", SkillScope::Global))
            .unwrap();
        lib.add(make_skill(
            "p1",
            "/deploy",
            SkillScope::Project("proj-a".to_owned()),
        ))
        .unwrap();
        lib.add(make_skill(
            "p2",
            "/deploy",
            SkillScope::Project("proj-b".to_owned()),
        ))
        .unwrap();

        let proj_a_list = lib.list_for_project(Some("proj-a"));
        assert_eq!(proj_a_list.len(), 2);
        assert!(proj_a_list.iter().all(|s| s.id != "p2"));

        let matches = lib.find_by_command("/dep", Some("proj-a"));
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, "p1");

        let mut updated = lib.get("p1").unwrap().clone();
        updated.name = "Updated Deploy".to_owned();
        lib.update(updated).unwrap();
        assert_eq!(lib.get("p1").unwrap().name, "Updated Deploy");

        lib.remove("p1").unwrap();
        assert!(lib.get("p1").is_none());
    }

    #[test]
    fn skill_library_rejects_oversized_content() {
        let mut lib = SkillLibrary::new();
        let mut skill = make_skill("big", "/big", SkillScope::Global);
        skill.content_md = "x".repeat(MAX_SKILL_CONTENT_BYTES + 1);

        let err = lib.add(skill).unwrap_err();
        assert!(matches!(err, SkillError::ContentTooLarge { .. }));
    }

    #[test]
    fn mcp_catalog_rejects_insecure_http_and_allows_https_or_loopback() {
        let mut catalog = McpCatalog::new();

        for (id, endpoint) in [
            ("remote-http", "http://example.com/mcp"),
            ("mixed-case-http", "HTTP://example.com/mcp"),
            ("missing-host", "https://"),
            ("malformed", "not-a-url"),
            (
                "userinfo-localhost",
                "http://localhost:@evil.example.com/mcp",
            ),
            ("userinfo-127", "http://127.0.0.1:@attacker.com/mcp"),
            (
                "userinfo-redacted",
                "http://localhost:[redacted]@evil.example.com/mcp",
            ),
            ("userinfo-https", "https://user:@evil.example.com/mcp"),
        ] {
            let config = McpServerConfig::new(
                id,
                format!("Rejected {id}"),
                McpTransport::HttpsRemote,
                endpoint,
            );
            assert!(
                matches!(
                    catalog.register(config),
                    Err(McpCatalogError::InsecureEndpoint(_))
                ),
                "expected InsecureEndpoint for {endpoint}"
            );
        }

        for (id, endpoint) in [
            ("local-localhost", "http://localhost:8080/mcp"),
            ("local-ipv4", "http://127.0.0.1:8080/mcp"),
            ("local-ipv6", "http://[::1]:8080/mcp"),
            ("prod-root", "https://mcp.example.com"),
            ("prod-v1", "https://mcp.example.com/v1"),
        ] {
            let config = McpServerConfig::new(
                id,
                format!("Allowed {id}"),
                McpTransport::HttpsRemote,
                endpoint,
            );
            catalog
                .register(config)
                .unwrap_or_else(|err| panic!("expected {endpoint} to be allowed, got {err}"));
        }
    }

    #[test]
    fn mcp_catalog_rejects_hardcoded_secrets() {
        let err =
            McpCatalog::validate_raw_config(r#"{"token":"sk-1234567890abcdef1234567890abcdef"}"#)
                .unwrap_err();
        assert_eq!(err, McpCatalogError::HardcodedSecret("raw_config"));

        let mut catalog = McpCatalog::new();
        let err = catalog
            .register(McpServerConfig::new(
                "secret-endpoint",
                "Secret Endpoint",
                McpTransport::HttpsRemote,
                "https://user:supersecret@mcp.example.com/v1",
            ))
            .unwrap_err();
        assert_eq!(err, McpCatalogError::HardcodedSecret("endpoint"));
    }

    #[test]
    fn mcp_catalog_imports_claude_desktop_and_http_servers_preserving_fields() {
        let json = r#"{
            // JSONC comment supported for Continue/Claude configs
            "mcpServers": {
                "filesystem": {
                    "command": "npx",
                    "args": ["-y", "@modelcontextprotocol/server-filesystem", "C:\\workspace"],
                    "env": {
                        "NODE_ENV": "production",
                        "GITHUB_TOKEN": "${GITHUB_TOKEN}"
                    },
                    "envFile": ".env.mcp",
                },
                "remote-docs": {
                    "type": "http",
                    "url": "https://mcp.example.com/v1",
                    "headers": {
                        "Authorization": "Bearer ${DOCS_API_TOKEN}",
                        "Accept": "application/json"
                    }
                }
            }
        }"#;

        let mut catalog = McpCatalog::new();
        let report = catalog.import_json(
            json,
            McpServerScope::Global,
            McpServerOrigin::JsonImport("claude_desktop_config.json".to_owned()),
        );

        assert!(
            report.warnings.is_empty(),
            "unexpected warnings: {:?}",
            report.warnings
        );
        assert_eq!(report.imported.len(), 2);
        assert_eq!(catalog.len(), 2);

        let fs = catalog.get("global:filesystem").unwrap();
        assert_eq!(fs.transport, McpTransport::LocalRestricted);
        assert_eq!(fs.endpoint, "npx");
        assert_eq!(
            fs.args,
            vec![
                "-y",
                "@modelcontextprotocol/server-filesystem",
                "C:\\workspace"
            ]
        );
        assert_eq!(
            fs.env.get("NODE_ENV").map(String::as_str),
            Some("production")
        );
        assert_eq!(
            fs.env.get("GITHUB_TOKEN").map(String::as_str),
            Some("${GITHUB_TOKEN}")
        );
        assert_eq!(fs.env_file.as_deref(), Some(".env.mcp"));
        assert_eq!(fs.scope, McpServerScope::Global);

        let remote = catalog.get("global:remote-docs").unwrap();
        assert_eq!(remote.transport, McpTransport::HttpsRemote);
        assert_eq!(remote.endpoint, "https://mcp.example.com/v1");
        assert_eq!(
            remote.headers.get("Authorization").map(String::as_str),
            Some("Bearer ${DOCS_API_TOKEN}")
        );
        assert_eq!(
            remote.headers.get("Accept").map(String::as_str),
            Some("application/json")
        );
    }

    #[test]
    fn mcp_catalog_imports_single_server_json_format() {
        let json = r#"{
            "name": "sqlite-local",
            "command": "uvx",
            "args": ["mcp-server-sqlite", "--db-path", "./app.db"],
            "env": { "LOG_LEVEL": "info" }
        }"#;

        let mut catalog = McpCatalog::new();
        let report = catalog.import_json(
            json,
            McpServerScope::Global,
            McpServerOrigin::JsonImport("sqlite.json".to_owned()),
        );

        assert!(report.warnings.is_empty());
        assert_eq!(report.imported.len(), 1);
        let srv = catalog.get("global:sqlite-local").unwrap();
        assert_eq!(srv.transport, McpTransport::LocalRestricted);
        assert_eq!(srv.endpoint, "uvx");
        assert_eq!(srv.args.len(), 3);
    }

    #[test]
    fn mcp_catalog_rejects_literal_secrets_and_allows_placeholders() {
        let json = r#"{
            "mcpServers": {
                "bad-env-sk": {
                    "command": "node",
                    "args": ["server.js"],
                    "env": { "OPENAI_API_KEY": "sk-1234567890abcdef1234567890abcdef" }
                },
                "bad-env-ghp": {
                    "command": "node",
                    "args": ["server.js"],
                    "env": { "GITHUB_TOKEN": "ghp_1234567890abcdefghijklmnopqrstuvwxyz" }
                },
                "bad-header-bearer": {
                    "url": "https://mcp.example.com/v1",
                    "headers": { "Authorization": "Bearer super-secret-literal-token" }
                },
                "bad-args-flag": {
                    "command": "node",
                    "args": ["server.js", "--api-key=literal-key-value"]
                },
                "good-placeholders": {
                    "url": "https://mcp.example.com/v2",
                    "headers": {
                        "Authorization": "Bearer ${API_TOKEN}",
                        "X-Api-Key": "<YOUR_API_KEY>"
                    },
                    "env": {
                        "SECRET_KEY": "${MY_SECRET}",
                        "PASSWORD": "<db-password>"
                    }
                }
            }
        }"#;

        let mut catalog = McpCatalog::new();
        let report = catalog.import_json(
            json,
            McpServerScope::Global,
            McpServerOrigin::JsonImport("mixed.json".to_owned()),
        );

        assert_eq!(report.imported.len(), 1);
        assert_eq!(report.imported[0].name, "good-placeholders");
        assert_eq!(report.warnings.len(), 4);

        for warning in &report.warnings {
            assert!(!warning.message.contains("sk-1234567890"));
            assert!(!warning.message.contains("ghp_1234567890"));
            assert!(!warning.message.contains("super-secret-literal-token"));
        }
    }

    #[test]
    fn mcp_catalog_replace_project_servers_preserves_global_entries() {
        let mut catalog = McpCatalog::new();
        let mut global_cfg = McpServerConfig::new(
            "global:personal",
            "personal",
            McpTransport::HttpsRemote,
            "https://personal.example.com/mcp",
        );
        global_cfg.scope = McpServerScope::Global;
        catalog.register(global_cfg).unwrap();

        let mut proj_a_cfg = McpServerConfig::new(
            "project:proj-a:repo-mcp",
            "repo-mcp",
            McpTransport::LocalRestricted,
            "npx",
        );
        proj_a_cfg.scope = McpServerScope::Project("proj-a".to_owned());
        catalog.register(proj_a_cfg).unwrap();

        let mut proj_b_cfg = McpServerConfig::new(
            "project:proj-b:other-mcp",
            "other-mcp",
            McpTransport::LocalRestricted,
            "uvx",
        );
        proj_b_cfg.scope = McpServerScope::Project("proj-b".to_owned());

        let (removed, warnings) = catalog.replace_project_servers(vec![proj_b_cfg]);
        assert_eq!(removed, vec!["project:proj-a:repo-mcp"]);
        assert!(warnings.is_empty());
        assert!(catalog.get("global:personal").is_some());
        assert!(catalog.get("project:proj-a:repo-mcp").is_none());
        assert!(catalog.get("project:proj-b:other-mcp").is_some());
        assert_eq!(catalog.len(), 2);
    }

    #[test]
    fn mcp_catalog_remove_global_servers_clears_state_and_tools_preserving_project_servers() {
        let mut catalog = McpCatalog::new();

        let mut global_cfg = McpServerConfig::new(
            "global:docs",
            "docs",
            McpTransport::HttpsRemote,
            "https://docs.example.com/mcp",
        );
        global_cfg.scope = McpServerScope::Global;
        catalog.register(global_cfg).unwrap();
        catalog
            .update_discovered_tools(
                "global:docs",
                vec![
                    McpToolDescriptor {
                        name: "search_docs".to_owned(),
                        description: "Search docs".to_owned(),
                        is_write_operation: false,
                    },
                    McpToolDescriptor {
                        name: "edit_doc".to_owned(),
                        description: "Edit doc".to_owned(),
                        is_write_operation: true,
                    },
                ],
                McpServerState::Connected,
            )
            .unwrap();

        let mut proj_cfg = McpServerConfig::new(
            "project:proj-a:repo-mcp",
            "repo-mcp",
            McpTransport::LocalRestricted,
            "npx",
        );
        proj_cfg.scope = McpServerScope::Project("proj-a".to_owned());
        catalog.register(proj_cfg).unwrap();
        catalog
            .update_discovered_tools(
                "project:proj-a:repo-mcp",
                vec![McpToolDescriptor {
                    name: "read_repo".to_owned(),
                    description: "Read repository".to_owned(),
                    is_write_operation: false,
                }],
                McpServerState::Connected,
            )
            .unwrap();

        assert_eq!(catalog.server_count(), 2);
        assert_eq!(catalog.iter().count(), 2);
        assert_eq!(catalog.connected_server_count(), 2);
        assert_eq!(catalog.total_discovered_tool_count(), 3);

        let removed = catalog.remove_global_servers();
        assert_eq!(removed, vec!["global:docs"]);
        assert!(catalog.get("global:docs").is_none());
        assert_eq!(catalog.state("global:docs"), None);
        assert!(catalog.discovered_tools("global:docs").is_empty());

        assert!(catalog.get("project:proj-a:repo-mcp").is_some());
        assert_eq!(
            catalog.state("project:proj-a:repo-mcp"),
            Some(McpServerState::Connected)
        );
        assert_eq!(catalog.discovered_tools("project:proj-a:repo-mcp").len(), 1);
        assert_eq!(catalog.server_count(), 1);
        assert_eq!(catalog.iter().count(), 1);
        assert_eq!(catalog.connected_server_count(), 1);
        assert_eq!(catalog.total_discovered_tool_count(), 1);

        // Calling remove_global_servers with no global servers left is a safe no-op.
        assert!(catalog.remove_global_servers().is_empty());
        assert_eq!(catalog.server_count(), 1);
        assert_eq!(catalog.connected_server_count(), 1);
        assert_eq!(catalog.total_discovered_tool_count(), 1);
    }

    #[test]
    fn mcp_server_redacted_preview_keeps_placeholders_and_masks_secrets() {
        let mut cfg = McpServerConfig::new(
            "global:demo",
            "demo",
            McpTransport::HttpsRemote,
            "https://mcp.example.com/v1",
        );
        cfg.headers
            .insert("Authorization".to_owned(), "Bearer ${TOKEN}".to_owned());
        cfg.headers
            .insert("X-Custom-Key".to_owned(), "literal-should-mask".to_owned());
        let preview = cfg.redacted_detail_preview();
        assert!(preview.contains("Bearer ${TOKEN}"));
        assert!(!preview.contains("literal-should-mask"));
        assert!(preview.contains("[redacted]"));
    }

    #[test]
    fn mcp_gate_allow_once_is_one_shot_and_deny_blocks() {
        let mut gate = McpGate::new();
        let once_key = McpPermissionKey::new("srv-1", "read_file", "proj-a");
        let deny_key = McpPermissionKey::new("srv-1", "delete_file", "proj-a");

        gate.set_permission(once_key.clone(), McpPermission::AllowOnce);
        gate.set_permission(deny_key.clone(), McpPermission::Deny);

        assert!(gate.check_and_record(&once_key, "first call"));
        assert!(!gate.check_and_record(&once_key, "second call"));
        assert!(!gate.check_and_record(&deny_key, "denied call"));
        assert_eq!(gate.denied_count(), 2);
    }

    #[test]
    fn mcp_gate_revoke_server_and_redacts_tokens_in_audit_log() {
        let mut gate = McpGate::new();
        let key_srv1 = McpPermissionKey::new("srv-1", "query", "proj-a");
        let key_srv2 = McpPermissionKey::new("srv-2", "query", "proj-a");

        gate.set_permission(key_srv1.clone(), McpPermission::AllowSession);
        gate.set_permission(key_srv2.clone(), McpPermission::AllowSession);

        let secret = "ghp_1234567890abcdefghijklmnopqrstuvwxyz";
        assert!(gate.check_and_record(&key_srv1, &format!("auth={secret}")));

        gate.revoke_server("srv-1");
        assert!(!gate.check_and_record(&key_srv1, "after revoke"));
        assert!(gate.check_and_record(&key_srv2, "srv-2 still allowed"));

        for record in gate.audit_log() {
            assert!(!record.summary.contains(secret));
        }
    }

    struct MockHttpRequest {
        method: String,
        headers: HashMap<String, String>,
        body: String,
    }

    struct MockHttpResponse {
        status: u16,
        reason: &'static str,
        headers: Vec<(String, String)>,
        body: String,
    }

    impl MockHttpResponse {
        fn json(body: impl Into<String>) -> Self {
            Self {
                status: 200,
                reason: "OK",
                headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
                body: body.into(),
            }
        }

        fn sse(body: impl Into<String>) -> Self {
            Self {
                status: 200,
                reason: "OK",
                headers: vec![("Content-Type".to_owned(), "text/event-stream".to_owned())],
                body: body.into(),
            }
        }

        fn status(status: u16, reason: &'static str, body: impl Into<String>) -> Self {
            Self {
                status,
                reason,
                headers: vec![("Content-Type".to_owned(), "text/plain".to_owned())],
                body: body.into(),
            }
        }

        fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
            self.headers.push((name.into(), value.into()));
            self
        }
    }

    fn spawn_mock_mcp_server<F>(
        handler: F,
    ) -> (String, std::sync::Arc<std::sync::atomic::AtomicBool>)
    where
        F: Fn(MockHttpRequest) -> MockHttpResponse + Send + Sync + 'static,
    {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback test server");
        listener
            .set_nonblocking(true)
            .expect("set_nonblocking on test listener");
        let addr = listener.local_addr().expect("local_addr");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);

        std::thread::spawn(move || {
            while !stop_flag.load(AtomicOrdering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));

                        let mut request_line = String::new();
                        if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                            continue;
                        }
                        let method = request_line
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_owned();

                        let mut headers = HashMap::new();
                        let mut content_length = 0usize;
                        loop {
                            let mut line = String::new();
                            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                                break;
                            }
                            let trimmed = line.trim_end_matches(['\r', '\n']);
                            if trimmed.is_empty() {
                                break;
                            }
                            if let Some((k, v)) = trimmed.split_once(':') {
                                let key = k.trim().to_ascii_lowercase();
                                let val = v.trim().to_owned();
                                if key == "content-length" {
                                    content_length = val.parse().unwrap_or(0);
                                }
                                headers.insert(key, val);
                            }
                        }

                        let mut body_bytes = vec![0u8; content_length];
                        if content_length > 0 {
                            let _ = reader.read_exact(&mut body_bytes);
                        }
                        let body = String::from_utf8_lossy(&body_bytes).into_owned();

                        let resp = handler(MockHttpRequest {
                            method,
                            headers,
                            body,
                        });

                        let mut raw = format!(
                            "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                            resp.status,
                            resp.reason,
                            resp.body.len()
                        );
                        for (k, v) in resp.headers {
                            raw.push_str(&format!("{k}: {v}\r\n"));
                        }
                        raw.push_str("\r\n");
                        raw.push_str(&resp.body);
                        let _ = stream.write_all(raw.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        (format!("http://{addr}/mcp"), stop)
    }

    #[tokio::test]
    async fn mcp_http_client_json_handshake_sse_and_paginated_discovery() {
        use std::sync::{Arc, Mutex as StdMutex};

        let recorded_methods: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));
        let recorded_clone = Arc::clone(&recorded_methods);

        let (endpoint, stop) = spawn_mock_mcp_server(move |req| {
            assert_eq!(
                req.headers.get("accept").map(String::as_str),
                Some(MCP_ACCEPT_HEADER)
            );
            assert_eq!(
                req.headers.get("authorization").map(String::as_str),
                Some("Bearer tok-win-123")
            );
            let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            let method = parsed
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let id = parsed.get("id").and_then(Value::as_u64).unwrap_or(0);
            recorded_clone.lock().unwrap().push(method.clone());

            match method.as_str() {
                "initialize" => {
                    assert_eq!(
                        parsed["params"]["protocolVersion"].as_str(),
                        Some(MCP_PROTOCOL_VERSION)
                    );
                    MockHttpResponse::json(
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": { "protocolVersion": MCP_PROTOCOL_VERSION, "capabilities": {} }
                        })
                        .to_string(),
                    )
                    .with_header(MCP_SESSION_ID_HEADER, "win-sess-1")
                }
                "notifications/initialized" => {
                    assert_eq!(
                        req.headers.get("mcp-session-id").map(String::as_str),
                        Some("win-sess-1")
                    );
                    MockHttpResponse::status(202, "Accepted", "")
                }
                "tools/list" => {
                    assert_eq!(
                        req.headers.get("mcp-session-id").map(String::as_str),
                        Some("win-sess-1")
                    );
                    let cursor = parsed["params"].get("cursor").and_then(Value::as_str);
                    if cursor.is_none() {
                        MockHttpResponse::json(
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "tools": [{
                                        "name": "search_docs",
                                        "description": "Search documentation",
                                        "annotations": { "readOnlyHint": true }
                                    }],
                                    "nextCursor": "page-2"
                                }
                            })
                            .to_string(),
                        )
                    } else {
                        assert_eq!(cursor, Some("page-2"));
                        let sse_body = format!(
                            ": keepalive\nevent: message\ndata: {}\n\ndata: {}\n\n",
                            json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": {"p": 1}}),
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "tools": [{
                                        "name": "delete_item",
                                        "description": "Delete an item",
                                        "annotations": { "destructiveHint": true }
                                    }],
                                    "nextCursor": Value::Null
                                }
                            })
                        );
                        MockHttpResponse::sse(sse_body)
                    }
                }
                "tools/call" => {
                    assert_eq!(
                        req.headers.get("mcp-session-id").map(String::as_str),
                        Some("win-sess-1")
                    );
                    let sse_body = format!(
                        "data: {}\n\ndata: {}\n\n",
                        json!({"jsonrpc": "2.0", "method": "notifications/message", "params": {"text": "running"}}),
                        json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": "done-sse"}]}})
                    );
                    MockHttpResponse::sse(sse_body)
                }
                _ => MockHttpResponse::status(400, "Bad Request", "unexpected method"),
            }
        });

        let server = McpServerConfig::new(
            "srv-win",
            "Local Win MCP",
            McpTransport::HttpsRemote,
            endpoint,
        );
        let mut catalog = McpCatalog::new();
        catalog.register(server.clone()).unwrap();

        let client = McpHttpClient::new();
        client.set_credential(&server.id, "tok-win-123").unwrap();

        let tools = client
            .discover_tools(&server, &mut catalog, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].name, "search_docs");
        assert!(!tools[0].is_write_operation);
        assert_eq!(tools[1].name, "delete_item");
        assert!(tools[1].is_write_operation);
        assert_eq!(catalog.state(&server.id), Some(McpServerState::Connected));
        assert_eq!(catalog.connected_server_count(), 1);
        assert_eq!(catalog.total_discovered_tool_count(), 2);
        assert_eq!(client.session_id(&server.id).as_deref(), Some("win-sess-1"));

        // Verify mandatory McpGate enforcement on tools/call
        let mut gate = McpGate::new();
        let denied = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "search_docs",
                json!({"q": "mcp"}),
                Duration::from_secs(5),
            )
            .await
            .unwrap_err();
        assert!(matches!(denied, McpClientError::PermissionDenied { .. }));

        let key = McpPermissionKey::new(&server.id, "search_docs", "proj-1");
        gate.set_permission(key, McpPermission::AllowOnce);
        let call_res = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "search_docs",
                json!({"q": "mcp"}),
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        assert_eq!(call_res["content"][0]["text"], "done-sse");

        let methods = recorded_methods.lock().unwrap().clone();
        assert_eq!(
            methods,
            vec![
                "initialize",
                "notifications/initialized",
                "tools/list",
                "tools/list",
                "tools/call"
            ]
        );
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    #[tokio::test]
    async fn mcp_http_client_404_reinitializes_once_and_disconnect_sends_delete() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};

        let init_count = Arc::new(AtomicUsize::new(0));
        let expired_once = Arc::new(AtomicBool::new(false));
        let deleted_session = Arc::new(Mutex::new(None::<String>));

        let init_c = Arc::clone(&init_count);
        let exp_c = Arc::clone(&expired_once);
        let del_c = Arc::clone(&deleted_session);

        let (endpoint, stop) = spawn_mock_mcp_server(move |req| {
            if req.method == "DELETE" {
                *del_c.lock().unwrap() = req.headers.get("mcp-session-id").cloned();
                return MockHttpResponse::status(204, "No Content", "");
            }
            let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            let method = parsed.get("method").and_then(Value::as_str).unwrap_or("");
            let id = parsed.get("id").and_then(Value::as_u64).unwrap_or(0);
            match method {
                "initialize" => {
                    let n = init_c.fetch_add(1, AtomicOrdering::SeqCst) + 1;
                    MockHttpResponse::json(
                        json!({"jsonrpc": "2.0", "id": id, "result": {"protocolVersion": MCP_PROTOCOL_VERSION}})
                            .to_string(),
                    )
                    .with_header(MCP_SESSION_ID_HEADER, format!("sess-{n}"))
                }
                "notifications/initialized" => MockHttpResponse::status(202, "Accepted", ""),
                "tools/call" => {
                    let sid = req.headers.get("mcp-session-id").map(String::as_str);
                    if sid == Some("sess-1") && !exp_c.swap(true, AtomicOrdering::SeqCst) {
                        MockHttpResponse::status(404, "Not Found", "session expired")
                    } else if sid == Some("sess-2") {
                        MockHttpResponse::json(
                            json!({"jsonrpc": "2.0", "id": id, "result": {"recovered": true}})
                                .to_string(),
                        )
                    } else {
                        MockHttpResponse::status(400, "Bad Request", "unexpected session")
                    }
                }
                _ => MockHttpResponse::status(400, "Bad Request", "unexpected method"),
            }
        });

        let server = McpServerConfig::new(
            "srv-404",
            "Expiring Server",
            McpTransport::HttpsRemote,
            endpoint,
        );
        let client = McpHttpClient::new();
        let mut gate = McpGate::new();
        gate.set_permission(
            McpPermissionKey::new(&server.id, "ping", "proj-1"),
            McpPermission::AllowSession,
        );

        let res = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "ping",
                json!({}),
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        assert_eq!(res["recovered"], true);
        assert_eq!(init_count.load(AtomicOrdering::SeqCst), 2);
        assert_eq!(client.session_id(&server.id).as_deref(), Some("sess-2"));

        client.revoke_server(&server.id, &mut gate).await;
        assert!(client.session_id(&server.id).is_none());
        assert_eq!(deleted_session.lock().unwrap().as_deref(), Some("sess-2"));
        assert!(!gate.check_and_record(
            &McpPermissionKey::new(&server.id, "ping", "proj-1"),
            "after revoke"
        ));

        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    #[tokio::test]
    async fn mcp_http_client_enforces_page_limit_and_rejects_insecure_http() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

        let insecure = McpServerConfig::new(
            "bad-http",
            "Bad HTTP",
            McpTransport::HttpsRemote,
            "http://evil.example.com/mcp",
        );
        let client = McpHttpClient::new();
        let err = client
            .list_tools(&insecure, Duration::from_secs(2))
            .await
            .unwrap_err();
        assert!(matches!(err, McpClientError::InsecureEndpoint(_)));

        let pages = Arc::new(AtomicUsize::new(0));
        let pages_c = Arc::clone(&pages);
        let (endpoint, stop) = spawn_mock_mcp_server(move |req| {
            let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            let method = parsed.get("method").and_then(Value::as_str).unwrap_or("");
            let id = parsed.get("id").and_then(Value::as_u64).unwrap_or(0);
            match method {
                "initialize" => MockHttpResponse::json(
                    json!({"jsonrpc": "2.0", "id": id, "result": {"protocolVersion": MCP_PROTOCOL_VERSION}})
                        .to_string(),
                ),
                "notifications/initialized" => MockHttpResponse::status(202, "Accepted", ""),
                "tools/list" => {
                    let n = pages_c.fetch_add(1, AtomicOrdering::SeqCst) + 1;
                    MockHttpResponse::json(
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "tools": [{"name": format!("tool-{n}")}],
                                "nextCursor": format!("cursor-{n}")
                            }
                        })
                        .to_string(),
                    )
                }
                _ => MockHttpResponse::status(400, "Bad Request", "unexpected"),
            }
        });

        let looping = McpServerConfig::new(
            "srv-loop",
            "Looping Server",
            McpTransport::HttpsRemote,
            endpoint,
        );
        let mut catalog = McpCatalog::new();
        catalog.register(looping.clone()).unwrap();

        let err = client
            .discover_tools(&looping, &mut catalog, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(
            err,
            McpClientError::PageLimitExceeded {
                max_pages: MAX_MCP_TOOLS_LIST_PAGES
            }
        );
        assert_eq!(pages.load(AtomicOrdering::SeqCst), MAX_MCP_TOOLS_LIST_PAGES);
        assert_eq!(catalog.state(&looping.id), Some(McpServerState::Error));
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    #[test]
    fn mcp_config_store_round_trips_atomically_and_defaults_missing_fields() {
        let dir =
            std::env::temp_dir().join(format!("promptlens-mcp-store-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut srv = McpServerConfig::new(
            "global:docs",
            "docs",
            McpTransport::HttpsRemote,
            "https://docs.example.com/mcp",
        );
        srv.headers.insert(
            "Authorization".to_owned(),
            "Bearer ${DOCS_TOKEN}".to_owned(),
        );
        srv.origin = McpServerOrigin::JsonImport("claude_desktop_config.json".to_owned());

        let mut store = McpConfigStore::default();
        store.global_servers.push(srv);
        assert!(store.set_workspace_server_disabled("proj-a", "project:proj-a:repo-fs", true));
        assert!(store.is_workspace_server_disabled("proj-a", "project:proj-a:repo-fs"));
        assert!(!store.is_workspace_server_disabled("proj-b", "project:proj-a:repo-fs"));

        store.save(&dir).unwrap();
        let loaded = McpConfigStore::load(&dir).unwrap();
        assert_eq!(loaded, store);

        // Forward-compatible: missing fields default cleanly.
        std::fs::write(dir.join(McpConfigStore::FILE), "{}").unwrap();
        let partial = McpConfigStore::load(&dir).unwrap();
        assert_eq!(partial, McpConfigStore::default());

        // Re-enabling cleans up empty project entry.
        let mut updated = loaded;
        assert!(updated.set_workspace_server_disabled("proj-a", "project:proj-a:repo-fs", false));
        assert!(updated.disabled_workspace_servers.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_config_store_rejects_hardcoded_secrets_without_writing() {
        let dir =
            std::env::temp_dir().join(format!("promptlens-mcp-store-sec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut srv = McpServerConfig::new(
            "global:leaky",
            "leaky",
            McpTransport::HttpsRemote,
            "https://api.example.com/mcp",
        );
        let fake_secret = concat!("sk-", "1234567890abcdefghijklmnop");
        srv.headers
            .insert("Authorization".to_owned(), format!("Bearer {fake_secret}"));

        let store = McpConfigStore {
            global_servers: vec![srv],
            disabled_workspace_servers: BTreeMap::new(),
        };

        let err = store.save(&dir).unwrap_err();
        assert!(matches!(
            err,
            StorageError::SecretDetected(SecretGuardTarget::McpServers)
        ));
        assert!(!dir.join(McpConfigStore::FILE).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_config_store_backs_up_corrupt_file_and_falls_back_to_empty() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-mcp-store-corrupt-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let path = dir.join(McpConfigStore::FILE);
        std::fs::write(&path, "{not valid json").unwrap();

        let (loaded, err) = McpConfigStore::load_with_backup(&dir);
        assert_eq!(loaded, McpConfigStore::default());
        assert!(matches!(err, Some(StorageError::Json(_))));

        let backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    n.starts_with("mcp-servers.json.") && n.ends_with(".corrupt.bak")
                })
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(
            std::fs::read_to_string(&backups[0]).unwrap(),
            "{not valid json"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn strip_jsonc_preserves_utf8_in_strings_and_resets_escape_after_non_ascii() {
        let input = r#"{
            // Comentário com acentos: Usuários/João
            "path": "C:\\Usuários\\João\\mcp.js",
            "escaped_non_ascii": "\á", // trailing comment must still be stripped
            "items": ["ação", "coração",],
        }"#;

        let stripped = strip_jsonc(input);
        assert!(stripped.contains(r#""C:\\Usuários\\João\\mcp.js""#));
        assert!(stripped.contains(r#""\á""#));
        assert!(!stripped.contains("trailing comment must still be stripped"));
        assert!(!stripped.contains("Comentário"));
        assert!(stripped.contains(r#"["ação", "coração"]"#));
    }

    #[test]
    fn mcp_catalog_imports_and_previews_utf8_paths_and_bearer_edge_cases() {
        let json = r#"{
            // Configuração local em português
            "mcpServers": {
                "local-pt": {
                    "command": "node",
                    "args": ["C:\\Usuários\\João\\mcp.js", "--root=C:\\Usuários\\João\\projetos"],
                    "env": {
                        "WORKSPACE_DIR": "C:\\Usuários\\João\\mcp.js",
                        "GITHUB_TOKEN": "${GITHUB_TOKEN}"
                    },
                },
                "remote-pt": {
                    "type": "http",
                    "url": "https://mcp.example.com/v1",
                    "headers": {
                        "Authorization": "bEaReR ${API_TOKEN}",
                        "X-Secondary-Auth": "bearer <token>",
                        "X-Path": "C:\\Usuários\\João\\mcp.js"
                    }
                }
            }
        }"#;

        let mut catalog = McpCatalog::new();
        let report = catalog.import_json(
            json,
            McpServerScope::Global,
            McpServerOrigin::JsonImport("claude_desktop_config.json".to_owned()),
        );

        assert!(
            report.warnings.is_empty(),
            "unexpected warnings: {:?}",
            report.warnings
        );
        assert_eq!(report.imported.len(), 2);

        let local = catalog.get("global:local-pt").unwrap();
        assert_eq!(
            local.args,
            vec![
                r"C:\Usuários\João\mcp.js",
                r"--root=C:\Usuários\João\projetos"
            ]
        );
        assert_eq!(
            local.env.get("WORKSPACE_DIR").map(String::as_str),
            Some(r"C:\Usuários\João\mcp.js")
        );

        let local_preview = local.redacted_detail_preview();
        assert!(local_preview.contains(r"C:\Usuários\João\mcp.js"));

        let remote = catalog.get("global:remote-pt").unwrap();
        let remote_preview = remote.redacted_detail_preview();
        assert!(remote_preview.contains("Bearer ${API_TOKEN}"));
        assert!(remote_preview.contains("Bearer <token>"));
        assert!(remote_preview.contains(r"C:\Usuários\João\mcp.js"));
    }

    #[test]
    fn bearer_helpers_handle_utf8_boundary_at_index_7_and_mixed_case_tokens() {
        // Byte index 7 lands inside the 2-byte UTF-8 sequence for 'á' (bytes 6..8).
        let pt_path = r"C:\Usuários\João\mcp.js";
        assert!(!pt_path.is_char_boundary(7));
        assert!(!value_has_literal_token(pt_path));
        assert!(!looks_like_hardcoded_secret("WORKSPACE_DIR", pt_path));
        assert_eq!(redact_preview_kv("WORKSPACE_DIR", pt_path), pt_path);

        // Empty trailing bearer value must not be treated as a literal token.
        assert!(!value_has_literal_token("Bearer "));
        assert!(!looks_like_hardcoded_secret("X-Mode", "Bearer "));
        assert_eq!(strip_bearer_prefix("Bearer "), Some(""));

        // Placeholders remain allowed regardless of bearer casing.
        assert!(!value_has_literal_token("bEaReR ${TOKEN}"));
        assert!(!looks_like_hardcoded_secret(
            "Authorization",
            "bEaReR ${TOKEN}"
        ));
        assert_eq!(
            redact_preview_kv("Authorization", "bEaReR ${TOKEN}"),
            "Bearer ${TOKEN}"
        );
        assert!(!value_has_literal_token("bearer <token>"));
        assert!(!looks_like_hardcoded_secret(
            "Authorization",
            "bearer <token>"
        ));
        assert_eq!(
            redact_preview_kv("Authorization", "bearer <token>"),
            "Bearer <token>"
        );

        // Mixed-case literal bearer tokens are rejected and redacted.
        assert!(value_has_literal_token("bEaReR secret-token-123"));
        assert!(looks_like_hardcoded_secret(
            "X-Header",
            "bEaReR secret-token-123"
        ));
        assert_eq!(
            redact_preview_kv("Authorization", "bEaReR secret-token-123"),
            "Bearer [redacted]"
        );
    }

    async fn read_http_request_raw(stream: &mut tokio::net::TcpStream) -> (String, String) {
        use tokio::io::AsyncReadExt;

        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let mut header_end = None;
        let mut content_len = 0usize;

        while let Ok(n) = stream.read(&mut tmp).await {
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if header_end.is_none()
                && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
            {
                let end = pos + 4;
                header_end = Some(end);
                let head = String::from_utf8_lossy(&buf[..end]);
                for line in head.lines() {
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_len = v.trim().parse().unwrap_or(0);
                    }
                }
            }
            if let Some(end) = header_end
                && buf.len() >= end + content_len
            {
                break;
            }
        }

        let end = header_end.unwrap_or(buf.len());
        let headers = String::from_utf8_lossy(&buf[..end]).into_owned();
        let body = String::from_utf8_lossy(&buf[end..]).into_owned();
        (headers, body)
    }

    #[tokio::test]
    async fn mcp_http_client_propagates_custom_headers_and_preserves_precedence() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let recorded = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let recorded_srv = Arc::clone(&recorded);

        let server_task = tokio::spawn(async move {
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (headers, body) = read_http_request_raw(&mut stream).await;
                recorded_srv
                    .lock()
                    .unwrap()
                    .push((headers.clone(), body.clone()));

                let resp = if headers.starts_with("DELETE ") {
                    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                } else if body.contains("\"initialize\"") {
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let id = parsed["id"].as_u64().unwrap_or(1);
                    let resp_body = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "protocolVersion": MCP_PROTOCOL_VERSION, "capabilities": {} }
                    })
                    .to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: sess-42\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    )
                } else if body.contains("\"notifications/initialized\"") {
                    "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned()
                } else {
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let id = parsed["id"].as_u64().unwrap_or(2);
                    let resp_body = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "tools": [] }
                    })
                    .to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    )
                };
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let mut cfg = McpServerConfig::new(
            "srv-headers",
            "Headers Test",
            McpTransport::HttpsRemote,
            format!("http://{addr}/mcp"),
        );
        cfg.headers
            .insert("X-Tenant".to_owned(), "acme-corp".to_owned());
        cfg.headers
            .insert("Accept".to_owned(), "text/plain".to_owned());
        cfg.headers
            .insert("Mcp-Session-Id".to_owned(), "forged-session".to_owned());
        cfg.headers.insert(
            "Authorization".to_owned(),
            "Bearer config-fallback".to_owned(),
        );

        let client = McpHttpClient::new();
        client
            .set_credential(&cfg.id, "explicit-secret-token")
            .unwrap();

        let tools = client
            .list_tools(&cfg, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(tools.is_empty());
        client.disconnect(&cfg.id).await;
        let _ = server_task.await;

        let reqs = recorded.lock().unwrap();
        assert_eq!(reqs.len(), 4);
        for (hdrs, _) in reqs.iter() {
            let lower = hdrs.to_ascii_lowercase();
            assert!(
                lower.contains("x-tenant: acme-corp"),
                "missing custom header in: {hdrs}"
            );
            assert!(
                lower.contains("authorization: bearer explicit-secret-token"),
                "explicit credential must win in: {hdrs}"
            );
            assert!(
                !lower.contains("forged-session"),
                "protocol session header must not be overwritten in: {hdrs}"
            );
            assert!(
                !lower.contains("accept: text/plain"),
                "protocol accept header must not be overwritten in: {hdrs}"
            );
        }
        assert!(reqs[3].0.starts_with("DELETE "));
        assert!(
            reqs[3]
                .0
                .to_ascii_lowercase()
                .contains("mcp-session-id: sess-42")
        );
    }

    #[tokio::test]
    async fn mcp_http_client_sse_handles_split_multibyte_utf8_chunks() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server_task = tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (_, body) = read_http_request_raw(&mut stream).await;
                if body.contains("\"initialize\"") {
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let id = parsed["id"].as_u64().unwrap_or(1);
                    let resp_body = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "protocolVersion": MCP_PROTOCOL_VERSION, "capabilities": {} }
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                } else if body.contains("\"notifications/initialized\"") {
                    let _ = stream
                        .write_all(
                            b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        )
                        .await;
                } else {
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let id = parsed["id"].as_u64().unwrap_or(2);
                    let payload = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "tools": [{
                                "name": "buscar_ação",
                                "description": "Descrição com emoji 🚀 e acentuação"
                            }]
                        }
                    })
                    .to_string();
                    let sse = format!("data: {payload}\n\n");
                    let bytes = sse.as_bytes();
                    // Split right inside the 4-byte UTF-8 sequence of '🚀'.
                    let emoji_pos = sse.find('🚀').unwrap();
                    let split_at = emoji_pos + 2;
                    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(head.as_bytes()).await;
                    let part1 = &bytes[..split_at];
                    let part2 = &bytes[split_at..];
                    let _ = stream
                        .write_all(format!("{:x}\r\n", part1.len()).as_bytes())
                        .await;
                    let _ = stream.write_all(part1).await;
                    let _ = stream.write_all(b"\r\n").await;
                    let _ = stream.flush().await;
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    let _ = stream
                        .write_all(format!("{:x}\r\n", part2.len()).as_bytes())
                        .await;
                    let _ = stream.write_all(part2).await;
                    let _ = stream.write_all(b"\r\n0\r\n\r\n").await;
                }
            }
        });

        let cfg = McpServerConfig::new(
            "srv-sse-utf8",
            "SSE UTF-8",
            McpTransport::HttpsRemote,
            format!("http://{addr}/mcp"),
        );
        let client = McpHttpClient::new();
        let tools = client
            .list_tools(&cfg, Duration::from_secs(5))
            .await
            .unwrap();
        let _ = server_task.await;

        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "buscar_ação");
        assert_eq!(tools[0].description, "Descrição com emoji 🚀 e acentuação");
    }

    #[tokio::test]
    async fn mcp_http_client_sse_rejects_oversized_unterminated_stream() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server_task = tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let _ = read_http_request_raw(&mut stream).await;
            let head =
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(head.as_bytes()).await;
            let chunk = vec![b'a'; 64 * 1024];
            let count = (MAX_MCP_SSE_BUFFER_BYTES / chunk.len()) + 2;
            for _ in 0..count {
                if stream.write_all(&chunk).await.is_err() {
                    break;
                }
            }
        });

        let cfg = McpServerConfig::new(
            "srv-sse-big",
            "SSE Big",
            McpTransport::HttpsRemote,
            format!("http://{addr}/mcp"),
        );
        let client = McpHttpClient::new();
        let err = client
            .initialize(&cfg, Duration::from_secs(5))
            .await
            .unwrap_err();
        let _ = server_task.await;

        assert!(
            matches!(err, McpClientError::Protocol(ref msg) if msg.contains("SSE buffer exceeded limit")),
            "expected SSE buffer limit error, got {err:?}"
        );
    }

    #[tokio::test]
    async fn mcp_http_client_cleans_up_active_cancels_when_future_is_dropped() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server_task = tokio::spawn(async move {
            if let Ok((_stream, _)) = listener.accept().await {
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        });

        let cfg = McpServerConfig::new(
            "srv-drop",
            "Drop Test",
            McpTransport::HttpsRemote,
            format!("http://{addr}/mcp"),
        );
        let client = McpHttpClient::new();

        // Drop the in-flight initialize future before its internal timeout expires.
        let timed_out = tokio::time::timeout(
            Duration::from_millis(50),
            client.initialize(&cfg, Duration::from_secs(10)),
        )
        .await;
        assert!(timed_out.is_err());

        let remaining = client
            .active_cancels
            .lock()
            .unwrap()
            .get(&cfg.id)
            .map(Vec::len)
            .unwrap_or(0);
        assert_eq!(remaining, 0, "dropped future must clean up active_cancels");
        server_task.abort();
    }

    #[tokio::test]
    async fn mcp_http_client_serializes_concurrent_initialize() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let init_count = Arc::new(AtomicU64::new(0));
        let init_count_srv = Arc::clone(&init_count);

        let server_task = tokio::spawn(async move {
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let init_counter = Arc::clone(&init_count_srv);
                tokio::spawn(async move {
                    let (_, body) = read_http_request_raw(&mut stream).await;
                    let resp = if body.contains("\"initialize\"") {
                        init_counter.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(60)).await;
                        let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                        let id = parsed["id"].as_u64().unwrap_or(1);
                        let resp_body = json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": { "protocolVersion": MCP_PROTOCOL_VERSION, "capabilities": {} }
                        })
                        .to_string();
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: sess-conc\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp_body.len(),
                            resp_body
                        )
                    } else if body.contains("\"notifications/initialized\"") {
                        "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_owned()
                    } else {
                        let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                        let id = parsed["id"].as_u64().unwrap_or(2);
                        let resp_body = json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": { "tools": [{ "name": "ping", "description": "ok" }] }
                        })
                        .to_string();
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp_body.len(),
                            resp_body
                        )
                    };
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let cfg = McpServerConfig::new(
            "srv-conc",
            "Concurrent Init",
            McpTransport::HttpsRemote,
            format!("http://{addr}/mcp"),
        );
        let client = Arc::new(McpHttpClient::new());
        let (r1, r2) = tokio::join!(
            client.list_tools(&cfg, Duration::from_secs(5)),
            client.list_tools(&cfg, Duration::from_secs(5)),
        );
        assert_eq!(r1.unwrap().len(), 1);
        assert_eq!(r2.unwrap().len(), 1);
        assert_eq!(
            init_count.load(Ordering::SeqCst),
            1,
            "concurrent callers must share a single initialize handshake"
        );
        let _ = server_task.await;
    }

    #[tokio::test]
    async fn mcp_http_client_sse_preserves_split_multibyte_utf8_across_chunks() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server_task = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (_headers, body) = read_http_request_raw(&mut stream).await;
                if body.contains("\"initialize\"") {
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let id = parsed["id"].as_u64().unwrap_or(1);
                    let payload = format!(
                        "data: {{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"note\":\"olá 🚀\"}}}}\r\n\r\n"
                    );
                    let raw = payload.as_bytes();
                    // Split right inside the 4-byte UTF-8 sequence of '🚀'
                    let rocket_pos = payload.find('🚀').unwrap();
                    let split_at = rocket_pos + 2;
                    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nMcp-Session-Id: sess-utf8\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&raw[..split_at]).await;
                    let _ = stream.flush().await;
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    let _ = stream.write_all(&raw[split_at..]).await;
                    let _ = stream.flush().await;
                } else {
                    let _ = stream
                        .write_all(
                            b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        )
                        .await;
                }
            }
        });

        let cfg = McpServerConfig::new(
            "srv-utf8",
            "UTF8 SSE",
            McpTransport::HttpsRemote,
            format!("http://{addr}/mcp"),
        );
        let client = McpHttpClient::new();
        let result = client
            .send_json_rpc_request(&cfg, "initialize", json!({}), Duration::from_secs(5), true)
            .await
            .expect("split UTF-8 SSE should decode cleanly");
        assert_eq!(result["result"]["note"], "olá 🚀");
        server_task.abort();
    }

    #[tokio::test]
    async fn mcp_http_client_rejects_oversized_json_response() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server_task = tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let _ = read_http_request_raw(&mut stream).await;
            let oversized_len = MAX_MCP_BODY_BYTES + 64;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {oversized_len}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.flush().await;
        });

        let cfg = McpServerConfig::new(
            "srv-json-big",
            "JSON Big",
            McpTransport::HttpsRemote,
            format!("http://{addr}/mcp"),
        );
        let client = McpHttpClient::new();
        let err = client
            .initialize(&cfg, Duration::from_secs(5))
            .await
            .unwrap_err();
        let _ = server_task.await;

        assert!(
            matches!(err, McpClientError::Protocol(ref msg) if msg.contains("JSON-RPC response exceeded limit")),
            "expected oversized JSON protocol error, got {err:?}"
        );
    }

    #[tokio::test]
    async fn mcp_http_client_sse_rejects_oversized_event_payload() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server_task = tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let _ = read_http_request_raw(&mut stream).await;
            let head =
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(head.as_bytes()).await;
            // Send multiple 64 KiB `data:` lines without a blank line until exceeding 4 MiB
            let line = format!("data: {}\n", "x".repeat(64 * 1024));
            let count = (MAX_MCP_BODY_BYTES / (64 * 1024)) + 2;
            for _ in 0..count {
                if stream.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
            }
        });

        let cfg = McpServerConfig::new(
            "srv-sse-event-big",
            "SSE Event Big",
            McpTransport::HttpsRemote,
            format!("http://{addr}/mcp"),
        );
        let client = McpHttpClient::new();
        let err = client
            .initialize(&cfg, Duration::from_secs(5))
            .await
            .unwrap_err();
        let _ = server_task.await;

        assert!(
            matches!(err, McpClientError::Protocol(ref msg) if msg.contains("SSE event payload exceeded limit")),
            "expected SSE event payload limit error, got {err:?}"
        );
    }

    #[tokio::test]
    async fn mcp_http_client_reinitializes_when_endpoint_url_changes() {
        use std::sync::atomic::AtomicUsize;
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let init_count = Arc::new(AtomicUsize::new(0));
        let init_count_srv = Arc::clone(&init_count);

        let server_task = tokio::spawn(async move {
            for _ in 0..6 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (_headers, body) = read_http_request_raw(&mut stream).await;
                let resp = if body.contains("\"initialize\"") {
                    let n = init_count_srv.fetch_add(1, Ordering::SeqCst) + 1;
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let id = parsed["id"].as_u64().unwrap_or(1);
                    let resp_body = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "protocolVersion": MCP_PROTOCOL_VERSION }
                    })
                    .to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: sess-{n}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    )
                } else if body.contains("\"notifications/initialized\"") {
                    "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned()
                } else {
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let id = parsed["id"].as_u64().unwrap_or(2);
                    let resp_body = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "tools": [{ "name": "ping", "description": "ok" }] }
                    })
                    .to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    )
                };
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let cfg_v1 = McpServerConfig::new(
            "srv-reinit",
            "Reinit Server",
            McpTransport::HttpsRemote,
            format!("http://{addr}/v1"),
        );
        let cfg_v2 = McpServerConfig::new(
            "srv-reinit",
            "Reinit Server",
            McpTransport::HttpsRemote,
            format!("http://{addr}/v2"),
        );
        let client = McpHttpClient::new();
        let tools_1 = client
            .list_tools(&cfg_v1, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(tools_1.len(), 1);
        assert_eq!(client.session_id("srv-reinit").as_deref(), Some("sess-1"));

        let tools_2 = client
            .list_tools(&cfg_v2, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(tools_2.len(), 1);
        assert_eq!(client.session_id("srv-reinit").as_deref(), Some("sess-2"));
        assert_eq!(
            init_count.load(Ordering::SeqCst),
            2,
            "changing endpoint URL for the same server ID must re-initialize the session"
        );
        let _ = server_task.await;
    }

    fn python_executable() -> &'static str {
        for candidate in ["python3", "python"] {
            if std::process::Command::new(candidate)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
            {
                return candidate;
            }
        }
        panic!("python3 or python is required to run stdio MCP integration tests");
    }

    fn make_python_stdio_server(id: &str, script: &str) -> McpServerConfig {
        let mut cfg = McpServerConfig::new(
            id,
            format!("Stdio {id}"),
            McpTransport::LocalRestricted,
            python_executable(),
        );
        cfg.args = vec!["-u".to_owned(), "-c".to_owned(), script.to_owned()];
        cfg
    }

    const MOCK_STATEFUL_STDIO_MCP_PY: &str = r#"
import json, os, sys, time

initialized = False
counter = 0

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}

    if method == "initialize":
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": params.get("protocolVersion", "2025-03-26"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "mock-stdio", "version": "1.0"}
            }
        }
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
    elif method == "notifications/initialized":
        initialized = True
    elif method == "tools/list":
        if not initialized:
            resp = {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32002, "message": "not initialized"}}
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
            continue
        # Emit an unsolicited server notification before replying to verify reader ignores it.
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/message", "params": {"info": "ok"}}) + "\n")
        cursor = params.get("cursor")
        if cursor is None:
            resp = {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "tools": [
                        {"name": "increment", "description": "Increment counter", "annotations": {"readOnlyHint": False}}
                    ],
                    "nextCursor": "page-2"
                }
            }
        else:
            resp = {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "tools": [
                        {"name": "read_env", "description": "Read env vars", "annotations": {"readOnlyHint": True}},
                        {"name": "slow", "description": "Sleep briefly", "annotations": {"readOnlyHint": True}},
                        {"name": "crash", "description": "Exit unexpectedly", "annotations": {"readOnlyHint": True}}
                    ]
                }
            }
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
    elif method == "tools/call":
        name = params.get("name")
        args = params.get("arguments") or {}
        if name == "increment":
            counter += 1
            resp = {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"count": counter, "pid": os.getpid()}
            }
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
        elif name == "read_env":
            keys = args.get("keys") or []
            resp = {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {k: os.environ.get(k, "") for k in keys}
            }
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
        elif name == "slow":
            time.sleep(float(args.get("secs", 2.0)))
            resp = {"jsonrpc": "2.0", "id": req_id, "result": {"ok": True}}
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
        elif name == "crash":
            detail = args.get("detail", "")
            sys.stderr.write(f"fatal crash detail {detail}\n")
            sys.stderr.flush()
            sys.exit(2)
"#;

    #[tokio::test]
    async fn mcp_stdio_handshake_paginated_list_persistent_calls_and_gating() {
        let server = make_python_stdio_server("stdio-stateful", MOCK_STATEFUL_STDIO_MCP_PY);
        let mut catalog = McpCatalog::new();
        catalog.register(server.clone()).unwrap();

        let client = McpClient::new();
        let tools = client
            .discover_tools(&server, &mut catalog, Duration::from_secs(5))
            .await
            .unwrap();

        assert_eq!(catalog.state(&server.id), Some(McpServerState::Connected));
        assert_eq!(tools.len(), 4);
        assert_eq!(tools[0].name, "increment");
        assert!(tools[0].is_write_operation);
        assert_eq!(tools[1].name, "read_env");
        assert!(!tools[1].is_write_operation);
        assert!(client.has_active_stdio_session(&server.id));
        let pid_after_list = client.stdio_session_pid(&server.id).unwrap();

        // Repeated tools/list reuses the live process.
        let tools_again = client
            .list_tools(&server, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(tools_again.len(), 4);
        assert_eq!(client.stdio_session_pid(&server.id), Some(pid_after_list));

        // McpGate denies without permission.
        let mut gate = McpGate::new();
        let denied = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "increment",
                json!({}),
                Duration::from_secs(5),
            )
            .await
            .unwrap_err();
        assert!(matches!(denied, McpClientError::PermissionDenied { .. }));
        assert_eq!(gate.denied_count(), 1);

        // AllowOnce permits exactly one call and reuses the persistent child process.
        let key = McpPermissionKey::new(&server.id, "increment", "proj-1");
        gate.set_permission(key.clone(), McpPermission::AllowOnce);
        let res1 = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "increment",
                json!({}),
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        assert_eq!(res1["count"], json!(1));
        assert_eq!(res1["pid"].as_u64(), Some(u64::from(pid_after_list)));

        // Second call is denied after AllowOnce is consumed.
        let denied_again = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "increment",
                json!({}),
                Duration::from_secs(5),
            )
            .await
            .unwrap_err();
        assert!(matches!(
            denied_again,
            McpClientError::PermissionDenied { .. }
        ));

        // AllowSession permits repeated stateful calls on the same process.
        gate.set_permission(key, McpPermission::AllowSession);
        let res2 = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "increment",
                json!({}),
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        assert_eq!(res2["count"], json!(2));
        assert_eq!(res2["pid"].as_u64(), Some(u64::from(pid_after_list)));

        // revoke_server revokes permissions and tears down the child process.
        client.revoke_server(&server.id, &mut gate).await;
        assert!(!client.has_active_stdio_session(&server.id));
        #[cfg(unix)]
        assert!(!stdio_process_group_alive(pid_after_list).await);
    }

    #[tokio::test]
    async fn mcp_stdio_env_and_env_file_precedence() {
        let dir = tempfile::tempdir().unwrap();
        let env_path = dir.path().join(".env.mcp");
        std::fs::write(
            &env_path,
            "# comment\nFROM_FILE=\"hello world\"\nexport OVERRIDE_ME='from_file'\n",
        )
        .unwrap();

        let mut server = make_python_stdio_server("stdio-env", MOCK_STATEFUL_STDIO_MCP_PY);
        server.env_file = Some(env_path.to_string_lossy().into_owned());
        server
            .env
            .insert("OVERRIDE_ME".to_owned(), "from_env".to_owned());
        server.env.insert("DIRECT".to_owned(), "yes".to_owned());

        let client = McpClient::new();
        let mut gate = McpGate::new();
        gate.set_permission(
            McpPermissionKey::new(&server.id, "read_env", "proj-env"),
            McpPermission::AllowSession,
        );

        let res = client
            .call_tool(
                &server,
                &mut gate,
                "proj-env",
                "read_env",
                json!({ "keys": ["FROM_FILE", "OVERRIDE_ME", "DIRECT"] }),
                Duration::from_secs(5),
            )
            .await
            .unwrap();

        assert_eq!(res["FROM_FILE"], json!("hello world"));
        assert_eq!(res["OVERRIDE_ME"], json!("from_env"));
        assert_eq!(res["DIRECT"], json!("yes"));

        client.disconnect(&server.id).await;
    }

    #[tokio::test]
    async fn mcp_stdio_startup_failure_crash_redacted_stderr_and_reconnect() {
        // 1. Missing binary transitions catalog to Error.
        let missing = McpServerConfig::new(
            "stdio-missing",
            "Missing Bin",
            McpTransport::LocalRestricted,
            "promptlens_definitely_nonexistent_mcp_binary_xyz",
        );
        let mut catalog = McpCatalog::new();
        catalog.register(missing.clone()).unwrap();
        let client = McpClient::new();
        let err = client
            .discover_tools(&missing, &mut catalog, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(matches!(err, McpClientError::Transport(_)));
        assert_eq!(catalog.state(&missing.id), Some(McpServerState::Error));

        // 2. Mid-session crash captures redacted stderr and allows clean Reconnect.
        let server = make_python_stdio_server("stdio-crash", MOCK_STATEFUL_STDIO_MCP_PY);
        catalog.register(server.clone()).unwrap();
        let tools = client
            .discover_tools(&server, &mut catalog, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(tools.len(), 4);
        let first_pid = client.stdio_session_pid(&server.id).unwrap();

        let mut gate = McpGate::new();
        gate.set_permission(
            McpPermissionKey::new(&server.id, "crash", "proj-crash"),
            McpPermission::AllowSession,
        );
        let fake_secret = concat!("ghp_", "0123456789abcdef0123456789abcdef0123");
        let crash_err = client
            .call_tool(
                &server,
                &mut gate,
                "proj-crash",
                "crash",
                json!({ "detail": fake_secret }),
                Duration::from_secs(5),
            )
            .await
            .unwrap_err();
        let msg = crash_err.to_string();
        assert!(
            matches!(crash_err, McpClientError::Transport(_)),
            "expected Transport error on crash, got {crash_err:?}"
        );
        assert!(
            msg.contains("fatal crash"),
            "expected stderr diagnostic in error message, got: {msg}"
        );
        assert!(
            !msg.contains(fake_secret),
            "secret must be redacted from stderr diagnostics: {msg}"
        );

        // Reconnect spawns a fresh child process and succeeds.
        let tools_reconnected = client
            .discover_tools(&server, &mut catalog, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(tools_reconnected.len(), 4);
        assert_eq!(catalog.state(&server.id), Some(McpServerState::Connected));
        let second_pid = client.stdio_session_pid(&server.id).unwrap();
        assert_ne!(first_pid, second_pid);

        client.disconnect(&server.id).await;
    }

    #[tokio::test]
    async fn mcp_stdio_invalid_json_rpc_line_returns_protocol_error() {
        let bad_script = r#"
import sys
sys.stdin.readline()
sys.stdout.write("not valid json at all\n")
sys.stdout.flush()
"#;
        let server = make_python_stdio_server("stdio-bad-json", bad_script);
        let client = McpClient::new();
        let err = client
            .list_tools(&server, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(
            matches!(err, McpClientError::Protocol(ref m) if m.contains("invalid JSON-RPC line")),
            "expected Protocol error, got {err:?}"
        );
        assert!(!client.has_active_stdio_session(&server.id));
    }

    #[tokio::test]
    async fn mcp_stdio_timeout_and_cancellation() {
        let server = make_python_stdio_server("stdio-slow", MOCK_STATEFUL_STDIO_MCP_PY);
        let client = Arc::new(McpClient::new());
        client
            .initialize(&server, Duration::from_secs(5))
            .await
            .unwrap();

        let mut gate = McpGate::new();
        gate.set_permission(
            McpPermissionKey::new(&server.id, "slow", "proj-slow"),
            McpPermission::AllowSession,
        );

        // 1. Timeout.
        let timeout_err = client
            .call_tool(
                &server,
                &mut gate,
                "proj-slow",
                "slow",
                json!({ "secs": 3.0 }),
                Duration::from_millis(150),
            )
            .await
            .unwrap_err();
        assert_eq!(timeout_err, McpClientError::Timeout);

        // 2. Cancellation via cancel_server_calls.
        let cancel_client = Arc::clone(&client);
        let server_id = server.id.clone();
        let cancel_task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            cancel_client.cancel_server_calls(&server_id);
        });
        let cancel_err = client
            .call_tool(
                &server,
                &mut gate,
                "proj-slow",
                "slow",
                json!({ "secs": 5.0 }),
                Duration::from_secs(5),
            )
            .await
            .unwrap_err();
        let _ = cancel_task.await;
        assert_eq!(cancel_err, McpClientError::Cancelled);

        client.disconnect(&server.id).await;
    }

    #[tokio::test]
    async fn mcp_unified_client_dispatches_http_and_stdio_and_disconnects_all() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (headers, body) = read_http_request_raw(&mut stream).await;
                let resp = if headers.starts_with("DELETE ") {
                    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                } else if body.contains("\"initialize\"") {
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let id = parsed["id"].as_u64().unwrap_or(1);
                    let resp_body = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "protocolVersion": MCP_PROTOCOL_VERSION }
                    })
                    .to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: unified-http\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    )
                } else if body.contains("\"notifications/initialized\"") {
                    "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned()
                } else {
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let id = parsed["id"].as_u64().unwrap_or(2);
                    let resp_body = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "tools": [{ "name": "remote_ping", "description": "Remote ping" }] }
                    })
                    .to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    )
                };
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let http_srv = McpServerConfig::new(
            "srv-http",
            "HTTP Server",
            McpTransport::HttpsRemote,
            format!("http://{addr}/mcp"),
        );
        let stdio_srv = make_python_stdio_server("srv-stdio", MOCK_STATEFUL_STDIO_MCP_PY);

        let client = McpClient::new();
        let http_tools = client
            .list_tools(&http_srv, Duration::from_secs(5))
            .await
            .unwrap();
        let stdio_tools = client
            .list_tools(&stdio_srv, Duration::from_secs(5))
            .await
            .unwrap();

        assert_eq!(http_tools.len(), 1);
        assert_eq!(http_tools[0].name, "remote_ping");
        assert_eq!(
            client.session_id("srv-http").as_deref(),
            Some("unified-http")
        );
        assert_eq!(stdio_tools.len(), 4);
        assert!(client.has_active_stdio_session("srv-stdio"));
        let stdio_pid = client.stdio_session_pid("srv-stdio").unwrap();
        assert!(stdio_pid > 0);

        client.disconnect_all().await;
        assert!(client.session_id("srv-http").is_none());
        assert!(!client.has_active_stdio_session("srv-stdio"));
        #[cfg(unix)]
        assert!(!stdio_process_group_alive(stdio_pid).await);

        let _ = server_task.await;
    }

    async fn wait_for_pid_file(path: &std::path::Path) -> u32 {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(content) = std::fs::read_to_string(path)
                && let Ok(pid) = content.trim().parse::<u32>()
            {
                return pid;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for child PID file at {}",
                path.display()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn run_stdio_concurrent_disconnect_test(use_disconnect_all: bool) {
        let dir = tempfile::tempdir().unwrap();
        let pid_path = dir.path().join("child.pid");
        let script = r#"
import json, os, sys, time
pid_file = os.environ["PID_FILE"]
with open(pid_file, "w", encoding="utf-8") as f:
    f.write(str(os.getpid()))
    f.flush()
line = sys.stdin.readline()
time.sleep(2.0)
if line:
    req = json.loads(line)
    resp = {"jsonrpc": "2.0", "id": req.get("id"), "result": {"protocolVersion": "2025-03-26"}}
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
time.sleep(2.0)
"#;
        let mut server = make_python_stdio_server("stdio-race-init", script);
        server.env.insert(
            "PID_FILE".to_owned(),
            pid_path.to_string_lossy().into_owned(),
        );

        let client = Arc::new(McpStdioClient::new());
        let init_client = Arc::clone(&client);
        let init_server = server.clone();
        let init_task = tokio::spawn(async move {
            init_client
                .initialize(&init_server, Duration::from_secs(5))
                .await
        });

        let child_pid = wait_for_pid_file(&pid_path).await;
        assert!(child_pid > 0);
        if use_disconnect_all {
            client.disconnect_all().await;
        } else {
            client.disconnect(&server.id).await;
        }

        let init_err = init_task.await.unwrap().unwrap_err();
        assert_eq!(init_err, McpClientError::Cancelled);
        assert!(!client.has_active_session(&server.id));
        assert!(client.session_pid(&server.id).is_none());
        #[cfg(unix)]
        assert!(!stdio_process_group_alive(child_pid).await);
    }

    #[tokio::test]
    async fn mcp_stdio_concurrent_disconnect_during_initialize_does_not_leak_session() {
        run_stdio_concurrent_disconnect_test(false).await;
    }

    #[tokio::test]
    async fn mcp_stdio_concurrent_disconnect_all_during_initialize_does_not_leak_session() {
        run_stdio_concurrent_disconnect_test(true).await;
    }

    async fn run_http_concurrent_disconnect_test(use_disconnect_all: bool) {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (notif_started_tx, notif_started_rx) = tokio::sync::oneshot::channel::<()>();
        let delete_received = Arc::new(AtomicBool::new(false));
        let delete_flag = Arc::clone(&delete_received);

        let server_task = tokio::spawn(async move {
            let mut notif_started_tx = Some(notif_started_tx);
            let mut saw_delete = false;
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (headers, body) = read_http_request_raw(&mut stream).await;
                if headers.starts_with("DELETE ") {
                    if headers
                        .to_ascii_lowercase()
                        .contains("mcp-session-id: sess-race")
                    {
                        delete_flag.store(true, Ordering::Release);
                        saw_delete = true;
                    }
                    let _ = stream
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        )
                        .await;
                    if saw_delete {
                        break;
                    }
                } else if body.contains("\"initialize\"") {
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let id = parsed["id"].as_u64().unwrap_or(1);
                    let resp_body = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "protocolVersion": MCP_PROTOCOL_VERSION }
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: sess-race\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                } else if body.contains("\"notifications/initialized\"") {
                    if let Some(tx) = notif_started_tx.take() {
                        let _ = tx.send(());
                    }
                    // Hold this request open briefly so disconnect races with the handshake.
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        let _ = stream
                            .write_all(
                                b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            )
                            .await;
                    });
                }
            }
        });

        let server = McpServerConfig::new(
            "http-race-init",
            "HTTP Race",
            McpTransport::HttpsRemote,
            format!("http://{addr}/mcp"),
        );

        let client = Arc::new(McpHttpClient::new());
        let init_client = Arc::clone(&client);
        let init_server = server.clone();
        let init_task = tokio::spawn(async move {
            init_client
                .initialize(&init_server, Duration::from_secs(5))
                .await
        });

        notif_started_rx.await.unwrap();
        if use_disconnect_all {
            client.disconnect_all().await;
        } else {
            client.disconnect(&server.id).await;
        }

        let init_err = init_task.await.unwrap().unwrap_err();
        assert_eq!(init_err, McpClientError::Cancelled);
        assert!(client.session_id(&server.id).is_none());
        assert!(!client.is_initialized(&server.id, &server.endpoint));
        assert!(
            delete_received.load(Ordering::Acquire),
            "expected best-effort HTTP DELETE for captured session ID"
        );

        let _ = tokio::time::timeout(Duration::from_secs(2), server_task).await;
    }

    #[tokio::test]
    async fn mcp_http_concurrent_disconnect_during_initialize_does_not_resurrect_session() {
        run_http_concurrent_disconnect_test(false).await;
    }

    #[tokio::test]
    async fn mcp_http_concurrent_disconnect_all_during_initialize_does_not_resurrect_session() {
        run_http_concurrent_disconnect_test(true).await;
    }

    #[tokio::test]
    async fn mcp_stdio_mid_write_timeout_and_cancellation_evicts_session_before_next_call() {
        let script = r#"
import json, os, sys, time
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    req = json.loads(line)
    method = req.get("method")
    req_id = req.get("id")
    if method == "initialize":
        resp = {"jsonrpc": "2.0", "id": req_id, "result": {"protocolVersion": "2025-03-26"}}
        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()
    elif method == "notifications/initialized":
        pass
    elif method == "tools/call":
        name = (req.get("params") or {}).get("name")
        if name == "stall_stdin":
            resp = {"jsonrpc": "2.0", "id": req_id, "result": {"stalling": True, "pid": os.getpid()}}
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
            # Stop reading stdin so the next large write blocks in write_stdio_line.
            time.sleep(10.0)
            break
        else:
            resp = {"jsonrpc": "2.0", "id": req_id, "result": {"ok": True, "pid": os.getpid()}}
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
"#;
        let server = make_python_stdio_server("stdio-write-evict", script);
        let client = Arc::new(McpStdioClient::new());
        let mut gate = McpGate::new();
        gate.set_permission(
            McpPermissionKey::new(&server.id, "stall_stdin", "proj-1"),
            McpPermission::AllowSession,
        );
        gate.set_permission(
            McpPermissionKey::new(&server.id, "ping", "proj-1"),
            McpPermission::AllowSession,
        );

        let large_blob = "x".repeat(512 * 1024);

        // 1. Mid-write timeout evicts and shuts down the stalled session.
        let stall_res = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "stall_stdin",
                json!({}),
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        let first_pid = stall_res["pid"].as_u64().unwrap() as u32;
        assert_eq!(client.session_pid(&server.id), Some(first_pid));

        let timeout_err = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "ping",
                json!({ "blob": large_blob }),
                Duration::from_millis(150),
            )
            .await
            .unwrap_err();
        assert_eq!(timeout_err, McpClientError::Timeout);
        assert!(!client.has_active_session(&server.id));
        #[cfg(unix)]
        assert!(!stdio_process_group_alive(first_pid).await);

        // Next call spawns a fresh process and succeeds cleanly without partial-frame corruption.
        let recovered = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "ping",
                json!({}),
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        assert_eq!(recovered["ok"], json!(true));
        let second_pid = recovered["pid"].as_u64().unwrap() as u32;
        assert_ne!(first_pid, second_pid);

        // 2. Mid-write cancellation evicts and shuts down the stalled session.
        let _ = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "stall_stdin",
                json!({}),
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        assert_eq!(client.session_pid(&server.id), Some(second_pid));

        let cancel_client = Arc::clone(&client);
        let cancel_id = server.id.clone();
        let cancel_task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            cancel_client.cancel_server_calls(&cancel_id);
        });
        let cancel_err = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "ping",
                json!({ "blob": large_blob }),
                Duration::from_secs(5),
            )
            .await
            .unwrap_err();
        let _ = cancel_task.await;
        assert_eq!(cancel_err, McpClientError::Cancelled);
        assert!(!client.has_active_session(&server.id));
        #[cfg(unix)]
        assert!(!stdio_process_group_alive(second_pid).await);

        // Next call spawns a third fresh process and succeeds cleanly.
        let recovered_again = client
            .call_tool(
                &server,
                &mut gate,
                "proj-1",
                "ping",
                json!({}),
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        assert_eq!(recovered_again["ok"], json!(true));
        let third_pid = recovered_again["pid"].as_u64().unwrap() as u32;
        assert_ne!(second_pid, third_pid);

        client.disconnect(&server.id).await;
    }
}
