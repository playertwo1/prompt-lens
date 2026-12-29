//! Um serviço por processo que liga conversas, skills, enxame e fontes aos provedores e ao disco.
//!
//! As janelas leem o estado e chamam ações daqui; fechar uma janela não interrompe pedido algum.
//! Nada é enviado nem repetido sem ação da pessoa.

mod history;
mod send;
#[cfg(test)]
mod tests;

pub use history::HistoryHealth;
pub use send::{SendError, payload_of};

use crate::agent_chat::{AccountRef, ChatStore};
use crate::context::CancellationToken;
use crate::context::secrets::redact_secrets;
use crate::fallback::{BoxFuture, ChainProfile, Completer};
use crate::presets::Profile;
use crate::remote::{
    ProjectSources, RandomSource, RemoteConfig, RemoteDeps, SourceAttachmentId, SourceCheck,
    SourceCipher, TokenVault,
};
use crate::rules::Rule;
use crate::skills::catalog::{
    DiskSkillFile, FILE_NAME as SKILLS_FILE, Skill, SkillCatalog, built_in,
};
use crate::skills::enhance::{
    SkillEnhanceError, SkillEnhanceRequest, SkillEnhanceResult, enhance_with_skills,
};
use crate::skills::sections::{
    self, DiskSectionFile, FILE_NAME as SECTIONS_FILE, SectionApplyResult, SectionPreviewResult,
    SectionRejection, SectionSaveOutcome, SkillSectionOverride, SkillSectionStore,
    SkillSectionStoreStatus,
};
use crate::skills::session::SkillState;
use crate::swarm::{
    CompleterAgent, SwarmAccess, SwarmEnhanceError, SwarmEnhanceRequest, SwarmEnhanceResult,
    SwarmFileStore, SwarmHub, SwarmServices, SwarmStart, build_swarm_enhance_prompt,
    enhance_with_swarm,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, Weak};
use std::time::Duration;
use tokio::sync::{Notify, watch};

/// Catálogo de skills em disco.
pub type Catalog = SkillCatalog<DiskSkillFile>;

/// Armazenamento de personalizações de seção em disco (S16).
pub type SectionStore = SkillSectionStore<DiskSectionFile>;

/// Chave de um perfil. Pode bloquear (cofre do sistema): roda fora do executor.
pub type KeyLookup = Arc<dyn Fn(&Profile) -> Option<String> + Send + Sync>;

/// Fornecedor de regras da biblioteca para a resolução das instruções da conversa (S15).
pub type RulesProvider = Arc<dyn Fn() -> Vec<Rule> + Send + Sync>;

/// O que a plataforma fornece.
pub struct HubDeps {
    /// Pasta de dados do app.
    pub dir: PathBuf,
    pub completer: Arc<dyn Completer>,
    pub keys: KeyLookup,
    pub remote: RemoteConfig,
    pub vault: Arc<dyn TokenVault>,
    pub cipher: Arc<dyn SourceCipher>,
    pub random: Arc<dyn RandomSource>,
}

/// Escolhas atuais da pessoa.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HubConfig {
    pub profiles: Vec<Profile>,
    /// A pessoa aceitou guardar conversas e execuções neste computador.
    pub save_history: bool,
    /// Prazo do que está parado, em dias. 0 guarda até apagar.
    pub retention_days: u32,
    pub timeout: Duration,
}

/// Trecho anexado ao próximo envio de uma conversa.
#[derive(Clone, PartialEq, Eq)]
pub struct DraftAttachment {
    /// [`SourceAttachmentId::encode`] quando veio de uma fonte remota.
    pub id: String,
    pub name: String,
    pub text: String,
}

/// O que está no campo de mensagem de uma conversa, igual em todas as janelas.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ChatDraft {
    pub text: String,
    pub attachments: Vec<DraftAttachment>,
}

/// O estado da skill foi gravado por uma versão mais nova e não pode ser alterado aqui.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillLocked;

