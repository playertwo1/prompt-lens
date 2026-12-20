use std::collections::HashMap;
use std::fmt;

use reqwest::Url;

use crate::context::secrets::redact_secrets;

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

/// Errors returned by [`McpCatalog`] validation and registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpCatalogError {
    EmptyField(&'static str),
    InsecureEndpoint(String),
    HardcodedSecret(&'static str),
    DuplicateServer(String),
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

        self.servers.insert(config.id.clone(), config);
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

    /// Removes a server from the catalog.
    pub fn remove(&mut self, id: &str) -> Option<McpServerConfig> {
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
}
