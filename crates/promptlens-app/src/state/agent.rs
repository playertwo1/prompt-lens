//! Controlador de estado V3 (ponte pura entre `promptlens-core` W1–W7 e a UI GPUI).
//!
//! Sem I/O síncrono na renderização: mantém apenas estado reativo em memória e
//! delega persistência/execução para o núcleo.

use promptlens_core::accounts::AccountRegistry;
use promptlens_core::agent_session::{AgentSessionId, AgentSessionStore, AgentTurn, TurnRole};
use promptlens_core::autonomy::AutonomyMode;
use promptlens_core::context::WorkspaceMcpDiscovery;
use promptlens_core::handoff::{HandoffBuilder, HandoffDraft, HandoffSource};
use promptlens_core::quota::QuotaTracker;
use promptlens_core::storage::retention::RetentionPolicy;
use promptlens_core::tools_mcp::{
    McpCatalog, McpGate, McpImportReport, McpImportWarning, McpServerConfig, McpServerOrigin,
    McpServerScope,
};

/// Sub-abas do Hub de Agentes V3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSubTab {
    Session,
    Accounts,
    Memory,
    Workspace,
    Tools,
    Swarm,
}

impl AgentSubTab {
    /// Lista ordenada de todas as sub-abas do Hub de Agentes.
    pub const ALL: [Self; 6] = [
        Self::Session,
        Self::Accounts,
        Self::Memory,
        Self::Workspace,
        Self::Tools,
        Self::Swarm,
    ];
}

/// Representação leve de uma aprovação pendente para exibição na UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingApprovalView {
    pub id: String,
    pub destination: String,
    pub summary: String,
}

/// Estado agregado do Hub de Agentes V3 (W1–W7).
pub struct AgentHubState {
    pub sub_tab: AgentSubTab,

    // W1: Sessão, autonomia e aprovações
    pub autonomy_mode: AutonomyMode,
    pub session_id: String,
    pub project_key: String,
    pub turns: Vec<AgentTurn>,
    pub pending_approvals: Vec<PendingApprovalView>,
    pub private_mode: bool,
    session_store: AgentSessionStore,
    active_turn_id: Option<u64>,

    // W2: Contas, cota e roteamento
    pub account_registry: AccountRegistry,
    pub quota_tracker: QuotaTracker,
    pub routing_summary: String,

    // W3: Memória, retenção e continuidade
    pub retention_policy: RetentionPolicy,
    pub last_handoff_preview: Option<String>,

    // W4: Workspace local e tarefas
    pub active_changeset_summary: Option<String>,
    pub last_task_status: Option<String>,

    // W5: GitHub
    pub github_branch_preview: Option<String>,
    pub github_policy_active: bool,

    // W6: Skills e MCP
    pub skill_count: usize,
    pub mcp_catalog: McpCatalog,
    pub mcp_gate: McpGate,
    pub mcp_warnings: Vec<McpImportWarning>,

    // W7: Enxame (Swarm)
    pub swarm_status: String,
    pub swarm_paused: bool,
    pub swarm_task_count: usize,
}

impl Default for AgentHubState {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentHubState {
    /// Cria um novo controlador de estado V3 com valores iniciais seguros.
    #[must_use]
    pub fn new() -> Self {
        let session_id = "default-session".to_owned();
        let project_key = "global".to_owned();
        let session_store = AgentSessionStore::new();
        session_store.open_session(
            AgentSessionId::new(&session_id),
            Some(project_key.clone()),
            "local-default",
        );

        Self {
            sub_tab: AgentSubTab::Session,
            autonomy_mode: AutonomyMode::Supervised,
            session_id,
            project_key,
            turns: Vec::new(),
            pending_approvals: Vec::new(),
            private_mode: false,
            session_store,
            active_turn_id: None,
            account_registry: AccountRegistry::new(),
            quota_tracker: QuotaTracker::with_system_clock(),
            routing_summary: "Padrão".to_owned(),
            retention_policy: RetentionPolicy::new(),
            last_handoff_preview: None,
            active_changeset_summary: None,
            last_task_status: None,
            github_branch_preview: None,
            github_policy_active: true,
            skill_count: 0,
            mcp_catalog: McpCatalog::new(),
            mcp_gate: McpGate::new(),
            mcp_warnings: Vec::new(),
            swarm_status: "Ocioso".to_owned(),
            swarm_paused: false,
            swarm_task_count: 0,
        }
    }

