//! Controlador de estado V3 (ponte pura entre `promptlens-core` W1–W7 e a UI GPUI).
//!
//! Sem I/O síncrono na renderização: mantém apenas estado reativo em memória e
//! delega persistência/execução para o núcleo.

use promptlens_core::accounts::AccountRegistry;
use promptlens_core::agent_session::{AgentSessionId, AgentSessionStore, AgentTurn, TurnRole};
use promptlens_core::autonomy::AutonomyMode;
use promptlens_core::handoff::{HandoffBuilder, HandoffDraft, HandoffSource};
use promptlens_core::quota::QuotaTracker;
use promptlens_core::storage::retention::RetentionPolicy;
#[cfg(test)]
use promptlens_core::tools_mcp::{McpCatalog, McpGate};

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
    pub mcp_server_count: usize,
    pub mcp_connected_count: usize,
    pub mcp_discovered_tool_count: usize,
    pub mcp_denied_count: usize,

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
            mcp_server_count: 0,
            mcp_connected_count: 0,
            mcp_discovered_tool_count: 0,
            mcp_denied_count: 0,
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
        self.session_store.open_session(
            AgentSessionId::new(&self.session_id),
            Some(self.project_key.clone()),
            "local-default",
        );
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

    /// Sincroniza contadores MCP a partir do catálogo e do portão de permissões.
    #[cfg(test)]
    pub fn sync_mcp_summary(&mut self, catalog: &McpCatalog, gate: &McpGate) {
        self.mcp_server_count = catalog.server_count();
        self.mcp_connected_count = catalog.connected_server_count();
        self.mcp_discovered_tool_count = catalog.total_discovered_tool_count();
        self.mcp_denied_count = gate.audit_log().iter().filter(|r| !r.allowed).count();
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
    fn mcp_summary_reflects_connected_servers_and_discovered_tools() {
        use promptlens_core::tools_mcp::{
            McpPermission, McpPermissionKey, McpServerConfig, McpServerState, McpToolDescriptor,
            McpTransport,
        };

        let mut catalog = McpCatalog::new();
        catalog
            .register(McpServerConfig {
                id: "srv-1".to_owned(),
                name: "Notion".to_owned(),
                transport: McpTransport::HttpsRemote,
                endpoint: "https://mcp.example.com/rpc".to_owned(),
            })
            .unwrap();
        catalog
            .update_discovered_tools(
                "srv-1",
                vec![
                    McpToolDescriptor {
                        name: "search_notes".to_owned(),
                        description: "Search notes".to_owned(),
                        is_write_operation: false,
                    },
                    McpToolDescriptor {
                        name: "create_task".to_owned(),
                        description: "Create task".to_owned(),
                        is_write_operation: true,
                    },
                ],
                McpServerState::Connected,
            )
            .unwrap();

        let mut gate = McpGate::new();
        let denied_key = McpPermissionKey::new("srv-1", "create_task", "proj-1");
        gate.set_permission(denied_key.clone(), McpPermission::Deny);
        assert!(!gate.check_and_record(&denied_key, "blocked call"));

        let mut state = AgentHubState::new();
        state.sync_mcp_summary(&catalog, &gate);
        assert_eq!(state.mcp_server_count, 1);
        assert_eq!(state.mcp_connected_count, 1);
        assert_eq!(state.mcp_discovered_tool_count, 2);
        assert_eq!(state.mcp_denied_count, 1);
    }
}
