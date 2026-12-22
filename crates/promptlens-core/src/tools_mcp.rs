use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::path::Path;

use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::context::secrets::redact_secrets;
use crate::storage::{
    SecretGuardTarget, StorageError, backup_corrupt_file, read_json_optional, write_json_atomic,
};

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

/// Errors returned by [`McpCatalog`] validation and registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpCatalogError {
    EmptyField(&'static str),
    InsecureEndpoint(String),
    HardcodedSecret(&'static str),
    DuplicateServer(String),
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

/// Catalog of validated MCP server configurations.
#[derive(Debug, Default, Clone)]
pub struct McpCatalog {
    servers: HashMap<String, McpServerConfig>,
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

        self.servers.insert(config.id.clone(), config);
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

    /// Removes a server from the catalog.
    pub fn remove(&mut self, id: &str) -> Option<McpServerConfig> {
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
            self.servers.remove(id);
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
}