    /// Seleciona a sub-aba ativa do Hub de Agentes.
    pub fn set_sub_tab(&mut self, tab: AgentSubTab) {
        self.sub_tab = tab;
    }

    /// Define explicitamente o modo de autonomia da sessão.
    pub fn set_autonomy_mode(&mut self, mode: AutonomyMode) {
        self.autonomy_mode = mode;
    }

    /// Alterna ciclicamente entre `Supervised -> Moderate -> Advanced -> Supervised`.
    pub fn cycle_autonomy_mode(&mut self) -> AutonomyMode {
        self.autonomy_mode = match self.autonomy_mode {
            AutonomyMode::Supervised => AutonomyMode::Moderate,
            AutonomyMode::Moderate => AutonomyMode::Advanced,
            AutonomyMode::Advanced => AutonomyMode::Supervised,
        };
        self.autonomy_mode
    }

    /// Alterna o modo privado (apenas em RAM) e retorna o novo estado.
    pub fn toggle_private_mode(&mut self) -> bool {
        self.private_mode = !self.private_mode;
        self.private_mode
    }

    /// Sincroniza a chave de projeto ativa sem I/O síncrono.
    pub fn sync_project(&mut self, project_key: Option<&str>) {
        let next_key = project_key
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .unwrap_or("global")
            .to_owned();
        if self.project_key == next_key {
            return;
        }
        self.project_key = next_key;
        self.clear_project_mcp();
        self.session_store.open_session(
            AgentSessionId::new(&self.session_id),
            Some(self.project_key.clone()),
            "local-default",
        );
    }

    /// Quantidade atual de servidores MCP registrados (derivada do `McpCatalog`).
    #[must_use]
    pub fn mcp_server_count(&self) -> usize {
        self.mcp_catalog.len()
    }

    /// Quantidade atual de chamadas MCP bloqueadas (derivada do log de auditoria do `McpGate`).
    #[must_use]
    pub fn mcp_denied_count(&self) -> usize {
        self.mcp_gate.denied_count()
    }

    /// Lista ordenada de servidores MCP registrados no catálogo.
    #[must_use]
    pub fn mcp_servers(&self) -> Vec<&McpServerConfig> {
        self.mcp_catalog.list()
    }

    /// Avisos não fatais de importação ou descoberta MCP (sempre redigidos).
    #[must_use]
    pub fn mcp_warnings(&self) -> &[McpImportWarning] {
        &self.mcp_warnings
    }

    /// Remove servidores e avisos de escopo de projeto, preservando servidores globais.
    pub fn clear_project_mcp(&mut self) {
        let removed = self.mcp_catalog.remove_project_servers();
        for id in removed {
            self.mcp_gate.revoke_server(&id);
        }
        self.mcp_warnings.retain(|w| !w.scope.is_project());
    }

    /// Aplica o resultado da descoberta em segundo plano do workspace ativo, substituindo
    /// servidores de projeto anteriores e preservando servidores globais.
    pub fn apply_workspace_mcp(&mut self, discovery: WorkspaceMcpDiscovery) {
        let (removed, reg_warnings) = self.mcp_catalog.replace_project_servers(discovery.servers);
        for id in removed {
            self.mcp_gate.revoke_server(&id);
        }
        self.mcp_warnings.retain(|w| !w.scope.is_project());
        self.mcp_warnings.extend(discovery.warnings);
        self.mcp_warnings.extend(reg_warnings);
    }

    /// Importa um documento JSON `mcpServers` no escopo global e acumula avisos não fatais.
    pub fn import_global_mcp_json(&mut self, raw: &str, source_path: &str) -> McpImportReport {
        let report = self.mcp_catalog.import_json(
            raw,
            McpServerScope::Global,
            McpServerOrigin::JsonImport(source_path.to_owned()),
        );
        self.mcp_warnings.extend(report.warnings.clone());
        report
    }

