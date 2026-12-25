//! Controlador de estado V3 (ponte pura entre `promptlens-core` W1–W7 e a UI GPUI).
//!
//! Sem I/O síncrono na renderização: mantém apenas estado reativo em memória e
//! delega persistência/execução para o núcleo.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::i18n::{Lang, trx, tx};
use promptlens_core::accounts::AccountRegistry;
use promptlens_core::agent_session::{AgentSessionId, AgentSessionStore, AgentTurn, TurnRole};
use promptlens_core::autonomy::AutonomyMode;
use promptlens_core::context::WorkspaceMcpDiscovery;
use promptlens_core::context::secrets::redact_secrets;
use promptlens_core::handoff::{HandoffBuilder, HandoffDraft, HandoffSource};
use promptlens_core::quota::QuotaTracker;
use promptlens_core::storage::retention::RetentionPolicy;
use promptlens_core::tools_mcp::{
    McpCatalog, McpConfigStore, McpGate, McpImportReport, McpImportWarning, McpServerConfig,
    McpServerOrigin, McpServerScope, McpServerState, McpToolDescriptor, McpTransport,
};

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

/// Sub-abas do Hub de Agentes V3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSubTab {
    Session,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "unwired Accounts sub-tab hidden from AgentSubTab::ALL until backend actions are implemented"
        )
    )]
    Accounts,
    Memory,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "unwired Workspace sub-tab hidden from AgentSubTab::ALL until backend actions are implemented"
        )
    )]
    Workspace,
    Tools,
}

impl AgentSubTab {
    /// Lista ordenada das sub-abas visíveis no Hub de Agentes.
    pub const ALL: [Self; 3] = [Self::Session, Self::Memory, Self::Tools];

    /// Indica se a sub-aba está ativa e visível no Hub de Agentes.
    #[must_use]
    pub const fn is_visible(self) -> bool {
        matches!(self, Self::Session | Self::Memory | Self::Tools)
    }
}

/// Modo de roteamento ativo do Hub de Agentes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RoutingMode {
    #[default]
    Default,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "custom routing label reserved for provider routing overrides"
        )
    )]
    Custom(String),
}

impl RoutingMode {
    /// Retorna o rótulo localizado do modo de roteamento ativo.
    #[must_use]
    pub fn label(&self, lang: Lang) -> String {
        match self {
            Self::Default => tx(lang, "ui.agent_routing_default").to_owned(),
            Self::Custom(label) => {
                let trimmed = label.trim();
                if trimmed.is_empty() {
                    tx(lang, "ui.agent_routing_default").to_owned()
                } else {
                    trimmed.to_owned()
                }
            }
        }
    }
}

/// Representação leve de uma aprovação pendente para exibição na UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingApprovalView {
    pub id: String,
    pub destination: String,
    pub summary: String,
}

/// Identificador versionado de um turno ativo do assistente em uma sessão do Hub de Agentes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveTurnHandle {
    pub session_id: String,
    pub turn_id: u64,
    pub revision: u64,
}

