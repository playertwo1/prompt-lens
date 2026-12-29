//! Ligação entre a janela e o serviço de agentes, que vive o processo inteiro.

use super::*;
use promptlens_core::agent_hub::{AgentHub, HubConfig};

/// Junta rajadas de texto do modelo antes de redesenhar.
const AGENT_REPAINT_CADENCE: Duration = Duration::from_millis(33);

impl AppState {
    fn agent_config(&self) -> HubConfig {
        HubConfig {
            profiles: self.profiles.clone(),
            save_history: self.prefs.agent_history,
            retention_days: self.prefs.agent_retention_days,
            timeout: Duration::from_secs(self.settings.timeout_seconds.max(1)),
        }
    }

    /// Abre (ou reencontra) o serviço e passa a redesenhar a cada mudança dele.
    pub(super) fn open_agents(&mut self, cx: &mut Context<Self>) {
        let config = self.agent_config();
        self.run_bg(
            cx,
            move |backend| backend.agents(config),
            |state, hub, cx| {
                let Some(hub) = hub else {
                    state.agents_failed = true;
                    cx.notify();
                    return;
                };
                let mut bell = hub.subscribe();
                let shared_rules = Arc::clone(&state.shared_rules);
                hub.set_rules_provider(Arc::new(move || {
                    shared_rules
                        .read()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone()
                }));
                state.agents = Some(hub);
                // As escolhas podem ter mudado enquanto o serviço abria ou com a janela fechada.
                state.configure_agents();
                cx.notify();
                cx.spawn(async move |this, cx| {
                    while bell.changed().await.is_ok() {
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            return;
                        }
                        cx.background_executor().timer(AGENT_REPAINT_CADENCE).await;
                    }
                })
                .detach();
            },
        );
    }

    /// Repassa perfis, regras, consentimento, prazos e Client ID do GitHub ao serviço.
    pub(super) fn configure_agents(&self) {
        *self.shared_rules.write().unwrap_or_else(|e| e.into_inner()) = self.rules.clone();
        if let Some(hub) = &self.agents {
            hub.configure(self.agent_config());
            if let Some(sources) = hub.sources() {
                let effective = crate::agents::resolve_github_client_id(
                    self.prefs.github_oauth_client_id.as_deref(),
                    crate::agents::github_env_client_id().as_deref(),
                );
                sources.set_github_client_id(effective.as_deref());
            }
        }
    }

    pub fn agents(&self) -> Option<&Arc<AgentHub>> {
        self.agents.as_ref()
    }

    /// O serviço não pôde ser aberto nesta sessão.
    pub fn agents_failed(&self) -> bool {
        self.agents_failed
    }

    /// Perfil usado ao abrir uma conversa: o escolhido na janela ou o primeiro ligado.
    pub fn agent_profile(&self) -> Option<&Profile> {
        let enabled = || self.profiles.iter().filter(|p| p.enabled);
        self.active_profile_override
            .as_ref()
            .and_then(|id| enabled().find(|p| p.id == *id))
            .or_else(|| enabled().next())
    }
}
