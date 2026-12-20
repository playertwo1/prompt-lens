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

const GLOBAL_PROJECT_KEY: &str = "global";

fn normalize_project_key(project_key: Option<&str>) -> String {
    project_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .unwrap_or(GLOBAL_PROJECT_KEY)
        .to_owned()
}

fn session_id_for_project(project_key: &str) -> String {
    format!("project:{project_key}")
}

impl AgentHubState {
    /// Cria um novo controlador de estado V3 com valores iniciais seguros.
    #[must_use]
    pub fn new() -> Self {
        let project_key = normalize_project_key(None);
        let session_id = session_id_for_project(&project_key);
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
        let next_key = normalize_project_key(project_key);
        if self.project_key == next_key {
            return;
        }
        let next_session_id = session_id_for_project(&next_key);
        let session = self.session_store.open_session(
            AgentSessionId::new(&next_session_id),
            Some(next_key.clone()),
            "local-default",
        );
        self.project_key = next_key;
        self.session_id = next_session_id;
        self.turns = session.turns;
        self.active_turn_id = None;
        self.last_handoff_preview = None;
    }

    /// Registra um turno do usuário na sessão compartilhada.
    pub fn record_user_turn(&mut self, prompt: &str) {
        self.record_turn(TurnRole::User, prompt);
    }

    /// Registra um turno do assistente na sessão compartilhada.
    pub fn record_assistant_turn(&mut self, reply: &str) {
        self.record_turn(TurnRole::Assistant, reply);
    }

    /// Registra um turno do assistente na sessão especificada, evitando gravar respostas
    /// tardias na sessão de outro projeto após uma troca de projeto.
    pub fn record_assistant_turn_for_session(&mut self, session_id: &str, reply: &str) {
        self.record_turn_in_session(session_id, TurnRole::Assistant, reply);
    }

    fn record_turn(&mut self, role: TurnRole, content: &str) {
        let session_id = self.session_id.clone();
        self.record_turn_in_session(&session_id, role, content);
    }

    fn record_turn_in_session(&mut self, session_id: &str, role: TurnRole, content: &str) {
        let sid = AgentSessionId::new(session_id);
        if let Some((turn_id, revision)) = self.session_store.begin_turn(&sid, role, content) {
            let is_active_session = self.session_id == session_id;
            if is_active_session {
                self.active_turn_id = Some(turn_id);
            }
            let _ = self.session_store.complete_turn(&sid, turn_id, revision);
            if is_active_session {
                self.active_turn_id = None;
                if let Some(snapshot) = self.session_store.snapshot(&sid) {
                    self.turns = snapshot.turns;
                }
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
        assert_eq!(state.project_key, "global");
        assert_eq!(state.session_id, "project:global");

        state.sync_project(Some("  meu-projeto  "));
        assert_eq!(state.project_key, "meu-projeto");
        assert_eq!(state.session_id, "project:meu-projeto");

        state.sync_project(None);
        assert_eq!(state.project_key, "global");
        assert_eq!(state.session_id, "project:global");

        assert!(!state.swarm_paused);
        assert!(state.toggle_swarm_pause());
        assert_eq!(state.swarm_status, "Pausado");
        assert!(!state.toggle_swarm_pause());
        assert_eq!(state.swarm_status, "Ativo");
    }

    #[test]
    fn project_sync_isolates_sessions_turns_and_handoff_previews() {
        let mut state = AgentHubState::new();
        state.record_user_turn("Prompt global");
        let global_handoff = state.build_sanitized_handoff();
        assert!(global_handoff.contains("Prompt global"));
        assert!(state.last_handoff_preview.is_some());

        // Switching to project A isolates turns and clears the stale handoff preview.
        state.sync_project(Some("proj-a"));
        assert_eq!(state.project_key, "proj-a");
        assert_eq!(state.session_id, "project:proj-a");
        assert!(state.turns.is_empty());
        assert!(state.last_handoff_preview.is_none());

        state.record_user_turn("Prompt do projeto A");
        state.record_assistant_turn("Resposta do projeto A");
        let handoff_a = state.build_sanitized_handoff();
        assert!(handoff_a.contains("Prompt do projeto A"));
        assert!(handoff_a.contains("Resposta do projeto A"));
        assert!(!handoff_a.contains("Prompt global"));
        assert!(state.last_handoff_preview.is_some());

        // Switching to project B isolates from project A and clears preview.
        state.sync_project(Some("proj-b"));
        assert_eq!(state.project_key, "proj-b");
        assert_eq!(state.session_id, "project:proj-b");
        assert!(state.turns.is_empty());
        assert!(state.last_handoff_preview.is_none());

        state.record_user_turn("Prompt do projeto B");
        let handoff_b = state.build_sanitized_handoff();
        assert!(handoff_b.contains("Prompt do projeto B"));
        assert!(!handoff_b.contains("Prompt do projeto A"));
        assert!(!handoff_b.contains("Prompt global"));

        // Switching back to project A restores its prior turns and clears project B's preview.
        state.sync_project(Some("proj-a"));
        assert_eq!(state.session_id, "project:proj-a");
        assert_eq!(state.turns.len(), 2);
        assert_eq!(state.turns[0].content, "Prompt do projeto A");
        assert_eq!(state.turns[1].content, "Resposta do projeto A");
        assert!(state.last_handoff_preview.is_none());

        // Whitespace-only project key normalizes to global and restores global turns.
        state.sync_project(Some("   "));
        assert_eq!(state.project_key, "global");
        assert_eq!(state.session_id, "project:global");
        assert_eq!(state.turns.len(), 1);
        assert_eq!(state.turns[0].content, "Prompt global");
        assert!(state.last_handoff_preview.is_none());

        // Re-syncing the same project is a no-op and preserves turns and preview.
        let _ = state.build_sanitized_handoff();
        state.sync_project(None);
        assert_eq!(state.turns.len(), 1);
        assert!(state.last_handoff_preview.is_some());
    }

    #[test]
    fn late_assistant_turn_routes_to_originating_project_session() {
        let mut state = AgentHubState::new();
        state.sync_project(Some("proj-a"));
        state.record_user_turn("Pergunta de A");
        let origin_session_id = state.session_id.clone();

        // User switches to project B before the assistant reply arrives.
        state.sync_project(Some("proj-b"));
        state.record_assistant_turn_for_session(&origin_session_id, "Resposta tardia de A");

        // Project B must remain clean.
        assert!(state.turns.is_empty());
        let handoff_b = state.build_sanitized_handoff();
        assert!(!handoff_b.contains("Resposta tardia de A"));

        // Switching back to project A shows both the prompt and the routed reply.
        state.sync_project(Some("proj-a"));
        assert_eq!(state.turns.len(), 2);
        assert_eq!(state.turns[0].content, "Pergunta de A");
        assert_eq!(state.turns[1].content, "Resposta tardia de A");
    }
}