/// Linha pré-computada, ordenada e redigida de um servidor MCP para exibição na UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServerView {
    pub id: String,
    pub name: String,
    pub transport: McpTransport,
    pub scope: McpServerScope,
    pub origin_label: String,
    pub redacted_preview: String,
    pub is_disabled: bool,
    pub state: McpServerState,
    pub is_connecting: bool,
    pub last_error: Option<String>,
    pub tools: Vec<McpToolDescriptor>,
    pub tools_expanded: bool,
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
    pub routing_mode: RoutingMode,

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
    mcp_catalog: McpCatalog,
    mcp_server_views: Vec<McpServerView>,
    pub mcp_gate: McpGate,
    pub mcp_warnings: Vec<McpImportWarning>,
    disabled_workspace_servers: BTreeMap<String, BTreeSet<String>>,
    mcp_connecting: BTreeSet<String>,
    mcp_errors: BTreeMap<String, String>,
    mcp_tools_expanded: BTreeSet<String>,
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
            routing_mode: RoutingMode::Default,
            retention_policy: RetentionPolicy::new(),
            last_handoff_preview: None,
            active_changeset_summary: None,
            last_task_status: None,
            github_branch_preview: None,
            github_policy_active: true,
            skill_count: 0,
            mcp_catalog: McpCatalog::new(),
            mcp_server_views: Vec::new(),
            mcp_gate: McpGate::new(),
            mcp_warnings: Vec::new(),
            disabled_workspace_servers: BTreeMap::new(),
            mcp_connecting: BTreeSet::new(),
            mcp_errors: BTreeMap::new(),
            mcp_tools_expanded: BTreeSet::new(),
        }
    }

    /// Seleciona a sub-aba ativa do Hub de Agentes (normaliza abas ocultas para `Session`).
    pub fn set_sub_tab(&mut self, tab: AgentSubTab) {
        self.sub_tab = if tab.is_visible() {
            tab
        } else {
            AgentSubTab::Session
        };
    }

    /// Define explicitamente o modo de autonomia da sessão.
    pub fn set_autonomy_mode(&mut self, mode: AutonomyMode) {
        self.autonomy_mode = mode;
    }

    /// Alterna ciclicamente entre `Supervised -> Moderate -> Advanced -> Supervised`.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "autonomy cycling helper retained for keyboard/future shortcuts"
        )
    )]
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
        self.session_store.open_session(
            AgentSessionId::new(&next_session_id),
            Some(next_key.clone()),
            "local-default",
        );
        self.project_key = next_key;
        self.session_id = next_session_id;
        self.active_turn_id = self.find_active_turn_id(&self.session_id);
        self.last_handoff_preview = None;
        self.clear_project_mcp();
    }

    /// Quantidade atual de servidores MCP ativos (exclui servidores de workspace desativados).
    #[must_use]
    pub fn mcp_server_count(&self) -> usize {
        self.mcp_catalog
            .iter()
            .filter(|server| !self.is_mcp_server_disabled(server))
            .count()
    }

    /// Quantidade atual de servidores MCP conectados (derivada do `McpCatalog`).
    #[must_use]
    pub fn mcp_connected_count(&self) -> usize {
        self.mcp_catalog.connected_server_count()
    }

    /// Quantidade total de ferramentas MCP descobertas (derivada do `McpCatalog`).
    #[must_use]
    pub fn mcp_discovered_tool_count(&self) -> usize {
        self.mcp_catalog.total_discovered_tool_count()
    }

    /// Quantidade atual de chamadas MCP bloqueadas (derivada do log de auditoria do `McpGate`).
    #[must_use]
    pub fn mcp_denied_count(&self) -> usize {
        self.mcp_gate.denied_count()
    }

    /// Acesso somente leitura ao catálogo MCP subjacente.
    #[must_use]
    pub fn mcp_catalog(&self) -> &McpCatalog {
        &self.mcp_catalog
    }

    /// Lista em cache, ordenada e redigida de servidores MCP para renderização em tempo constante.
    #[must_use]
    pub fn mcp_server_views(&self) -> &[McpServerView] {
        &self.mcp_server_views
    }

    /// Lista ordenada de servidores MCP registrados no catálogo.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "raw catalog listing retained for non-render inspection and parity tests"
        )
    )]
    #[must_use]
    pub fn mcp_servers(&self) -> Vec<&McpServerConfig> {
        self.mcp_catalog.list()
    }

    /// Retorna `true` se o servidor de workspace está desativado para o seu projeto.
    #[must_use]
    pub fn is_mcp_server_disabled(&self, server: &McpServerConfig) -> bool {
        match &server.scope {
            McpServerScope::Global => false,
            McpServerScope::Project(project_key) => {
                self.is_workspace_server_disabled(project_key, &server.id)
            }
        }
    }

    /// Retorna `true` se `server_id` está marcado como desativado no projeto `project_key`.
    #[must_use]
    pub fn is_workspace_server_disabled(&self, project_key: &str, server_id: &str) -> bool {
        self.disabled_workspace_servers
            .get(project_key)
            .is_some_and(|ids| ids.contains(server_id))
    }

    /// Hidrata servidores globais e overrides de desativação de workspace a partir do `McpConfigStore`.
    /// Retorna os IDs únicos de servidores globais removidos e servidores de workspace desativados
    /// cujas sessões de backend precisam ser desconectadas.
    pub fn hydrate_mcp_config(&mut self, store: McpConfigStore) -> Vec<String> {
        let mut disconnect_ids = BTreeSet::new();
        let removed = self.mcp_catalog.remove_global_servers();
        for id in removed {
            self.mcp_gate.revoke_server(&id);
            self.clear_mcp_runtime_state(&id);
            disconnect_ids.insert(id);
        }
        self.disabled_workspace_servers = store.disabled_workspace_servers;
        self.mcp_warnings.retain(|w| w.scope.is_project());

        for mut cfg in store.global_servers {
            let source = cfg.origin.source_label();
            let name = cfg.name.clone();
            if cfg.scope.is_project() {
                cfg.scope = McpServerScope::Global;
            }
            if let Err(err) = self.mcp_catalog.register(cfg) {
                self.mcp_warnings.push(McpImportWarning::new(
                    source,
                    Some(&name),
                    err.to_string(),
                    McpServerScope::Global,
                ));
            }
        }

        let disabled_loaded_ids: Vec<String> = self
            .mcp_catalog
            .iter()
            .filter(|srv| self.is_mcp_server_disabled(srv))
            .map(|srv| srv.id.clone())
            .collect();
        for id in disabled_loaded_ids {
            self.mcp_gate.revoke_server(&id);
            self.clear_mcp_runtime_state(&id);
            let _ =
                self.mcp_catalog
                    .update_discovered_tools(&id, Vec::new(), McpServerState::Disabled);
            disconnect_ids.insert(id);
        }
        self.rebuild_mcp_server_views();
        disconnect_ids.into_iter().collect()
    }

    /// Exporta os servidores globais atuais e overrides de workspace para persistência em disco.
    #[must_use]
    pub fn export_mcp_config_store(&self) -> McpConfigStore {
        let global_servers = self
            .mcp_catalog
            .list()
            .into_iter()
            .filter(|srv| !srv.scope.is_project())
            .cloned()
            .collect();
        McpConfigStore {
            global_servers,
            disabled_workspace_servers: self.disabled_workspace_servers.clone(),
        }
    }

    /// Alterna o estado desativado de um servidor de escopo `Project`.
    /// Retorna `Some(true)` quando desativado, `Some(false)` quando reativado, ou `None` se não for de projeto.
    pub fn toggle_workspace_mcp_server(&mut self, server_id: &str) -> Option<bool> {
        let project_key = match self.mcp_catalog.get(server_id)?.scope {
            McpServerScope::Project(ref key) => key.clone(),
            McpServerScope::Global => return None,
        };
        let next_disabled = !self.is_workspace_server_disabled(&project_key, server_id);
        if next_disabled {
            self.disabled_workspace_servers
                .entry(project_key)
                .or_default()
                .insert(server_id.to_owned());
            self.mcp_gate.revoke_server(server_id);
            self.clear_mcp_runtime_state(server_id);
            let _ = self.mcp_catalog.update_discovered_tools(
                server_id,
                Vec::new(),
                McpServerState::Disabled,
            );
        } else if let Some(ids) = self.disabled_workspace_servers.get_mut(&project_key) {
            ids.remove(server_id);
            if ids.is_empty() {
                self.disabled_workspace_servers.remove(&project_key);
            }
        }
        self.rebuild_mcp_server_views();
        Some(next_disabled)
    }

    fn clear_mcp_runtime_state(&mut self, server_id: &str) {
        self.mcp_connecting.remove(server_id);
        self.mcp_errors.remove(server_id);
        self.mcp_tools_expanded.remove(server_id);
    }

    /// Marca um servidor MCP como em conexão (`is_connecting = true`) e limpa o erro anterior.
    pub fn mark_mcp_connecting(&mut self, server_id: &str) -> bool {
        let Some(server) = self.mcp_catalog.get(server_id) else {
            return false;
        };
        if self.is_mcp_server_disabled(server) {
            return false;
        }
        self.mcp_connecting.insert(server_id.to_owned());
        self.mcp_errors.remove(server_id);
        self.rebuild_mcp_server_views();
        true
    }

    /// Aplica o resultado bem-sucedido da descoberta de ferramentas (`tools/list`) para `server_id`.
    pub fn apply_mcp_discovery_ok(
        &mut self,
        server_id: &str,
        tools: Vec<McpToolDescriptor>,
    ) -> bool {
        let Some(server) = self.mcp_catalog.get(server_id) else {
            self.clear_mcp_runtime_state(server_id);
            return false;
        };
        if self.is_mcp_server_disabled(server) {
            self.clear_mcp_runtime_state(server_id);
            return false;
        }
        self.mcp_connecting.remove(server_id);
        self.mcp_errors.remove(server_id);
        let _ =
            self.mcp_catalog
                .update_discovered_tools(server_id, tools, McpServerState::Connected);
        self.rebuild_mcp_server_views();
        true
    }

    /// Aplica uma falha de conexão ou descoberta MCP (sempre redigida) para `server_id`.
    pub fn apply_mcp_discovery_err(&mut self, server_id: &str, error: &str) -> bool {
        let Some(server) = self.mcp_catalog.get(server_id) else {
            self.clear_mcp_runtime_state(server_id);
            return false;
        };
        if self.is_mcp_server_disabled(server) {
            self.clear_mcp_runtime_state(server_id);
            return false;
        }
        self.mcp_connecting.remove(server_id);
        self.mcp_errors
            .insert(server_id.to_owned(), redact_secrets(error));
        let _ = self.mcp_catalog.set_state(server_id, McpServerState::Error);
        self.rebuild_mcp_server_views();
        true
    }

    /// Marca um servidor MCP como desconectado, limpando estado transitório e ferramentas descobertas.
    pub fn apply_mcp_disconnected(&mut self, server_id: &str) -> bool {
        self.mcp_connecting.remove(server_id);
        self.mcp_errors.remove(server_id);
        if self.mcp_catalog.get(server_id).is_none() {
            return false;
        }
        let _ = self.mcp_catalog.update_discovered_tools(
            server_id,
            Vec::new(),
            McpServerState::Disabled,
        );
        self.rebuild_mcp_server_views();
        true
    }

    /// Alterna a expansão da lista de ferramentas descobertas de um servidor MCP.
    pub fn toggle_mcp_tools_expanded(&mut self, server_id: &str) -> bool {
        if self.mcp_catalog.get(server_id).is_none() {
            return false;
        }
        if !self.mcp_tools_expanded.remove(server_id) {
            self.mcp_tools_expanded.insert(server_id.to_owned());
        }
        self.rebuild_mcp_server_views();
        true
    }

    /// IDs dos servidores MCP globais remotos (`HttpsRemote`) elegíveis para descoberta automática.
    #[must_use]
    pub fn global_remote_mcp_server_ids(&self) -> Vec<String> {
        self.mcp_catalog
            .list()
            .into_iter()
            .filter(|srv| {
                !srv.scope.is_project()
                    && srv.transport == McpTransport::HttpsRemote
                    && !self.is_mcp_server_disabled(srv)
            })
            .map(|srv| srv.id.clone())
            .collect()
    }

    /// IDs dos servidores MCP de escopo de projeto atualmente registrados no catálogo.
    #[must_use]
    pub fn project_mcp_server_ids(&self) -> Vec<String> {
        self.mcp_catalog
            .list()
            .into_iter()
            .filter(|srv| srv.scope.is_project())
            .map(|srv| srv.id.clone())
            .collect()
    }

    fn rebuild_mcp_server_views(&mut self) {
        self.mcp_server_views = self
            .mcp_catalog
            .list()
            .into_iter()
            .map(|server| McpServerView {
                id: server.id.clone(),
                name: server.name.clone(),
                transport: server.transport,
                scope: server.scope.clone(),
                origin_label: server.origin.display_label(),
                redacted_preview: server.redacted_detail_preview(),
                is_disabled: self.is_mcp_server_disabled(server),
                state: self
                    .mcp_catalog
                    .state(&server.id)
                    .unwrap_or(McpServerState::Disabled),
                is_connecting: self.mcp_connecting.contains(&server.id),
                last_error: self.mcp_errors.get(&server.id).cloned(),
                tools: self.mcp_catalog.discovered_tools(&server.id).to_vec(),
                tools_expanded: self.mcp_tools_expanded.contains(&server.id),
            })
            .collect();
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
            self.clear_mcp_runtime_state(&id);
        }
        self.mcp_warnings.retain(|w| !w.scope.is_project());
        self.rebuild_mcp_server_views();
    }

    /// Aplica o resultado da descoberta em segundo plano do workspace ativo, substituindo
    /// servidores de projeto anteriores e preservando servidores globais e overrides desativados.
    pub fn apply_workspace_mcp(&mut self, discovery: WorkspaceMcpDiscovery) {
        let (removed, reg_warnings) = self.mcp_catalog.replace_project_servers(discovery.servers);
        for id in removed {
            self.mcp_gate.revoke_server(&id);
            self.clear_mcp_runtime_state(&id);
        }
        let disabled_ids: Vec<String> = self
            .mcp_catalog
            .list()
            .into_iter()
            .filter(|srv| self.is_mcp_server_disabled(srv))
            .map(|srv| srv.id.clone())
            .collect();
        for id in disabled_ids {
            self.mcp_gate.revoke_server(&id);
        }
        self.mcp_warnings.retain(|w| !w.scope.is_project());
        self.mcp_warnings.extend(discovery.warnings);
        self.mcp_warnings.extend(reg_warnings);
        self.rebuild_mcp_server_views();
    }

    /// Importa um documento JSON `mcpServers` no escopo global e acumula avisos não fatais.
    pub fn import_global_mcp_json(&mut self, raw: &str, source_path: &str) -> McpImportReport {
        let report = self.mcp_catalog.import_json(
            raw,
            McpServerScope::Global,
            McpServerOrigin::JsonImport(source_path.to_owned()),
        );
        self.mcp_warnings.extend(report.warnings.clone());
        self.rebuild_mcp_server_views();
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
            self.clear_mcp_runtime_state(server_id);
            self.rebuild_mcp_server_views();
        }
        removed
    }

    /// Limpa os avisos de importação/descoberta MCP exibidos na interface.
    pub fn clear_mcp_warnings(&mut self) {
        self.mcp_warnings.clear();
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

    fn find_active_turn_id(&self, session_id: &str) -> Option<u64> {
        let sid = AgentSessionId::new(session_id);
        self.session_store
            .with_turns(&sid, |turns| {
                turns
                    .iter()
                    .rev()
                    .find(|turn| turn.state.is_active())
                    .map(|turn| turn.id)
            })
            .flatten()
    }

    /// Registra um turno do usuário na sessão compartilhada (ignorado em Modo Privado).
    pub fn record_user_turn(&mut self, prompt: &str) {
        if self.private_mode {
            return;
        }
        self.record_turn(TurnRole::User, prompt);
    }

    /// Registra um turno do assistente na sessão compartilhada (ignorado em Modo Privado).
    pub fn record_assistant_turn(&mut self, reply: &str) {
        if self.private_mode {
            return;
        }
        self.record_turn(TurnRole::Assistant, reply);
    }

    /// Inicia um turno ativo do assistente na sessão atual e retorna seu handle versionado.
    /// Retorna `None` quando o Modo Privado está ativo.
    pub fn begin_assistant_turn(&mut self, initial_content: &str) -> Option<ActiveTurnHandle> {
        if self.private_mode {
            return None;
        }
        let session_id = self.session_id.clone();
        let sid = AgentSessionId::new(&session_id);
        let (turn_id, revision) =
            self.session_store
                .begin_turn(&sid, TurnRole::Assistant, initial_content)?;
        self.active_turn_id = Some(turn_id);
        Some(ActiveTurnHandle {
            session_id,
            turn_id,
            revision,
        })
    }

    /// Anexa um trecho de streaming ao turno ativo identificado por `handle`.
    pub fn append_active_turn_chunk(&mut self, handle: &ActiveTurnHandle, chunk: &str) -> bool {
        let sid = AgentSessionId::new(&handle.session_id);
        self.session_store
            .append_chunk(&sid, handle.turn_id, handle.revision, chunk)
    }

    /// Limpa o conteúdo acumulado do turno ativo identificado por `handle` e retorna ao estado `Pending`.
    pub fn reset_active_turn_content(&mut self, handle: &ActiveTurnHandle) -> bool {
        let sid = AgentSessionId::new(&handle.session_id);
        self.session_store
            .reset_turn_content(&sid, handle.turn_id, handle.revision)
    }

    /// Conclui o turno ativo identificado por `handle` gravando o conteúdo final.
    pub fn complete_active_turn(&mut self, handle: &ActiveTurnHandle, final_content: &str) -> bool {
        let sid = AgentSessionId::new(&handle.session_id);
        let completed = self.session_store.complete_turn_with_content(
            &sid,
            handle.turn_id,
            handle.revision,
            final_content,
        );
        if self.session_id == handle.session_id && self.active_turn_id == Some(handle.turn_id) {
            self.active_turn_id = self.find_active_turn_id(&self.session_id);
        }
        completed
    }

    /// Marca o turno ativo identificado por `handle` como falho (`TurnState::Failed`).
    pub fn fail_active_turn(&mut self, handle: &ActiveTurnHandle) -> bool {
        let sid = AgentSessionId::new(&handle.session_id);
        let failed = self
            .session_store
            .fail_turn(&sid, handle.turn_id, handle.revision);
        if self.session_id == handle.session_id && self.active_turn_id == Some(handle.turn_id) {
            self.active_turn_id = self.find_active_turn_id(&self.session_id);
        }
        failed
    }

    /// Cancela um turno ativo específico na sessão informada, sem tocar turnos já terminais.
    pub fn cancel_turn_in_session(&mut self, session_id: &str, turn_id: u64) -> bool {
        let sid = AgentSessionId::new(session_id);
        let is_active = self
            .session_store
            .with_turns(&sid, |turns| {
                turns
                    .iter()
                    .find(|turn| turn.id == turn_id)
                    .is_some_and(|turn| turn.state.is_active())
            })
            .unwrap_or(false);
        if !is_active {
            if self.session_id == session_id && self.active_turn_id == Some(turn_id) {
                self.active_turn_id = self.find_active_turn_id(&self.session_id);
            }
            return false;
        }

        let cancelled = self.session_store.cancel_turn(&sid, turn_id).is_some();
        if self.session_id == session_id && self.active_turn_id == Some(turn_id) {
            self.active_turn_id = self.find_active_turn_id(&self.session_id);
        }
        cancelled
    }

    fn record_turn(&mut self, role: TurnRole, content: &str) {
        let session_id = self.session_id.clone();
        self.record_turn_in_session(&session_id, role, content);
    }

    fn record_turn_in_session(&mut self, session_id: &str, role: TurnRole, content: &str) {
        let sid = AgentSessionId::new(session_id);
        if let Some((turn_id, revision)) = self.session_store.begin_turn(&sid, role, content) {
            let _ = self.session_store.complete_turn(&sid, turn_id, revision);
        }
    }

    /// Indica se existe algum turno ativo (pendente ou em andamento) passível de cancelamento.
    #[must_use]
    pub fn has_active_turn(&self) -> bool {
        self.active_turn_id.is_some()
            || self
                .with_turns(|turns| turns.iter().any(|turn| turn.state.is_active()))
                .unwrap_or(false)
    }

    /// Cancela o turno ativo (se houver) sem tocar turnos já concluídos.
    pub fn cancel_active_turn(&mut self) -> bool {
        let session_id = self.session_id.clone();
        let Some(turn_id) = self
            .active_turn_id
            .or_else(|| self.find_active_turn_id(&session_id))
        else {
            return false;
        };
        self.cancel_turn_in_session(&session_id, turn_id)
    }

    /// Aprova e remove uma ação pendente pelo identificador.
    pub fn approve_pending(&mut self, id: &str) -> bool {
        self.take_pending_approval(id).is_some()
    }

    /// Rejeita e remove uma ação pendente pelo identificador.
    pub fn reject_pending(&mut self, id: &str) -> bool {
        self.take_pending_approval(id).is_some()
    }

    fn take_pending_approval(&mut self, id: &str) -> Option<PendingApprovalView> {
        let idx = self
            .pending_approvals
            .iter()
            .position(|item| item.id == id)?;
        Some(self.pending_approvals.remove(idx))
    }

    /// Retorna o rótulo localizado do modo de roteamento ativo.
    #[must_use]
    pub fn routing_label(&self, lang: Lang) -> String {
        self.routing_mode.label(lang)
    }

    /// Gera um resumo local de continuidade sanitizado (sem vazar segredos como `sk-...`).
    pub fn build_sanitized_handoff(&mut self, lang: Lang) -> String {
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
            objective: trx(
                lang,
                "ui.agent_handoff_objective",
                &[("project", &self.project_key)],
            ),
            decisions: Vec::new(),
            pending_items: Vec::new(),
            sources,
            target_account: "local-default".to_owned(),
            target_provider: self.routing_label(lang),
        };

        let preview = HandoffBuilder::build_preview(&draft);
        self.last_handoff_preview = Some(preview.sanitized_text.clone());
        preview.sanitized_text
    }

    /// Texto curto localizado para badge de resumo no Workbench e Modo Flutuante.
    #[must_use]
    pub fn summary_badge(&self, lang: Lang) -> String {
        let mode = match self.autonomy_mode {
            AutonomyMode::Supervised => tx(lang, "ui.agent_autonomy_supervised"),
            AutonomyMode::Moderate => tx(lang, "ui.agent_autonomy_moderate"),
            AutonomyMode::Advanced => tx(lang, "ui.agent_autonomy_advanced"),
        };
        let turn_count = self.turn_count();
        let count_str = turn_count.to_string();
        let turns_key = if turn_count == 1 {
            "ui.agent_turn_count_one"
        } else {
            "ui.agent_turn_count_many"
        };
        let turns = trx(lang, turns_key, &[("count", &count_str)]);
        if self.private_mode {
            format!("{mode} · {} · {turns}", tx(lang, "ui.agent_private_badge"))
        } else {
            format!("{mode} · {turns}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use promptlens_core::agent_session::TurnState;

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
    fn turns_cancellation_guards_completed_and_cancels_active() {
        let mut state = AgentHubState::new();
        assert!(!state.has_active_turn());
        assert!(!state.cancel_active_turn());

        state.record_user_turn("Configurar chave sk-1234567890abcdef1234567890abcdef");
        state.record_assistant_turn("Chave recebida.");
        assert_eq!(state.turn_count(), 2);
        assert!(!state.has_active_turn());

        // Completed turns must not be targeted by cancel_active_turn.
        assert!(!state.cancel_active_turn());
        assert!(
            state
                .with_turns(|turns| turns.iter().all(|turn| turn.state == TurnState::Completed))
                .unwrap_or(false)
        );

        // Start a genuinely active turn via production lifecycle API and verify streaming + cancellation.
        let handle = state
            .begin_assistant_turn("")
            .expect("begin active assistant turn");
        assert!(state.has_active_turn());
        assert_eq!(state.active_turn_id(), Some(handle.turn_id));
        assert!(state.append_active_turn_chunk(&handle, "Streaming "));
        assert!(state.append_active_turn_chunk(&handle, "reply..."));
        assert_eq!(
            state
                .with_turns(|turns| turns.back().map(|turn| (turn.state, turn.content.clone())))
                .flatten(),
            Some((TurnState::Streaming, "Streaming reply...".to_owned()))
        );

        assert!(state.cancel_active_turn());
        assert!(!state.has_active_turn());
        assert_eq!(state.active_turn_id(), None);
        // Late chunks and completions using the pre-cancel handle are ignored.
        assert!(!state.append_active_turn_chunk(&handle, "late"));
        assert!(!state.complete_active_turn(&handle, "late final"));
        assert_eq!(
            state
                .with_turns(|turns| turns.back().map(|turn| (turn.state, turn.content.clone())))
                .flatten(),
            Some((TurnState::Cancelled, "Streaming reply...".to_owned()))
        );
    }

    #[test]
    fn project_sync_switches_the_session() {
        let mut state = AgentHubState::new();
        assert_eq!(state.project_key, "global");
        assert_eq!(state.session_id, "project:global");

        state.sync_project(Some("  meu-projeto  "));
        assert_eq!(state.project_key, "meu-projeto");
        assert_eq!(state.session_id, "project:meu-projeto");

        state.sync_project(None);
        assert_eq!(state.project_key, "global");
        assert_eq!(state.session_id, "project:global");
    }

    #[test]
    fn pending_approval_resolution_removes_items() {
        let mut state = AgentHubState::new();
        state.pending_approvals.push(PendingApprovalView {
            id: "appr-1".to_owned(),
            destination: "git".to_owned(),
            summary: "Create branch".to_owned(),
        });
        state.pending_approvals.push(PendingApprovalView {
            id: "appr-2".to_owned(),
            destination: "fs".to_owned(),
            summary: "Write patch".to_owned(),
        });

        assert!(!state.approve_pending("missing"));
        assert_eq!(state.pending_approvals.len(), 2);

        assert!(state.approve_pending("appr-1"));
        assert_eq!(state.pending_approvals.len(), 1);
        assert_eq!(state.pending_approvals[0].id, "appr-2");

        assert!(state.reject_pending("appr-2"));
        assert!(state.pending_approvals.is_empty());
    }

    #[test]
    fn bilingual_summary_routing_and_sanitized_handoff() {
        let mut state = AgentHubState::new();
        state.sync_project(Some("prompt-lens"));

        assert_eq!(state.summary_badge(Lang::PtBr), "Supervisionado · 0 turnos");
        assert_eq!(state.summary_badge(Lang::En), "Supervised · 0 turns");

        state.record_user_turn("Configurar chave sk-1234567890abcdef1234567890abcdef");
        state.toggle_private_mode();
        assert_eq!(
            state.summary_badge(Lang::PtBr),
            "Supervisionado · Privado · 1 turno"
        );
        assert_eq!(
            state.summary_badge(Lang::En),
            "Supervised · Private · 1 turn"
        );

        assert_eq!(state.routing_label(Lang::PtBr), "Padrão");
        assert_eq!(state.routing_label(Lang::En), "Default");
        state.routing_mode = RoutingMode::Custom("  Claude CLI  ".to_owned());
        assert_eq!(state.routing_label(Lang::PtBr), "Claude CLI");
        assert_eq!(state.routing_label(Lang::En), "Claude CLI");
        state.routing_mode = RoutingMode::Custom("   ".to_owned());
        assert_eq!(state.routing_label(Lang::En), "Default");

        let handoff_pt = state.build_sanitized_handoff(Lang::PtBr);
        assert!(handoff_pt.contains("Continuidade do projeto prompt-lens"));
        assert!(!handoff_pt.contains("sk-1234567890abcdef1234567890abcdef"));

        let handoff_en = state.build_sanitized_handoff(Lang::En);
        assert!(handoff_en.contains("Project continuity for prompt-lens"));
        assert!(!handoff_en.contains("sk-1234567890abcdef1234567890abcdef"));
        assert!(state.last_handoff_preview.is_some());
    }

    #[test]
    fn mcp_summary_reflects_connected_servers_and_discovered_tools() {
        use promptlens_core::tools_mcp::{
            McpPermission, McpPermissionKey, McpServerState, McpToolDescriptor, McpTransport,
        };

        let mut state = AgentHubState::new();
        state
            .mcp_catalog
            .register(McpServerConfig::new(
                "srv-1",
                "Notion",
                McpTransport::HttpsRemote,
                "https://mcp.example.com/rpc",
            ))
            .unwrap();
        state
            .mcp_catalog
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
        state.rebuild_mcp_server_views();

        state.rebuild_mcp_server_views();

        let denied_key = McpPermissionKey::new("srv-1", "create_task", "proj-1");
        state
            .mcp_gate
            .set_permission(denied_key.clone(), McpPermission::Deny);
        assert!(!state.mcp_gate.check_and_record(&denied_key, "blocked call"));

        assert_eq!(state.mcp_server_count(), 1);
        assert_eq!(state.mcp_connected_count(), 1);
        assert_eq!(state.mcp_discovered_tool_count(), 2);
        assert_eq!(state.mcp_denied_count(), 1);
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
        assert!(state.mcp_catalog().get("global:personal-docs").is_some());
        assert!(state.mcp_catalog().get("project:proj-a:repo-fs").is_none());
        assert_eq!(state.mcp_server_views().len(), 1);
        assert_eq!(state.mcp_server_views()[0].id, "global:personal-docs");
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

    #[test]
    fn switching_projects_isolates_turns_handoff_and_restores_prior_project() {
        let mut state = AgentHubState::new();
        state.sync_project(Some("proj-a"));
        let session_a = state.session_id.clone();
        let secret = concat!("sk-", "abcdef1234567890abcdef1234567890");
        state.record_user_turn(&format!("Segredo A {secret}"));
        let active_a = state
            .begin_assistant_turn("")
            .expect("begin active turn in proj-a");
        assert!(state.append_active_turn_chunk(&active_a, "Resposta A"));
        assert!(state.has_active_turn());
        assert_eq!(state.active_turn_id(), Some(active_a.turn_id));
        let handoff_a = state.build_sanitized_handoff(Lang::PtBr);
        assert!(handoff_a.contains("Resposta A"));
        assert!(!handoff_a.contains(secret));
        assert!(state.summary_badge(Lang::PtBr).contains("2 turnos"));

        // Switch to Project B: distinct session, zero turns, cleared transient fields.
        state.sync_project(Some("proj-b"));
        assert_ne!(state.session_id, session_a);
        assert_eq!(state.turn_count(), 0);
        assert_eq!(state.active_turn_id(), None);
        assert!(!state.has_active_turn());
        assert_eq!(state.last_handoff_preview, None);
        assert!(state.summary_badge(Lang::PtBr).contains("0 turnos"));

        state.record_user_turn("Prompt B");
        let handoff_b = state.build_sanitized_handoff(Lang::PtBr);
        assert!(handoff_b.contains("Prompt B"));
        assert!(!handoff_b.contains("Resposta A"));
        assert!(!handoff_b.contains("Segredo A"));

        // Same-project sync is a no-op and preserves last_handoff_preview.
        state.sync_project(Some("  proj-b  "));
        assert!(state.last_handoff_preview.is_some());
        assert_eq!(state.turn_count(), 1);

        // Completing Project A's active turn while on Project B updates only Project A.
        assert!(state.complete_active_turn(&active_a, "Resposta A"));
        assert_eq!(state.turn_count(), 1);

        // Switching back to Project A restores Project A's turns without Project B's turns.
        state.sync_project(Some("proj-a"));
        assert_eq!(state.session_id, session_a);
        assert_eq!(state.turn_count(), 2);
        assert_eq!(state.active_turn_id(), None);
        assert!(!state.has_active_turn());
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
        assert!(state.summary_badge(Lang::PtBr).contains("3 turnos"));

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

    #[test]
    fn project_sync_isolates_sessions_turns_and_handoff_previews() {
        let mut state = AgentHubState::new();
        state.record_user_turn("Prompt global");
        let global_handoff = state.build_sanitized_handoff(Lang::PtBr);
        assert!(global_handoff.contains("Prompt global"));
        assert!(state.last_handoff_preview.is_some());

        // Switching to project A isolates turns and clears the stale handoff preview.
        state.sync_project(Some("proj-a"));
        assert_eq!(state.project_key, "proj-a");
        assert_eq!(state.session_id, "project:proj-a");
        assert_eq!(state.turn_count(), 0);
        assert!(state.last_handoff_preview.is_none());

        state.record_user_turn("Prompt do projeto A");
        state.record_assistant_turn("Resposta do projeto A");
        let handoff_a = state.build_sanitized_handoff(Lang::PtBr);
        assert!(handoff_a.contains("Prompt do projeto A"));
        assert!(handoff_a.contains("Resposta do projeto A"));
        assert!(!handoff_a.contains("Prompt global"));
        assert!(state.last_handoff_preview.is_some());

        // Switching to project B isolates from project A and clears preview.
        state.sync_project(Some("proj-b"));
        assert_eq!(state.project_key, "proj-b");
        assert_eq!(state.session_id, "project:proj-b");
        assert_eq!(state.turn_count(), 0);
        assert!(state.last_handoff_preview.is_none());

        state.record_user_turn("Prompt do projeto B");
        let handoff_b = state.build_sanitized_handoff(Lang::PtBr);
        assert!(handoff_b.contains("Prompt do projeto B"));
        assert!(!handoff_b.contains("Prompt do projeto A"));
        assert!(!handoff_b.contains("Prompt global"));

        // Switching back to project A restores its prior turns and clears project B's preview.
        state.sync_project(Some("proj-a"));
        assert_eq!(state.session_id, "project:proj-a");
        assert_eq!(state.turn_count(), 2);
        let proj_a_turns: Vec<String> = state
            .with_turns(|turns| turns.iter().map(|t| t.content.clone()).collect())
            .unwrap_or_default();
        assert_eq!(
            proj_a_turns,
            vec![
                "Prompt do projeto A".to_owned(),
                "Resposta do projeto A".to_owned(),
            ]
        );
        assert!(state.last_handoff_preview.is_none());

        // Whitespace-only project key normalizes to global and restores global turns.
        state.sync_project(Some("   "));
        assert_eq!(state.project_key, "global");
        assert_eq!(state.session_id, "project:global");
        assert_eq!(state.turn_count(), 1);
        let global_turns: Vec<String> = state
            .with_turns(|turns| turns.iter().map(|t| t.content.clone()).collect())
            .unwrap_or_default();
        assert_eq!(global_turns, vec!["Prompt global".to_owned()]);
        assert!(state.last_handoff_preview.is_none());

        // Re-syncing the same project is a no-op and preserves turns and preview.
        let _ = state.build_sanitized_handoff(Lang::PtBr);
        state.sync_project(None);
        assert_eq!(state.turn_count(), 1);
        assert!(state.last_handoff_preview.is_some());
    }

    #[test]
    fn late_assistant_turn_routes_to_originating_project_session() {
        let mut state = AgentHubState::new();
        state.sync_project(Some("proj-a"));
        state.record_user_turn("Pergunta de A");
        let active_handle = state
            .begin_assistant_turn("")
            .expect("begin active assistant turn in proj-a");
        assert!(state.has_active_turn());

        // User switches to project B before the assistant reply streams and completes.
        state.sync_project(Some("proj-b"));
        assert!(!state.has_active_turn());
        assert!(state.append_active_turn_chunk(&active_handle, "Resposta "));
        assert!(state.complete_active_turn(&active_handle, "Resposta tardia de A"));

        // Project B must remain clean.
        assert_eq!(state.turn_count(), 0);
        let handoff_b = state.build_sanitized_handoff(Lang::PtBr);
        assert!(!handoff_b.contains("Resposta tardia de A"));

        // Switching back to project A shows both the prompt and the routed reply.
        state.sync_project(Some("proj-a"));
        assert!(!state.has_active_turn());
        assert_eq!(state.turn_count(), 2);
        let proj_a_turns: Vec<(TurnState, String)> = state
            .with_turns(|turns| turns.iter().map(|t| (t.state, t.content.clone())).collect())
            .unwrap_or_default();
        assert_eq!(
            proj_a_turns,
            vec![
                (TurnState::Completed, "Pergunta de A".to_owned()),
                (TurnState::Completed, "Resposta tardia de A".to_owned()),
            ]
        );
    }

    #[test]
    fn active_turn_fail_and_cross_project_cancel_update_originating_session_only() {
        let mut state = AgentHubState::new();
        state.sync_project(Some("proj-a"));
        state.record_user_turn("Prompt A1");
        let failing_handle = state.begin_assistant_turn("").expect("begin failing turn");
        assert!(state.append_active_turn_chunk(&failing_handle, "partial"));
        assert!(state.fail_active_turn(&failing_handle));
        assert!(!state.has_active_turn());
        assert!(!state.append_active_turn_chunk(&failing_handle, "late"));

        // Start a second active turn in proj-a, switch to proj-b, and cancel proj-a's turn.
        let active_handle = state
            .begin_assistant_turn("")
            .expect("begin second active turn");
        state.sync_project(Some("proj-b"));
        assert!(!state.has_active_turn());
        assert!(state.cancel_turn_in_session(&active_handle.session_id, active_handle.turn_id));
        assert!(!state.cancel_turn_in_session(&active_handle.session_id, active_handle.turn_id));
        assert_eq!(state.turn_count(), 0);

        state.sync_project(Some("proj-a"));
        assert!(!state.has_active_turn());
        let states: Vec<TurnState> = state
            .with_turns(|turns| turns.iter().map(|t| t.state).collect())
            .unwrap_or_default();
        assert_eq!(
            states,
            vec![
                TurnState::Completed,
                TurnState::Failed,
                TurnState::Cancelled
            ]
        );
    }

    #[test]
    fn mcp_config_hydration_and_workspace_disable_persist_across_reloads_and_revoke_gate() {
        use promptlens_core::tools_mcp::{
            McpPermission, McpPermissionKey, McpServerConfig, McpServerOrigin, McpServerScope,
            McpTransport,
        };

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

        state.sync_project(Some("proj-a"));
        let make_workspace_srv = || {
            let mut srv = McpServerConfig::new(
                "project:proj-a:repo-fs",
                "repo-fs",
                McpTransport::LocalRestricted,
                "npx",
            );
            srv.scope = McpServerScope::Project("proj-a".to_owned());
            srv.origin = McpServerOrigin::WorkspaceDiscovery(".mcp.json".to_owned());
            srv
        };

        state.apply_workspace_mcp(WorkspaceMcpDiscovery {
            servers: vec![make_workspace_srv()],
            warnings: Vec::new(),
        });
        assert_eq!(state.mcp_server_count(), 2);
        assert!(!state.is_workspace_server_disabled("proj-a", "project:proj-a:repo-fs"));
        assert_eq!(
            state.mcp_server_views(),
            expected_views_from_catalog(&state)
        );

        // Grant permission on workspace server, then disable it -> revokes gate and decrements active count.
        let gate_key = McpPermissionKey::new("project:proj-a:repo-fs", "read_file", "proj-a");
        state
            .mcp_gate
            .set_permission(gate_key.clone(), McpPermission::AllowSession);
        assert!(state.mcp_gate.check_and_record(&gate_key, "before disable"));

        assert_eq!(
            state.toggle_workspace_mcp_server("project:proj-a:repo-fs"),
            Some(true)
        );
        assert!(state.is_workspace_server_disabled("proj-a", "project:proj-a:repo-fs"));
        assert_eq!(state.mcp_server_count(), 1);
        assert!(!state.mcp_gate.check_and_record(&gate_key, "after disable"));
        assert_eq!(
            state.mcp_server_views(),
            expected_views_from_catalog(&state)
        );
        assert!(state.mcp_server_views()[0].is_disabled);

        // Global servers cannot be toggled via workspace disable.
        assert_eq!(
            state.toggle_workspace_mcp_server("global:personal-docs"),
            None
        );

        // Reloading workspace servers must not re-enable disabled server.
        state.apply_workspace_mcp(WorkspaceMcpDiscovery {
            servers: vec![make_workspace_srv()],
            warnings: Vec::new(),
        });
        assert!(state.is_workspace_server_disabled("proj-a", "project:proj-a:repo-fs"));
        assert_eq!(state.mcp_server_count(), 1);
        assert_eq!(
            state.mcp_server_views(),
            expected_views_from_catalog(&state)
        );

        // Export -> hydrate into a fresh AgentHubState (simulating cold restart).
        let exported = state.export_mcp_config_store();
        assert_eq!(exported.global_servers.len(), 1);
        assert!(exported.is_workspace_server_disabled("proj-a", "project:proj-a:repo-fs"));

        let mut restarted = AgentHubState::new();
        restarted.hydrate_mcp_config(exported);
        assert!(restarted.mcp_catalog.get("global:personal-docs").is_some());
        assert_eq!(
            restarted.mcp_server_views(),
            expected_views_from_catalog(&restarted)
        );
        restarted.sync_project(Some("proj-a"));
        restarted.apply_workspace_mcp(WorkspaceMcpDiscovery {
            servers: vec![make_workspace_srv()],
            warnings: Vec::new(),
        });
        assert!(restarted.is_workspace_server_disabled("proj-a", "project:proj-a:repo-fs"));
        assert_eq!(restarted.mcp_server_count(), 1);
        assert_eq!(
            restarted.mcp_server_views(),
            expected_views_from_catalog(&restarted)
        );

        // Re-enabling clears the override and restores active count.
        assert_eq!(
            restarted.toggle_workspace_mcp_server("project:proj-a:repo-fs"),
            Some(false)
        );
        assert!(!restarted.is_workspace_server_disabled("proj-a", "project:proj-a:repo-fs"));
        assert_eq!(restarted.mcp_server_count(), 2);
        assert_eq!(
            restarted.mcp_server_views(),
            expected_views_from_catalog(&restarted)
        );
        assert!(!restarted.mcp_server_views()[0].is_disabled);
        assert!(
            restarted
                .export_mcp_config_store()
                .disabled_workspace_servers
                .is_empty()
        );
    }

    fn expected_views_from_catalog(state: &AgentHubState) -> Vec<McpServerView> {
        state
            .mcp_servers()
            .into_iter()
            .map(|server| McpServerView {
                id: server.id.clone(),
                name: server.name.clone(),
                transport: server.transport,
                scope: server.scope.clone(),
                origin_label: server.origin.display_label(),
                redacted_preview: server.redacted_detail_preview(),
                is_disabled: state.is_mcp_server_disabled(server),
                state: state
                    .mcp_catalog
                    .state(&server.id)
                    .unwrap_or(McpServerState::Disabled),
                is_connecting: state.mcp_connecting.contains(&server.id),
                last_error: state.mcp_errors.get(&server.id).cloned(),
                tools: state.mcp_catalog.discovered_tools(&server.id).to_vec(),
                tools_expanded: state.mcp_tools_expanded.contains(&server.id),
            })
            .collect()
    }

    #[test]
    fn mcp_server_views_stay_synced_sorted_and_redacted_across_mutations() {
        let mut state = AgentHubState::new();
        assert!(state.mcp_server_views().is_empty());

        // 1. Global import with mixed casing and placeholder/header fields.
        let report = state.import_global_mcp_json(
            r#"{
                "mcpServers": {
                    "zeta-docs": {
                        "url": "https://docs.example.com/mcp",
                        "headers": { "Authorization": "Bearer ${DOCS_TOKEN}" }
                    },
                    "Alpha-CLI": {
                        "command": "npx",
                        "args": ["-y", "@modelcontextprotocol/server-filesystem", "/workspace"],
                        "env": { "API_KEY": "${MY_API_KEY}" },
                        "envFile": ".env.local"
                    }
                }
            }"#,
            "/home/user/claude_desktop_config.json",
        );
        assert_eq!(report.imported.len(), 2);
        assert_eq!(
            state.mcp_server_views(),
            expected_views_from_catalog(&state)
        );
        let ids: Vec<&str> = state
            .mcp_server_views()
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        assert_eq!(ids, vec!["global:Alpha-CLI", "global:zeta-docs"]);
        assert_eq!(
            state.mcp_server_views()[0].origin_label,
            "claude_desktop_config.json"
        );
        assert_eq!(
            state.mcp_server_views()[0].transport,
            McpTransport::LocalRestricted
        );
        assert_eq!(state.mcp_server_views()[0].scope, McpServerScope::Global);
        assert_eq!(
            state.mcp_server_views()[1].transport,
            McpTransport::HttpsRemote
        );

        // 2. Workspace discovery adds project-scoped servers sorted before global ones,
        //    and preserves exact redacted origin_label & redacted_preview.
        state.sync_project(Some("proj-alpha"));
        let secret = concat!("sk-", "1234567890abcdef1234567890abcdef");
        let mut ws_b = McpServerConfig::new(
            "project:proj-alpha:beta-tools",
            "Beta-Tools",
            McpTransport::HttpsRemote,
            "https://beta.example.com/mcp",
        );
        ws_b.scope = McpServerScope::Project("proj-alpha".to_owned());
        ws_b.origin = McpServerOrigin::WorkspaceDiscovery(format!(".mcp-{secret}.json"));
        ws_b.headers
            .insert("X-Tenant".to_owned(), "acme".to_owned());

        let mut ws_a = McpServerConfig::new(
            "project:proj-alpha:aardvark",
            "aardvark",
            McpTransport::LocalRestricted,
            "uvx",
        );
        ws_a.scope = McpServerScope::Project("proj-alpha".to_owned());
        ws_a.origin = McpServerOrigin::WorkspaceDiscovery(".mcp.json".to_owned());
        ws_a.args = vec!["mcp-server-git".to_owned(), "--repository".to_owned()];

        state.apply_workspace_mcp(WorkspaceMcpDiscovery {
            servers: vec![ws_b, ws_a],
            warnings: Vec::new(),
        });
        assert_eq!(
            state.mcp_server_views(),
            expected_views_from_catalog(&state)
        );
        let ids: Vec<&str> = state
            .mcp_server_views()
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "project:proj-alpha:aardvark",
                "project:proj-alpha:beta-tools",
                "global:Alpha-CLI",
                "global:zeta-docs",
            ]
        );
        assert!(!state.mcp_server_views()[1].origin_label.contains(secret));

        // 3. Project switch clears project-scoped rows via clear_project_mcp while keeping globals.
        state.sync_project(Some("proj-beta"));
        assert_eq!(
            state.mcp_server_views(),
            expected_views_from_catalog(&state)
        );
        let ids: Vec<&str> = state
            .mcp_server_views()
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        assert_eq!(ids, vec!["global:Alpha-CLI", "global:zeta-docs"]);

        // 4. Removing a non-existent server is a no-op; removing an existing server updates cache.
        assert!(!state.remove_mcp_server("global:missing"));
        assert_eq!(state.mcp_server_views().len(), 2);
        assert!(state.remove_mcp_server("global:Alpha-CLI"));
        assert_eq!(
            state.mcp_server_views(),
            expected_views_from_catalog(&state)
        );
        let ids: Vec<&str> = state
            .mcp_server_views()
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        assert_eq!(ids, vec!["global:zeta-docs"]);
    }

    #[test]
    fn mcp_server_views_repeated_reads_outperform_uncached_formatting() {
        use std::hint::black_box;
        use std::time::Instant;

        let mut state = AgentHubState::new();
        state.sync_project(Some("bench-proj"));

        let mut workspace_servers = Vec::new();
        for idx in 0..24 {
            let mut srv = McpServerConfig::new(
                format!("project:bench-proj:srv-{idx:02}"),
                format!("Server-{idx:02}"),
                if idx % 2 == 0 {
                    McpTransport::LocalRestricted
                } else {
                    McpTransport::HttpsRemote
                },
                if idx % 2 == 0 {
                    "npx".to_owned()
                } else {
                    format!("https://mcp-{idx}.example.com/v1")
                },
            );
            srv.scope = McpServerScope::Project("bench-proj".to_owned());
            srv.origin = McpServerOrigin::WorkspaceDiscovery(".mcp.json".to_owned());
            srv.args = vec![
                "-y".to_owned(),
                format!("@org/mcp-tool-{idx}"),
                "--mode=readonly".to_owned(),
            ];
            srv.env
                .insert("SERVICE_TOKEN".to_owned(), "${SERVICE_TOKEN}".to_owned());
            srv.headers.insert(
                "Authorization".to_owned(),
                "Bearer ${AUTH_TOKEN}".to_owned(),
            );
            srv.env_file = Some(".env.local".to_owned());
            workspace_servers.push(srv);
        }
        state.apply_workspace_mcp(WorkspaceMcpDiscovery {
            servers: workspace_servers,
            warnings: Vec::new(),
        });
        assert_eq!(state.mcp_server_views().len(), 24);
        assert_eq!(
            state.mcp_server_views(),
            expected_views_from_catalog(&state)
        );

        const FRAMES: usize = 200;

        let uncached_start = Instant::now();
        let mut uncached_bytes = 0usize;
        for _ in 0..FRAMES {
            for server in state.mcp_servers() {
                uncached_bytes += black_box(server.origin.display_label()).len();
                uncached_bytes += black_box(server.redacted_detail_preview()).len();
            }
        }
        let uncached_elapsed = uncached_start.elapsed();

        let cached_start = Instant::now();
        let mut cached_bytes = 0usize;
        for _ in 0..FRAMES {
            for view in state.mcp_server_views() {
                cached_bytes += black_box(view.origin_label.as_str()).len();
                cached_bytes += black_box(view.redacted_preview.as_str()).len();
            }
        }
        let cached_elapsed = cached_start.elapsed();

        assert_eq!(cached_bytes, uncached_bytes);
        assert!(
            cached_elapsed < uncached_elapsed,
            "expected cached reads ({cached_elapsed:?}) to be faster than uncached formatting ({uncached_elapsed:?})"
        );
    }

    #[test]
    fn mcp_live_connection_lifecycle_updates_views_redacts_errors_and_toggles_tools() {
        let mut state = AgentHubState::new();
        let report = state.import_global_mcp_json(
            r#"{
                "mcpServers": {
                    "docs": { "url": "https://docs.example.com/mcp" }
                }
            }"#,
            "claude.json",
        );
        assert_eq!(report.imported.len(), 1);
        let id = "global:docs";

        // 1. Connecting state clears previous errors and marks is_connecting.
        assert!(state.mark_mcp_connecting(id));
        let view = &state.mcp_server_views()[0];
        assert!(view.is_connecting);
        assert!(view.last_error.is_none());

        // 2. Discovery ok transitions to Connected and populates tools.
        let tools = vec![
            McpToolDescriptor {
                name: "search_docs".to_owned(),
                description: "Search documentation".to_owned(),
                is_write_operation: false,
            },
            McpToolDescriptor {
                name: "edit_doc".to_owned(),
                description: "Edit doc".to_owned(),
                is_write_operation: true,
            },
        ];
        assert!(state.apply_mcp_discovery_ok(id, tools.clone()));
        assert_eq!(state.mcp_connected_count(), 1);
        assert_eq!(state.mcp_discovered_tool_count(), 2);
        let view = &state.mcp_server_views()[0];
        assert!(!view.is_connecting);
        assert_eq!(view.state, McpServerState::Connected);
        assert_eq!(view.tools, tools);
        assert!(!view.tools_expanded);

        // 3. Toggle tools expansion flips tools_expanded.
        assert!(state.toggle_mcp_tools_expanded(id));
        assert!(state.mcp_server_views()[0].tools_expanded);

        // 4. Discovery error stores redacted error and sets Error state.
        let secret = concat!("sk-", "1234567890abcdefghijklmnop");
        assert!(state.apply_mcp_discovery_err(id, &format!("auth failed with {secret}")));
        let view = &state.mcp_server_views()[0];
        assert_eq!(view.state, McpServerState::Error);
        assert!(!view.is_connecting);
        let err = view.last_error.as_deref().unwrap();
        assert!(!err.contains(secret), "error must redact secrets: {err}");

        // 5. Disconnect clears tools, error, and resets to Disabled.
        assert!(state.apply_mcp_disconnected(id));
        assert_eq!(state.mcp_connected_count(), 0);
        assert_eq!(state.mcp_discovered_tool_count(), 0);
        let view = &state.mcp_server_views()[0];
        assert_eq!(view.state, McpServerState::Disabled);
        assert!(view.last_error.is_none());
        assert!(view.tools.is_empty());
    }

    #[test]
    fn hydrate_mcp_config_clears_connected_and_tool_counts_for_removed_or_renamed_global_server() {
        let mut state = AgentHubState::new();
        let report = state.import_global_mcp_json(
            r#"{
                "mcpServers": {
                    "docs": { "url": "https://docs.example.com/mcp" }
                }
            }"#,
            "claude.json",
        );
        assert_eq!(report.imported.len(), 1);

        let tools = vec![
            McpToolDescriptor {
                name: "search_docs".to_owned(),
                description: "Search documentation".to_owned(),
                is_write_operation: false,
            },
            McpToolDescriptor {
                name: "edit_doc".to_owned(),
                description: "Edit doc".to_owned(),
                is_write_operation: true,
            },
        ];
        assert!(state.apply_mcp_discovery_ok("global:docs", tools));
        assert_eq!(state.mcp_connected_count(), 1);
        assert_eq!(state.mcp_discovered_tool_count(), 2);

        // Renaming the global server via hydrate_mcp_config drops stale state and tool counts.
        let mut renamed = McpServerConfig::new(
            "global:docs-v2",
            "docs-v2",
            McpTransport::HttpsRemote,
            "https://docs.example.com/mcp",
        );
        renamed.scope = McpServerScope::Global;
        state.hydrate_mcp_config(McpConfigStore {
            global_servers: vec![renamed],
            disabled_workspace_servers: BTreeMap::new(),
        });
        assert!(state.mcp_catalog.get("global:docs").is_none());
        assert_eq!(state.mcp_catalog.state("global:docs"), None);
        assert!(state.mcp_catalog.discovered_tools("global:docs").is_empty());
        assert!(state.mcp_catalog.get("global:docs-v2").is_some());
        assert_eq!(state.mcp_connected_count(), 0);
        assert_eq!(state.mcp_discovered_tool_count(), 0);
        assert_eq!(
            state.mcp_server_views(),
            expected_views_from_catalog(&state)
        );

        // Connecting the renamed server and then removing all global servers resets counts to zero.
        assert!(state.apply_mcp_discovery_ok(
            "global:docs-v2",
            vec![McpToolDescriptor {
                name: "read_doc".to_owned(),
                description: "Read doc".to_owned(),
                is_write_operation: false,
            }],
        ));
        assert_eq!(state.mcp_connected_count(), 1);
        assert_eq!(state.mcp_discovered_tool_count(), 1);

        state.hydrate_mcp_config(McpConfigStore::default());
        assert_eq!(state.mcp_server_count(), 0);
        assert_eq!(state.mcp_connected_count(), 0);
        assert_eq!(state.mcp_discovered_tool_count(), 0);
        assert_eq!(state.mcp_catalog.state("global:docs-v2"), None);
        assert!(
            state
                .mcp_catalog
                .discovered_tools("global:docs-v2")
                .is_empty()
        );
        assert!(state.mcp_server_views().is_empty());
    }

    #[test]
    fn visible_sub_tabs_exclude_unwired_tabs() {
        assert_eq!(
            AgentSubTab::ALL,
            [
                AgentSubTab::Session,
                AgentSubTab::Memory,
                AgentSubTab::Tools
            ]
        );
        let mut state = AgentHubState::new();
        state.set_sub_tab(AgentSubTab::Memory);
        assert_eq!(state.sub_tab, AgentSubTab::Memory);
        state.set_sub_tab(AgentSubTab::Tools);
        assert_eq!(state.sub_tab, AgentSubTab::Tools);
        // Hidden/unwired tabs normalize back to Session.
        state.set_sub_tab(AgentSubTab::Accounts);
        assert_eq!(state.sub_tab, AgentSubTab::Session);
        state.set_sub_tab(AgentSubTab::Workspace);
        assert_eq!(state.sub_tab, AgentSubTab::Session);
    }

    #[test]
    fn private_mode_blocks_turn_recording_and_preserves_prior_turns() {
        let mut state = AgentHubState::new();
        state.record_user_turn("Non-private prompt before toggle");
        state.record_assistant_turn("Non-private reply before toggle");
        assert_eq!(state.turn_count(), 2);

        assert!(state.toggle_private_mode());
        state.record_user_turn("Sensitive private prompt");
        state.record_assistant_turn("Sensitive private reply");
        assert!(state.begin_assistant_turn("streaming private").is_none());
        assert_eq!(
            state.turn_count(),
            2,
            "private_mode must not add user/assistant turns and must keep prior turns"
        );

        let handoff = state.build_sanitized_handoff(Lang::En);
        assert!(handoff.contains("Non-private prompt before toggle"));
        assert!(!handoff.contains("Sensitive private prompt"));
        assert!(!handoff.contains("Sensitive private reply"));

        // Toggling private_mode off resumes recording.
        assert!(!state.toggle_private_mode());
        state.record_user_turn("Prompt after private mode off");
        assert!(state.begin_assistant_turn("ok").is_some());
        assert_eq!(state.turn_count(), 4);
    }

    #[test]
    fn hydrate_mcp_config_resets_disabled_workspace_servers_and_counts_enabled() {
        let mut state = AgentHubState::new();
        let mut ws_srv = McpServerConfig::new(
            "ws-srv",
            "Workspace Server",
            McpTransport::HttpsRemote,
            "https://example.com/ws",
        );
        ws_srv.scope = McpServerScope::Project("proj-1".into());
        let global_srv = McpServerConfig::new(
            "global-srv",
            "Global Server",
            McpTransport::HttpsRemote,
            "https://example.com/global",
        );
        state.mcp_catalog.register(ws_srv).unwrap();
        state.mcp_catalog.register(global_srv.clone()).unwrap();
        state
            .mcp_catalog
            .update_discovered_tools(
                "ws-srv",
                vec![promptlens_core::tools_mcp::McpToolDescriptor {
                    name: "ws_tool".into(),
                    description: "workspace tool".into(),
                    is_write_operation: false,
                }],
                McpServerState::Connected,
            )
            .unwrap();
        assert_eq!(state.mcp_server_count(), 2);
        assert_eq!(state.mcp_connected_count(), 1);
        assert_eq!(state.mcp_discovered_tool_count(), 1);

        let mut disabled = std::collections::BTreeMap::new();
        disabled.insert(
            "proj-1".to_owned(),
            std::collections::BTreeSet::from(["ws-srv".to_owned()]),
        );
        state.hydrate_mcp_config(McpConfigStore {
            global_servers: vec![global_srv],
            disabled_workspace_servers: disabled,
        });

        assert_eq!(state.mcp_server_count(), 1);
        assert_eq!(state.mcp_connected_count(), 0);
        assert_eq!(state.mcp_discovered_tool_count(), 0);
        assert_eq!(
            state.mcp_catalog().state("ws-srv"),
            Some(McpServerState::Disabled)
        );
        assert!(state.mcp_catalog().discovered_tools("ws-srv").is_empty());
    }

    #[test]
    fn hydrate_mcp_config_returns_deduplicated_replaced_global_and_disabled_workspace_ids() {
        let mut state = AgentHubState::new();
        // Cold hydration with empty catalog returns no IDs to disconnect.
        let initial_global = McpServerConfig::new(
            "global:docs",
            "Docs",
            McpTransport::HttpsRemote,
            "https://docs.example.com/mcp",
        );
        let initial_stdio = McpServerConfig::new(
            "global:local",
            "Local",
            McpTransport::LocalRestricted,
            "npx -y @example/mcp",
        );
        let cold_disconnected = state.hydrate_mcp_config(McpConfigStore {
            global_servers: vec![initial_global.clone(), initial_stdio],
            disabled_workspace_servers: BTreeMap::new(),
        });
        assert!(cold_disconnected.is_empty());

        let mut ws_disabled = McpServerConfig::new(
            "ws:disabled",
            "Workspace Disabled",
            McpTransport::HttpsRemote,
            "https://ws.example.com/disabled",
        );
        ws_disabled.scope = McpServerScope::Project("proj-1".into());
        let mut ws_enabled = McpServerConfig::new(
            "ws:enabled",
            "Workspace Enabled",
            McpTransport::HttpsRemote,
            "https://ws.example.com/enabled",
        );
        ws_enabled.scope = McpServerScope::Project("proj-1".into());
        state.mcp_catalog.register(ws_disabled).unwrap();
        state.mcp_catalog.register(ws_enabled).unwrap();

        let mut disabled = BTreeMap::new();
        disabled.insert(
            "proj-1".to_owned(),
            BTreeSet::from(["ws:disabled".to_owned()]),
        );
        let disconnected = state.hydrate_mcp_config(McpConfigStore {
            global_servers: vec![initial_global],
            disabled_workspace_servers: disabled,
        });
        assert_eq!(
            disconnected,
            vec![
                "global:docs".to_owned(),
                "global:local".to_owned(),
                "ws:disabled".to_owned(),
            ]
        );
        // Verify uniqueness (no duplicates) and that enabled workspace servers are excluded.
        let unique: BTreeSet<&String> = disconnected.iter().collect();
        assert_eq!(unique.len(), disconnected.len());
        assert!(!disconnected.iter().any(|id| id == "ws:enabled"));
    }
}