    /// Registra um aviso não fatal de importação/descoberta MCP.
    pub fn push_mcp_warning(&mut self, warning: McpImportWarning) {
        self.mcp_warnings.push(warning);
    }

    /// Remove um servidor MCP pelo ID e revoga suas permissões no `McpGate`.
    pub fn remove_mcp_server(&mut self, server_id: &str) -> bool {
        let removed = self.mcp_catalog.remove(server_id).is_some();
        if removed {
            self.mcp_gate.revoke_server(server_id);
        }
        removed
    }

    /// Limpa os avisos de importação/descoberta MCP exibidos na interface.
    pub fn clear_mcp_warnings(&mut self) {
        self.mcp_warnings.clear();
    }

    /// Registra um turno do usuário na sessão compartilhada.
    pub fn record_user_turn(&mut self, prompt: &str) {
        self.record_turn(TurnRole::User, prompt);
    }

    /// Registra um turno do assistente na sessão compartilhada.
    pub fn record_assistant_turn(&mut self, reply: &str) {
        self.record_turn(TurnRole::Assistant, reply);
    }

    fn record_turn(&mut self, role: TurnRole, content: &str) {
        let sid = AgentSessionId::new(&self.session_id);
        if let Some((turn_id, revision)) = self.session_store.begin_turn(&sid, role, content) {
            self.active_turn_id = Some(turn_id);
            let _ = self.session_store.complete_turn(&sid, turn_id, revision);
            self.active_turn_id = None;
            if let Some(snapshot) = self.session_store.snapshot(&sid) {
                self.turns = snapshot.turns;
            }
        }
    }

    /// Cancela o turno ativo (se houver) e atualiza a lista de turnos.
    pub fn cancel_active_turn(&mut self) {
        let sid = AgentSessionId::new(&self.session_id);
        let target_id = self
            .active_turn_id
            .or_else(|| self.turns.last().map(|t| t.id));
        if let Some(turn_id) = target_id {
            let _ = self.session_store.cancel_turn(&sid, turn_id);
            self.active_turn_id = None;
            if let Some(snapshot) = self.session_store.snapshot(&sid) {
                self.turns = snapshot.turns;
            }
        }
    }

    /// Gera um resumo local de continuidade sanitizado (sem vazar segredos como `sk-...`).
    pub fn build_sanitized_handoff(&mut self) -> String {
        let sources: Vec<HandoffSource> = self
            .turns
            .iter()
            .map(|turn| HandoffSource {
                path: format!("turn-{}", turn.id),
                content: turn.content.clone(),
                authorized: true,
            })
            .collect();

        let draft = HandoffDraft {
            objective: format!("Continuidade do projeto {}", self.project_key),
            decisions: Vec::new(),
            pending_items: Vec::new(),
            sources,
            target_account: "local-default".to_owned(),
            target_provider: self.routing_summary.clone(),
        };

        let preview = HandoffBuilder::build_preview(&draft);
        self.last_handoff_preview = Some(preview.sanitized_text.clone());
        preview.sanitized_text
    }

    /// Alterna pausa/retomada do enxame de agentes e retorna o novo estado de pausa.
    pub fn toggle_swarm_pause(&mut self) -> bool {
        self.swarm_paused = !self.swarm_paused;
        self.swarm_status = if self.swarm_paused {
            "Pausado".to_owned()
        } else {
            "Ativo".to_owned()
        };
        self.swarm_paused
    }

