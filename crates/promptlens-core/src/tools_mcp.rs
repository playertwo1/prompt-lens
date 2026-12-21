use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use reqwest::Url;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::context::secrets::redact_secrets;

/// Protocol version advertised during MCP Streamable HTTP `initialize`.
pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// Required `Accept` header for MCP Streamable HTTP JSON-RPC POST requests.
pub const MCP_ACCEPT_HEADER: &str = "application/json, text/event-stream";

/// Header name used to propagate MCP Streamable HTTP sessions.
pub const MCP_SESSION_ID_HEADER: &str = "Mcp-Session-Id";

/// Maximum number of pages fetched during paginated `tools/list` discovery.
pub const MAX_MCP_TOOLS_LIST_PAGES: usize = 20;

const MCP_CLIENT_NAME: &str = "PromptLens";
const MCP_CLIENT_VERSION: &str = "0.3.0";
const MCP_DELETE_TIMEOUT: Duration = Duration::from_secs(5);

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpTransport {
    /// Remote HTTPS endpoint (or loopback HTTP for local testing).
    HttpsRemote,
    /// Restricted local process endpoint.
    LocalRestricted,
}

/// Configuration for a registered MCP server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub transport: McpTransport,
    pub endpoint: String,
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
}

impl fmt::Display for McpCatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyField(field) => write!(f, "MCP config field `{field}` must not be empty"),
            Self::InsecureEndpoint(ep) => {
                write!(f, "insecure MCP endpoint `{ep}`: HTTPS is required")
            }
            Self::HardcodedSecret(field) => {
                write!(f, "hardcoded secret detected in MCP config `{field}`")
            }
            Self::DuplicateServer(id) => write!(f, "MCP server `{id}` is already registered"),
            Self::NotFound(id) => write!(f, "MCP server `{id}` not found"),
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

    /// Registers an MCP server after validating transport security and secret hygiene.
    pub fn register(&mut self, config: McpServerConfig) -> Result<(), McpCatalogError> {
        if config.id.trim().is_empty() {
            return Err(McpCatalogError::EmptyField("id"));
        }
        if config.name.trim().is_empty() {
            return Err(McpCatalogError::EmptyField("name"));
        }
        if config.endpoint.trim().is_empty() {
            return Err(McpCatalogError::EmptyField("endpoint"));
        }

        if contains_hardcoded_secret(&config.endpoint) {
            return Err(McpCatalogError::HardcodedSecret("endpoint"));
        }
        if contains_hardcoded_secret(&config.name) {
            return Err(McpCatalogError::HardcodedSecret("name"));
        }

        if config.transport == McpTransport::HttpsRemote && !is_allowed_remote_url(&config.endpoint)
        {
            return Err(McpCatalogError::InsecureEndpoint(config.endpoint));
        }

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
        self.cancel_server_calls(server_id);
        let removed = {
            let mut sessions = self
                .sessions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            sessions.remove(server_id)
        };
        let Some(session) = removed else {
            return;
        };
        let Some(session_id) = session.session_id.filter(|s| !s.trim().is_empty()) else {
            return;
        };
        if !is_allowed_remote_url(&session.endpoint) {
            return;
        }

        let mut req = self
            .client
            .delete(&session.endpoint)
            .header(ACCEPT, MCP_ACCEPT_HEADER)
            .header(MCP_SESSION_ID_HEADER, session_id);
        if let Some(token) = self.credential_for(server_id) {
            req = req.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        let _ = tokio::time::timeout(MCP_DELETE_TIMEOUT, req.send()).await;
    }

    /// Revokes all permissions for `server_id` on `gate` and disconnects the remote session.
    pub async fn revoke_server(&self, server_id: &str, gate: &mut McpGate) {
        gate.revoke_server(server_id);
        self.disconnect(server_id).await;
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

        match self
            .send_json_rpc_request(server, method, params.clone(), timeout, false)
            .await
        {
            Ok(val) => Ok(val),
            Err(McpClientError::HttpStatus { status: 404, .. }) => {
                self.clear_session_state(&server.id);
                self.initialize_session_inner(server, timeout, true).await?;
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
        if !force_reinit && self.is_initialized(&server.id) {
            return Ok(());
        }
        self.clear_session_state(&server.id);

        let init_params = json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": MCP_CLIENT_NAME,
                "version": MCP_CLIENT_VERSION,
            }
        });

        self.send_json_rpc_request(server, "initialize", init_params, timeout, true)
            .await?;
        self.send_notification(server, "notifications/initialized", timeout)
            .await?;

        let mut sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = sessions.entry(server.id.clone()).or_default();
        entry.initialized = true;
        entry.endpoint = server.endpoint.clone();
        Ok(())
    }

    async fn send_json_rpc_request(
        &self,
        server: &McpServerConfig,
        method: &str,
        params: Value,
        timeout: Duration,
        capture_session_id: bool,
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
        let deadline = Instant::now() + timeout;

        let result = async {
            let mut req = self
                .client
                .post(&server.endpoint)
                .header(ACCEPT, MCP_ACCEPT_HEADER)
                .header(CONTENT_TYPE, "application/json")
                .json(&payload);

            if let Some(token) = self.credential_for(&server.id) {
                req = req.header(AUTHORIZATION, format!("Bearer {token}"));
            }
            if !capture_session_id
                && let Some(sid) = self.session_id(&server.id)
            {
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
                let body = tokio::select! {
                    biased;
                    _ = cancel_rx.changed() => return Err(McpClientError::Cancelled),
                    () = tokio::time::sleep_until(deadline) => return Err(McpClientError::Timeout),
                    res = resp.text() => res.map_err(|e| McpClientError::Transport(redact_secrets(&e.to_string())))?,
                };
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
        .await;

        self.unregister_cancel(&server.id, &cancel_tx);
        result
    }

    async fn send_notification(
        &self,
        server: &McpServerConfig,
        method: &str,
        timeout: Duration,
    ) -> Result<(), McpClientError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
        });

        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        self.register_cancel(&server.id, cancel_tx.clone());
        let deadline = Instant::now() + timeout;

        let result = async {
            let mut req = self
                .client
                .post(&server.endpoint)
                .header(ACCEPT, MCP_ACCEPT_HEADER)
                .header(CONTENT_TYPE, "application/json")
                .json(&payload);

            if let Some(token) = self.credential_for(&server.id) {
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
        .await;

        self.unregister_cancel(&server.id, &cancel_tx);
        result
    }

    fn credential_for(&self, server_id: &str) -> Option<String> {
        let creds = self
            .credentials
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        creds.get(server_id).cloned()
    }

    fn is_initialized(&self, server_id: &str) -> bool {
        let sessions = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sessions.get(server_id).is_some_and(|s| s.initialized)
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

async fn read_sse_json_rpc_response(
    resp: &mut reqwest::Response,
    request_id: u64,
    cancel_rx: &mut watch::Receiver<bool>,
    deadline: Instant,
) -> Result<Value, McpClientError> {
    let mut raw_buf = String::new();
    let mut data_lines: Vec<String> = Vec::new();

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
        raw_buf.push_str(&String::from_utf8_lossy(&bytes));

        while let Some(pos) = raw_buf.find('\n') {
            let mut line = raw_buf[..pos].to_owned();
            raw_buf.drain(..=pos);
            if line.ends_with('\r') {
                line.pop();
            }
            if let Some(found) = process_sse_line(&line, &mut data_lines, request_id) {
                return Ok(found);
            }
        }
    }

    if !raw_buf.is_empty() {
        let line = raw_buf.trim_end_matches('\r');
        if let Some(found) = process_sse_line(line, &mut data_lines, request_id) {
            return Ok(found);
        }
    }
    if let Some(found) = flush_sse_event(&mut data_lines, request_id) {
        return Ok(found);
    }

    Err(McpClientError::Protocol(format!(
        "SSE stream ended without JSON-RPC response for id={request_id}"
    )))
}

fn process_sse_line(line: &str, data_lines: &mut Vec<String>, request_id: u64) -> Option<Value> {
    if line.is_empty() {
        return flush_sse_event(data_lines, request_id);
    }
    if line.starts_with(':') {
        return None;
    }
    if let Some(rest) = line.strip_prefix("data:") {
        let payload = rest.strip_prefix(' ').unwrap_or(rest);
        data_lines.push(payload.to_owned());
    }
    None
}

fn flush_sse_event(data_lines: &mut Vec<String>, request_id: u64) -> Option<Value> {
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
            let config = McpServerConfig {
                id: id.to_owned(),
                name: format!("Rejected {id}"),
                transport: McpTransport::HttpsRemote,
                endpoint: endpoint.to_owned(),
            };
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
            let config = McpServerConfig {
                id: id.to_owned(),
                name: format!("Allowed {id}"),
                transport: McpTransport::HttpsRemote,
                endpoint: endpoint.to_owned(),
            };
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
            .register(McpServerConfig {
                id: "secret-endpoint".to_owned(),
                name: "Secret Endpoint".to_owned(),
                transport: McpTransport::HttpsRemote,
                endpoint: "https://user:supersecret@mcp.example.com/v1".to_owned(),
            })
            .unwrap_err();
        assert_eq!(err, McpCatalogError::HardcodedSecret("endpoint"));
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

        let server = McpServerConfig {
            id: "srv-win".to_owned(),
            name: "Local Win MCP".to_owned(),
            transport: McpTransport::HttpsRemote,
            endpoint,
        };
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

        let server = McpServerConfig {
            id: "srv-404".to_owned(),
            name: "Expiring Server".to_owned(),
            transport: McpTransport::HttpsRemote,
            endpoint,
        };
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

        let insecure = McpServerConfig {
            id: "bad-http".to_owned(),
            name: "Bad HTTP".to_owned(),
            transport: McpTransport::HttpsRemote,
            endpoint: "http://evil.example.com/mcp".to_owned(),
        };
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

        let looping = McpServerConfig {
            id: "srv-loop".to_owned(),
            name: "Looping Server".to_owned(),
            transport: McpTransport::HttpsRemote,
            endpoint,
        };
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
}
