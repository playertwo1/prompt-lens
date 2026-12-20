//! Controlador de estado V3 (ponte pura entre `promptlens-core` W1–W7 e a UI GPUI).
//!
//! Sem I/O síncrono na renderização: mantém apenas estado reativo em memória e
//! delega persistência/execução para o núcleo.

use std::collections::VecDeque;

use promptlens_core::accounts::AccountRegistry;
use promptlens_core::agent_session::{AgentSessionId, AgentSessionStore, AgentTurn, TurnRole};
use promptlens_core::autonomy::AutonomyMode;
use promptlens_core::handoff::{HandoffBuilder, HandoffDraft, HandoffSource};
use promptlens_core::quota::QuotaTracker;
use promptlens_core::storage::retention::RetentionPolicy;

fn normalize_project_key(project_key: Option<&str>) -> String {
    project_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .unwrap_or("global")
        .to_owned()
}

fn session_id_for_project(project_key: &str) -> String {
    format!("project:{project_key}")
}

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

impl AgentHubState {
    /// Cria um novo controlador de estado V3 com valores iniciais seguros.
    #[must_use]
    pub fn new() -> Self {
        Self::with_session_store(AgentSessionStore::new())
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_max_turns(max_turns: usize) -> Self {
        Self::with_session_store(AgentSessionStore::with_max_turns(max_turns))
    }

    fn with_session_store(session_store: AgentSessionStore) -> Self {
        let project_key = normalize_project_key(None);
        let session_id = session_id_for_project(&project_key);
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
        self.project_key = next_key;
        self.session_id = session_id_for_project(&self.project_key);
        self.active_turn_id = None;
        self.last_handoff_preview = None;
        self.session_store.open_session(
            AgentSessionId::new(&self.session_id),
            Some(self.project_key.clone()),
            "local-default",
        );
    }

    /// Retorna o número de turnos retidos na sessão do projeto ativo.
    #[must_use]
    pub fn turn_count(&self) -> usize {
        let sid = AgentSessionId::new(&self.session_id);
        self.session_store.turn_count(&sid)
    }

    /// Lê os turnos da sessão ativa diretamente do `AgentSessionStore` sob um lock curto em RAM.
    pub fn with_turns<R>(&self, f: impl FnOnce(&VecDeque<AgentTurn>) -> R) -> Option<R> {
        let sid = AgentSessionId::new(&self.session_id);
        self.session_store.with_turns(&sid, f)
    }

    #[cfg(test)]
    pub(super) fn active_turn_id(&self) -> Option<u64> {
        self.active_turn_id
    }

    #[cfg(test)]
    pub(super) fn set_active_turn_id_for_test(&mut self, turn_id: Option<u64>) {
        self.active_turn_id = turn_id;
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
        }
    }

    /// Cancela o turno ativo (se houver) na sessão compartilhada.
    pub fn cancel_active_turn(&mut self) {
        let sid = AgentSessionId::new(&self.session_id);
        let target_id = self
            .active_turn_id
            .or_else(|| self.session_store.last_turn_id(&sid));
        if let Some(turn_id) = target_id {
            let _ = self.session_store.cancel_turn(&sid, turn_id);
            self.active_turn_id = None;
        }
    }

    /// Gera um resumo local de continuidade sanitizado (sem vazar segredos como `sk-...`).
    pub fn build_sanitized_handoff(&mut self) -> String {
        let sid = AgentSessionId::new(&self.session_id);
        let sources: Vec<HandoffSource> = self
            .session_store
            .with_turns(&sid, |turns| {
                turns
                    .iter()
                    .map(|turn| HandoffSource {
                        path: format!("turn-{}", turn.id),
                        content: turn.content.clone(),
                        authorized: true,
                    })
                    .collect()
            })
            .unwrap_or_default();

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
        format!("{mode}{priv_tag} · {} turnos", self.turn_count())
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
        assert_eq!(state.turn_count(), 2);

        state.cancel_active_turn();
        let handoff = state.build_sanitized_handoff();
        assert!(!handoff.contains("sk-1234567890abcdef1234567890abcdef"));
        assert!(state.last_handoff_preview.is_some());
    }