    /// Texto curto para badge de resumo no Workbench e Modo Flutuante.
    #[must_use]
    pub fn summary_badge(&self) -> String {
        let mode = match self.autonomy_mode {
            AutonomyMode::Supervised => "Supervisionado",
            AutonomyMode::Moderate => "Moderado",
            AutonomyMode::Advanced => "Avançado",
        };
        let priv_tag = if self.private_mode { " · Privado" } else { "" };
        format!("{mode}{priv_tag} · {} turnos", self.turns.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autonomy_cycle_and_private_mode() {
        let mut state = AgentHubState::new();
        assert_eq!(state.autonomy_mode, AutonomyMode::Supervised);
        assert_eq!(state.cycle_autonomy_mode(), AutonomyMode::Moderate);
        assert_eq!(state.cycle_autonomy_mode(), AutonomyMode::Advanced);
        assert_eq!(state.cycle_autonomy_mode(), AutonomyMode::Supervised);

        assert!(!state.private_mode);
        assert!(state.toggle_private_mode());
        assert!(state.private_mode);
        assert!(!state.toggle_private_mode());
    }

    #[test]
    fn turns_cancellation_and_sanitized_handoff() {
        let mut state = AgentHubState::new();
        state.record_user_turn("Configurar chave sk-1234567890abcdef1234567890abcdef");
        state.record_assistant_turn("Chave recebida.");
        assert_eq!(state.turns.len(), 2);

        state.cancel_active_turn();
        let handoff = state.build_sanitized_handoff();
        assert!(!handoff.contains("sk-1234567890abcdef1234567890abcdef"));
        assert!(state.last_handoff_preview.is_some());
    }

    #[test]
    fn project_sync_and_swarm_pause_resume() {
        let mut state = AgentHubState::new();
        state.sync_project(Some("  meu-projeto  "));
        assert_eq!(state.project_key, "meu-projeto");

        state.sync_project(None);
        assert_eq!(state.project_key, "global");

        assert!(!state.swarm_paused);
        assert!(state.toggle_swarm_pause());
        assert_eq!(state.swarm_status, "Pausado");
        assert!(!state.toggle_swarm_pause());
        assert_eq!(state.swarm_status, "Ativo");
    }

    #[test]
    fn project_sync_replaces_workspace_mcp_and_preserves_global_servers() {
        use promptlens_core::tools_mcp::{McpPermission, McpPermissionKey, McpTransport};

        let mut state = AgentHubState::new();
        let report = state.import_global_mcp_json(
            r#"{
                "mcpServers": {
                    "personal-docs": {
                        "url": "https://docs.example.com/mcp",
                        "headers": { "Authorization": "Bearer ${DOCS_TOKEN}" }
                    }
                }
            }"#,
            "claude_desktop_config.json",
        );
        assert_eq!(report.imported.len(), 1);
        assert_eq!(state.mcp_server_count(), 1);

        state.sync_project(Some("proj-a"));
        let mut proj_a_srv = McpServerConfig::new(
            "project:proj-a:repo-fs",
            "repo-fs",
            McpTransport::LocalRestricted,
            "npx",
        );
        proj_a_srv.scope = McpServerScope::Project("proj-a".to_owned());
        proj_a_srv.origin = McpServerOrigin::WorkspaceDiscovery(".mcp.json".to_owned());
        state.apply_workspace_mcp(WorkspaceMcpDiscovery {
            servers: vec![proj_a_srv],
            warnings: vec![McpImportWarning::new(
                ".claude/settings.local.json",
                None,
                "invalid MCP JSON",
                McpServerScope::Project("proj-a".to_owned()),
            )],
        });
        assert_eq!(state.mcp_server_count(), 2);
        assert_eq!(state.mcp_warnings().len(), 1);

        // Switching to proj-b clears proj-a servers and workspace warnings while keeping global servers.
        state.sync_project(Some("proj-b"));
        assert_eq!(state.mcp_server_count(), 1);
        assert!(state.mcp_catalog.get("global:personal-docs").is_some());
        assert!(state.mcp_catalog.get("project:proj-a:repo-fs").is_none());
        assert!(state.mcp_warnings().is_empty());

        // Denied calls counter derives directly from McpGate audit log.
        let key = McpPermissionKey::new("global:personal-docs", "search", "proj-b");
        state
            .mcp_gate
            .set_permission(key.clone(), McpPermission::Deny);
        assert!(!state.mcp_gate.check_and_record(&key, "blocked call"));
        assert_eq!(state.mcp_denied_count(), 1);

        // Removing a server updates count and revokes its gate permissions.
        assert!(state.remove_mcp_server("global:personal-docs"));
        assert_eq!(state.mcp_server_count(), 0);
    }
}