/// Erro ao editar o estado de skill de uma conversa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillEditError {
    Locked,
    Missing,
}

/// Identidade de um perfil de modelo.
pub fn account_of(profile: &Profile) -> AccountRef {
    AccountRef::new(&profile.preset, &profile.id)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Escolhas e cofre, à parte do hub para o enxame e as fontes os lerem.
struct Accounts {
    config: RwLock<HubConfig>,
    keys: KeyLookup,
}

impl Accounts {
    fn config(&self) -> HubConfig {
        self.config
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn profile(&self, account: &AccountRef) -> Option<Profile> {
        self.config
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .profiles
            .iter()
            .find(|p| p.enabled && account_of(p) == *account)
            .cloned()
    }

    fn entry(&self, account: &AccountRef) -> Option<ChainProfile> {
        let profile = self.profile(account)?;
        let key = (self.keys)(&profile);
        Some(ChainProfile { profile, key })
    }
}

struct Access {
    accounts: Arc<Accounts>,
    sources: Option<ProjectSources>,
}

impl SwarmAccess for Access {
    fn is_usable(&self, account: &AccountRef) -> bool {
        self.accounts.profile(account).is_some()
    }

    fn check_sources<'a>(&'a self, context_ids: &'a [String]) -> BoxFuture<'a, SourceCheck> {
        Box::pin(check_sources(self.sources.as_ref(), context_ids))
    }
}

/// Sem o serviço de fontes, um trecho remoto não tem como ser conferido.
async fn check_sources(sources: Option<&ProjectSources>, ids: &[String]) -> SourceCheck {
    match sources {
        Some(sources) => sources.check(ids).await,
        None if ids.iter().any(|id| SourceAttachmentId::parse(id).is_some()) => {
            SourceCheck::Unconfirmed
        }
        None => SourceCheck::Ok,
    }
}

/// Estado e ações de agentes do processo.
pub struct AgentHub {
    accounts: Arc<Accounts>,
    completer: Arc<dyn Completer>,
    chat: ChatStore,
    catalog: Mutex<Catalog>,
    sections: Mutex<SectionStore>,
    rules_provider: RwLock<RulesProvider>,
    /// Estado vivo das skills: guarda também o "desfazer", que não vai para o disco.
    skills: Mutex<HashMap<String, SkillState>>,
    drafts: Mutex<HashMap<String, ChatDraft>>,
    swarm: SwarmHub,
    sources: Option<ProjectSources>,
    history: Mutex<history::History>,
    /// Pedidos na rede, pelo id do pedido.
    calls: Mutex<HashMap<String, CancellationToken>>,
    changes: watch::Sender<u64>,
    dirty: Arc<Notify>,
}

impl AgentHub {
    /// Abre os dados guardados. Bloqueia: chame fora da thread da interface.
    pub fn open(deps: HubDeps, config: HubConfig) -> Arc<Self> {
        let runtime = crate::runtime::shared();
        let hub = Arc::new_cyclic(|weak: &Weak<Self>| {
            let accounts = Arc::new(Accounts {
                config: RwLock::new(config.clone()),
                keys: deps.keys,
            });
            let blocked = weak.clone();
            let sources = ProjectSources::open(
                deps.remote,
                RemoteDeps {
                    data_dir: deps.dir.join("sources"),
                    vault: deps.vault,
                    cipher: deps.cipher,
                    random: deps.random,
                    on_blocked: Arc::new(move |ids| {
                        if let Some(hub) = blocked.upgrade() {
                            hub.drop_sources(ids);
                        }
                    }),
                },
            )
            .ok();
            let lookup = Arc::clone(&accounts);
            let agent = CompleterAgent::new(
                Arc::clone(&deps.completer),
                Arc::new(move |account| lookup.entry(account)),
                config.timeout,
            );
            let access = Access {
                accounts: Arc::clone(&accounts),
                sources: sources.clone(),
            };
            Self {
                accounts,
                completer: deps.completer,
                chat: ChatStore::new(),
                catalog: Mutex::new(SkillCatalog::load(
                    DiskSkillFile(deps.dir.join(SKILLS_FILE)),
                    redact_secrets,
                )),
                sections: Mutex::new(SkillSectionStore::load(
                    DiskSectionFile(deps.dir.join(SECTIONS_FILE)),
                    redact_secrets,
                )),
                rules_provider: RwLock::new(Arc::new(Vec::new)),
                skills: Mutex::default(),
                drafts: Mutex::default(),
                swarm: SwarmHub::new(
                    SwarmServices::new(Arc::new(agent), Arc::new(access)),
                    Arc::new(SwarmFileStore::new(deps.dir.join("swarm"))),
                ),
                sources,
                history: Mutex::new(history::History::new(&deps.dir)),
                calls: Mutex::default(),
                changes: watch::Sender::new(0),
                dirty: Arc::new(Notify::new()),
            }
        });
        hub.open_history(&config);
        let swarm = hub.swarm.clone();
        runtime.spawn(async move { swarm.restore(config.retention_days).await });
        hub.watch_swarm();
        hub.watch_history();
        hub
    }

    /// Aumenta a cada mudança que a tela precisa mostrar.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Conversas em memória. Para alterar, use [`Self::edit`].
    pub fn chat(&self) -> &ChatStore {
        &self.chat
    }

    /// Altera as conversas, avisa as janelas e agenda a gravação.
    pub fn edit<R>(&self, change: impl FnOnce(&ChatStore) -> R) -> R {
        let result = change(&self.chat);
        self.touch();
        result
    }

    pub fn swarm(&self) -> &SwarmHub {
        &self.swarm
    }

    /// Nulo só quando o cliente HTTP não pôde ser criado.
    pub fn sources(&self) -> Option<&ProjectSources> {
        self.sources.as_ref()
    }

    pub fn config(&self) -> HubConfig {
        self.accounts.config()
    }

    /// Lê ou altera o catálogo de skills. Importar e remover gravam em disco: fora da thread da interface.
    pub fn catalog<R>(&self, use_it: impl FnOnce(&mut Catalog) -> R) -> R {
        use_it(&mut lock(&self.catalog))
    }

    /// Liga o fornecedor de regras da biblioteca do app para a resolução de instruções das conversas (S15).
    pub fn set_rules_provider(&self, provider: RulesProvider) {
        *self
            .rules_provider
            .write()
            .unwrap_or_else(PoisonError::into_inner) = provider;
    }

    pub(super) fn rules(&self) -> Vec<Rule> {
        let provider = self
            .rules_provider
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        provider()
    }

    /// Avisa as janelas de uma mudança feita por fora, como uma skill importada ou uma fonte vinculada.
    pub fn ring(&self) {
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }

    fn touch(&self) {
        self.dirty.notify_one();
        self.ring();
    }

    /// Aplica as escolhas da pessoa. Um perfil removido ou desligado encerra os pedidos dele.
    pub fn configure(self: &Arc<Self>, config: HubConfig) {
        let before = self.accounts.config();
        if before == config {
            return;
        }
        let gone: Vec<AccountRef> = before
            .profiles
            .iter()
            .filter(|p| p.enabled)
            .map(account_of)
            .filter(|account| {
                !config
                    .profiles
                    .iter()
                    .any(|p| p.enabled && account_of(p) == *account)
            })
            .collect();
        let turned_on = config.save_history && !before.save_history;
        *self
            .accounts
            .config
            .write()
            .unwrap_or_else(PoisonError::into_inner) = config;
        for account in &gone {
            for request in self.chat.disconnect(account) {
                self.stop(&request);
            }
        }
        if turned_on {
            lock(&self.history).save_everything();
        }
        self.touch();
    }

    /// A conta pode ser usada agora?
    pub fn is_usable(&self, account: &AccountRef) -> bool {
        self.accounts.profile(account).is_some()
    }

    // --- Rascunhos ---

    pub fn draft(&self, conversation: &str) -> ChatDraft {
        lock(&self.drafts)
            .get(conversation)
            .cloned()
            .unwrap_or_default()
    }

    /// Altera o rascunho da conversa. Fica só na memória.
    pub fn edit_draft(&self, conversation: &str, change: impl FnOnce(&mut ChatDraft)) {
        {
            let mut drafts = lock(&self.drafts);
            let draft = drafts.entry(conversation.to_owned()).or_default();
            change(draft);
            if *draft == ChatDraft::default() {
                drafts.remove(conversation);
            }
        }
        self.ring();
    }

    /// Retira dos rascunhos e do enxame os trechos de fontes sem acesso.
    fn drop_sources(&self, ids: &BTreeSet<String>) {
        let lost = |id: &str| {
            SourceAttachmentId::parse(id).is_some_and(|attached| ids.contains(&attached.source_id))
        };
        for draft in lock(&self.drafts).values_mut() {
            draft.attachments.retain(|a| !lost(&a.id));
        }
        let ids: HashSet<String> = ids.iter().cloned().collect();
        self.swarm.drop_sources(&ids);
        self.ring();
    }

    // --- Skills ---

    /// Skill e decisões da conversa.
    pub fn skill(&self, conversation: &str) -> Result<SkillState, SkillLocked> {
        let skills = lock(&self.skills);
        if let Some(state) = skills.get(conversation) {
            return Ok(state.clone());
        }
        let saved = self.chat.get(conversation).and_then(|c| c.skill_state);
        saved.map_or_else(
            || Ok(SkillState::default()),
            |value| serde_json::from_value(value).map_err(|_| SkillLocked),
        )
    }

    /// Altera a skill da conversa sem chamar o modelo.
    pub fn edit_skill<R>(
        &self,
        conversation: &str,
        change: impl FnOnce(&mut SkillState, &Catalog) -> R,
    ) -> Result<R, SkillEditError> {
        let result = {
            let mut skills = lock(&self.skills);
            let mut state = if let Some(cached) = skills.get(conversation) {
                cached.clone()
            } else {
                let saved = self.chat.get(conversation).and_then(|c| c.skill_state);
                saved.map_or_else(
                    || Ok(SkillState::default()),
                    |value| serde_json::from_value(value).map_err(|_| SkillEditError::Locked),
                )?
            };
            let result = change(&mut state, &lock(&self.catalog));
            let saved = serde_json::to_value(&state).map_err(|_| SkillEditError::Locked)?;
            if self
                .chat
                .set_skill_state(conversation, Some(saved))
                .is_err()
            {
                skills.remove(conversation);
                return Err(SkillEditError::Missing);
            }
            skills.insert(conversation.to_owned(), state);
            result
        };
        self.touch();
        Ok(result)
    }

    // --- Seções personalizadas por projeto (S16) ---

    /// Situação do arquivo `skill-sections.json`.
    pub fn sections_status(&self) -> SkillSectionStoreStatus {
        lock(&self.sections).status()
    }

    /// Verdadeiro somente quando a conversa usa `planejar` e tem chave de projeto (nunca nome).
    pub fn can_customize_section(&self, conversation_id: &str) -> bool {
        let Some(conversation) = self.chat.get(conversation_id) else {
            return false;
        };
        if conversation
            .project_key
            .as_deref()
            .is_none_or(|key| key.trim().is_empty())
        {
            return false;
        }
        self.skill(conversation_id).is_ok_and(|state| {
            state
                .skill
                .as_ref()
                .is_some_and(|r| r.id == sections::ALLOWED_BASE)
        })
    }

    /// Personalização guardada para a conversa (ou só em memória se privada), se houver.
    pub fn section_override_for(&self, conversation_id: &str) -> Option<SkillSectionOverride> {
        if !self.can_customize_section(conversation_id) {
            return None;
        }
        let conversation = self.chat.get(conversation_id)?;
        lock(&self.sections).find_for_session(
            conversation_id,
            conversation.is_private(),
            sections::ALLOWED_BASE,
            sections::ALLOWED_ANCHOR,
            conversation.project_key.as_deref(),
        )
    }

    /// Estado resolvido da personalização da conversa frente ao roteiro base atual (S16).
    pub fn section_status_for(&self, conversation_id: &str) -> Option<SectionApplyResult> {
        if !self.can_customize_section(conversation_id) {
            return None;
        }
        let conversation = self.chat.get(conversation_id)?;
        let base = lock(&self.catalog).find(sections::ALLOWED_BASE)?.clone();
        let existing = lock(&self.sections).find_for_session(
            conversation_id,
            conversation.is_private(),
            sections::ALLOWED_BASE,
            sections::ALLOWED_ANCHOR,
            conversation.project_key.as_deref(),
        );
        Some(sections::apply(
            &base.id,
            &base.instructions,
            conversation.project_key.as_deref(),
            existing.as_ref(),
        ))
    }

    /// Prévia ao vivo da seção personalizada usando exatamente a mesma regra pura do envio.
    pub fn preview_section(
        &self,
        conversation_id: &str,
        replacement: &str,
    ) -> Option<SectionPreviewResult> {
        if !self.can_customize_section(conversation_id) {
            return None;
        }
        let conversation = self.chat.get(conversation_id)?;
        let base = lock(&self.catalog).find(sections::ALLOWED_BASE)?.clone();
        Some(sections::preview(
            &base,
            conversation.project_key.as_deref(),
            replacement,
            sections::ALLOWED_ANCHOR,
        ))
    }

    /// Salva a personalização da seção de saída para o projeto da conversa (ou só na sessão privada).
    /// Bloqueia em disco quando não é privada: chame fora da thread da interface.
    pub fn save_section_override(
        &self,
        conversation_id: &str,
        replacement: &str,
    ) -> SectionSaveOutcome {
        let Some(conversation) = self.chat.get(conversation_id) else {
            return SectionSaveOutcome::Rejected(SectionRejection::MissingProject);
        };
        let Ok(state) = self.skill(conversation_id) else {
            return SectionSaveOutcome::Rejected(SectionRejection::UnauthorizedTarget);
        };
        let Some(skill_id) = state.skill.as_ref().map(|r| r.id.as_str()) else {
            return SectionSaveOutcome::Rejected(SectionRejection::UnauthorizedTarget);
        };
        let base = lock(&self.catalog).find(skill_id).cloned();
        let Some(base) = base else {
            return SectionSaveOutcome::Rejected(SectionRejection::UnauthorizedTarget);
        };
        let outcome = lock(&self.sections).save_for_session(
            conversation_id,
            conversation.is_private(),
            &base,
            sections::ALLOWED_ANCHOR,
            conversation.project_key.as_deref(),
            replacement,
        );
        self.ring();
        outcome
    }

    /// Descarta a personalização e restaura a seção original (ou limpa só na sessão privada).
    /// Bloqueia em disco quando não é privada: chame fora da thread da interface.
    pub fn restore_section_original(&self, conversation_id: &str) -> SectionSaveOutcome {
        let Some(conversation) = self.chat.get(conversation_id) else {
            return SectionSaveOutcome::Rejected(SectionRejection::MissingProject);
        };
        let outcome = lock(&self.sections).remove_for_session(
            conversation_id,
            conversation.is_private(),
            sections::ALLOWED_BASE,
            sections::ALLOWED_ANCHOR,
            conversation.project_key.as_deref(),
        );
        self.ring();
        outcome
    }

    // --- Enxame ---

    /// Inicia o plano em montagem. Sem a escolha de guardar, a execução fica só na memória.
    pub async fn start_swarm(&self) -> Result<String, SwarmStart> {
        if !self.accounts.config().save_history {
            self.swarm.edit_draft(|draft| draft.is_private = true);
        }
        self.swarm.start().await
    }

    /// Gera um prompt de Enxame com IA, tentando as contas habilitadas na ordem até uma responder.
    /// Sem conta ativa ou se todas falharem, devolve erro: nunca um molde fixo.
    pub async fn enhance_with_swarm(
        &self,
        req: &SwarmEnhanceRequest,
        cancel: &CancellationToken,
    ) -> Result<SwarmEnhanceResult, SwarmEnhanceError> {
        // Pedido inválido falha antes de abrir o cofre de chaves.
        build_swarm_enhance_prompt(req)?;
        let HubConfig {
            profiles, timeout, ..
        } = self.accounts.config();
        let mut last_error = SwarmEnhanceError::NoProvider;
        for profile in profiles.into_iter().filter(|p| p.enabled) {
            if cancel.is_cancelled() {
                return Err(SwarmEnhanceError::Cancelled);
            }
            let accounts = Arc::clone(&self.accounts);
            let entry = tokio::task::spawn_blocking(move || accounts.entry(&account_of(&profile)))
                .await
                .ok()
                .flatten();
            if entry.is_none() {
                continue;
            }
            match enhance_with_swarm(
                req,
                self.completer.as_ref(),
                entry.as_ref(),
                timeout,
                cancel,
            )
            .await
            {
                Err(error) if error != SwarmEnhanceError::Cancelled => last_error = error,
                done => return done,
            }
        }
        Err(last_error)
    }

    /// Gera ou aprimora um prompt dinamicamente usando Skills (embutidas e importadas).
    /// Tenta as contas habilitadas na ordem até uma responder.
    /// **Sem fallback silencioso para texto fixo:** sem conta ativa ou em erro, retorna `Err`.
    pub async fn enhance_with_skills(
        &self,
        req: &SkillEnhanceRequest,
        cancel: &CancellationToken,
    ) -> Result<SkillEnhanceResult, SkillEnhanceError> {
        let catalog: Vec<Skill> = {
            let guard = lock(&self.catalog);
            built_in()
                .iter()
                .chain(guard.imported().iter())
                .cloned()
                .collect()
        };
        let HubConfig {
            profiles, timeout, ..
        } = self.accounts.config();
        let completer = Some(self.completer.as_ref());
        let mut last_error: Option<SkillEnhanceError> = None;
        for profile in profiles.into_iter().filter(|p| p.enabled) {
            if cancel.is_cancelled() {
                return Err(SkillEnhanceError::Cancelled);
            }
            let accounts = Arc::clone(&self.accounts);
            let entry = tokio::task::spawn_blocking(move || accounts.entry(&account_of(&profile)))
                .await
                .ok()
                .flatten();
            if entry.is_none() {
                continue;
            }
            match enhance_with_skills(req, &catalog, completer, entry.as_ref(), timeout, cancel)
                .await
            {
                Ok(result) => return Ok(result),
                Err(SkillEnhanceError::Cancelled) => return Err(SkillEnhanceError::Cancelled),
                Err(
                    err @ (SkillEnhanceError::EmptyRequest | SkillEnhanceError::MissingSkill(_)),
                ) => {
                    return Err(err);
                }
                Err(err) => last_error = Some(err),
            }
        }
        Err(last_error.unwrap_or(SkillEnhanceError::NoProvider))
    }

    fn watch_swarm(self: &Arc<Self>) {
        let (weak, mut bell) = (Arc::downgrade(self), self.swarm.subscribe());
        crate::runtime::shared().spawn(async move {
            while bell.changed().await.is_ok() {
                let Some(hub) = weak.upgrade() else { return };
                hub.ring();
            }
        });
    }
}