    #[test]
    fn project_sync_and_swarm_pause_resume() {
        let mut state = AgentHubState::new();
        let global_session_id = state.session_id.clone();

        state.sync_project(Some("  meu-projeto  "));
        assert_eq!(state.project_key, "meu-projeto");
        assert_ne!(state.session_id, global_session_id);

        state.sync_project(None);
        assert_eq!(state.project_key, "global");
        assert_eq!(state.session_id, global_session_id);

        assert!(!state.swarm_paused);
        assert!(state.toggle_swarm_pause());
        assert_eq!(state.swarm_status, "Pausado");
        assert!(!state.toggle_swarm_pause());
        assert_eq!(state.swarm_status, "Ativo");
    }

    #[test]
    fn switching_projects_isolates_turns_handoff_and_restores_prior_project() {
        let mut state = AgentHubState::new();
        state.sync_project(Some("proj-a"));
        let session_a = state.session_id.clone();
        let secret = concat!("sk-", "abcdef1234567890abcdef1234567890");
        state.record_user_turn(&format!("Segredo A {secret}"));
        state.record_assistant_turn("Resposta A");
        state.active_turn_id = Some(2);
        let handoff_a = state.build_sanitized_handoff();
        assert!(handoff_a.contains("Resposta A"));
        assert!(!handoff_a.contains(secret));
        assert!(state.summary_badge().contains("2 turnos"));

        // Switch to Project B: distinct session, zero turns, cleared transient fields.
        state.sync_project(Some("proj-b"));
        assert_ne!(state.session_id, session_a);
        assert_eq!(state.turn_count(), 0);
        assert_eq!(state.active_turn_id, None);
        assert_eq!(state.last_handoff_preview, None);
        assert!(state.summary_badge().contains("0 turnos"));

        state.record_user_turn("Prompt B");
        let handoff_b = state.build_sanitized_handoff();
        assert!(handoff_b.contains("Prompt B"));
        assert!(!handoff_b.contains("Resposta A"));
        assert!(!handoff_b.contains("Segredo A"));

        // Same-project sync is a no-op and preserves last_handoff_preview.
        state.sync_project(Some("  proj-b  "));
        assert!(state.last_handoff_preview.is_some());
        assert_eq!(state.turn_count(), 1);

        // Switching back to Project A restores Project A's turns without Project B's turns.
        state.sync_project(Some("proj-a"));
        assert_eq!(state.session_id, session_a);
        assert_eq!(state.turn_count(), 2);
        assert_eq!(state.last_handoff_preview, None);
        let a_contents: Vec<String> = state
            .with_turns(|turns| turns.iter().map(|t| t.content.clone()).collect())
            .unwrap_or_default();
        assert_eq!(a_contents.len(), 2);
        assert!(a_contents[0].contains("Segredo A"));
        assert_eq!(a_contents[1], "Resposta A");
    }

    #[test]
    fn bounded_turn_history_caps_entries_and_evicts_oldest() {
        let mut state = AgentHubState::with_max_turns(3);
        state.sync_project(Some("proj-long"));

        for i in 1..=6 {
            state.record_user_turn(&format!("prompt-{i}"));
        }

        assert_eq!(state.turn_count(), 3);
        assert!(state.summary_badge().contains("3 turnos"));

        let retained: Vec<(u64, String)> = state
            .with_turns(|turns| turns.iter().map(|t| (t.id, t.content.clone())).collect())
            .unwrap_or_default();
        assert_eq!(
            retained,
            vec![
                (4, "prompt-4".to_owned()),
                (5, "prompt-5".to_owned()),
                (6, "prompt-6".to_owned()),
            ]
        );
    }
}
