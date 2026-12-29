//! Todas as execuções do enxame e o plano em montagem. Nada volta a rodar sozinho depois de reabrir o app.

use super::engine::{Persist, SourceCheck, SwarmEngine, SwarmServices};
use super::models::*;
use super::plan::validate_plan;
use super::private_debug;
use super::routine::{PILOT_ROUTINE_ID, RoutineSpec, pilot_routine};
use super::run::{SwarmRun, SwarmTaskStatus};
use super::store::SwarmStore;
use super::variant::{
    ResolvedProjectRoutine, RoutineVariant, RoutineVariantApplication, RoutineVariantError,
    apply_routine_variant, plan_matches_resolved_variant, resolve_project_routine, routine_digest,
    routine_variant_project_id,
};
use crate::remote::SourceAttachmentId;
use crate::storage::StorageError;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::watch;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Plano em montagem. Vive só na memória até a pessoa iniciar.
#[derive(Clone, PartialEq, Eq)]
pub struct SwarmDraft {
    pub plan: SwarmPlan,
    /// Conta da conversa de origem: mandar o contexto para outra conta pede consentimento.
    pub origin_account: Option<AccountRef>,
    pub is_private: bool,
    /// Contas aceitas para receber o contexto. Outra conta no plano pede de novo.
    pub consented: BTreeSet<AccountRef>,
    /// Anexos que ficaram de fora porque os dados sensíveis não puderam ser ocultados.
    pub left_out: Vec<String>,
}
private_debug!(SwarmDraft { plan, is_private });

impl SwarmDraft {
    /// Rascunho comum, sem conta de origem.
    pub fn new(plan: SwarmPlan) -> Self {
        Self {
            plan,
            origin_account: None,
            is_private: false,
            consented: BTreeSet::new(),
            left_out: Vec::new(),
        }
    }

    /// Contas que receberiam contexto vindo de outra conta ou repassado entre elas.
    pub fn transfers(&self) -> BTreeSet<AccountRef> {
        let accounts = self.plan.accounts();
        let foreign = self
            .origin_account
            .as_ref()
            .is_some_and(|origin| accounts.iter().any(|a| a != origin));
        if accounts.len() > 1 || foreign {
            accounts
        } else {
            BTreeSet::new()
        }
    }

    /// Falta a pessoa aceitar alguma conta?
    pub fn needs_consent(&self) -> bool {
        !self.transfers().is_subset(&self.consented)
    }
}

/// Motivo de o plano não ter começado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwarmStart {
    InvalidPlan,
    NeedsConsent,
    AccountUnavailable,
    SourceBlocked,
    MaskFailed,
    VariantConflict,
    VariantOutdated,
}

type BaseRoutineLookup = Arc<dyn Fn(&str) -> Option<RoutineSpec> + Send + Sync>;

struct Entry {
    engine: SwarmEngine,
    is_private: bool,
}

#[derive(Default)]
struct State {
    entries: BTreeMap<String, Entry>,
    draft: Option<SwarmDraft>,
    /// Variantes locais de rotina por projeto (S18), guardadas separadas das rotinas.
    variants: Vec<RoutineVariant>,
    /// Arquivo de variantes ilegível ou de versão mais nova: fica intacto e bloqueia gravações.
    variants_unreadable: bool,
    /// Variantes já foram lidas do disco pelo menos uma vez (via restore ou sob variant_lock).
    variants_loaded: bool,
    /// Fontes perdidas antes de as execuções guardadas serem lidas; o texto delas sai na leitura.
    dropped_early: HashSet<String>,
    /// Sequência monotônica de revogações de fontes (`drop_sources`).
    drop_seq: u64,
    /// Última sequência em que cada fonte foi revogada.
    dropped_at: HashMap<String, u64>,
    unreadable: usize,
    loaded: bool,
}

struct Inner {
    services: SwarmServices,
    store: Arc<dyn SwarmStore>,
    state: Mutex<State>,
    /// Serializa leituras iniciais e gravações do arquivo de variantes entre tarefas assíncronas.
    variant_lock: tokio::sync::Mutex<()>,
    base_routine: Mutex<BaseRoutineLookup>,
    /// Lido também na gravação, para uma execução apagada não voltar ao disco.
    deleted: Arc<Mutex<HashSet<String>>>,
}

/// Execuções do enxame, guardadas no aparelho menos as privadas. Clonar compartilha o mesmo conjunto.
#[derive(Clone)]
pub struct SwarmHub(Arc<Inner>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl SwarmHub {
    /// Hub vazio; [`Self::restore`] traz o que está guardado.
    pub fn new(services: SwarmServices, store: Arc<dyn SwarmStore>) -> Self {
        let default_base: BaseRoutineLookup =
            Arc::new(|id: &str| (id == PILOT_ROUTINE_ID).then(pilot_routine));
        Self(Arc::new(Inner {
            services,
            store,
            state: Mutex::default(),
            variant_lock: tokio::sync::Mutex::new(()),
            base_routine: Mutex::new(default_base),
            deleted: Arc::default(),
        }))
    }

    /// Define o resolvedor da rotina base atual (padrão: piloto embutido).
    pub fn set_base_routine(
        &self,
        lookup: impl Fn(&str) -> Option<RoutineSpec> + Send + Sync + 'static,
    ) {
        *lock(&self.0.base_routine) = Arc::new(lookup);
    }

    fn base_routine(&self, id: &str) -> Option<RoutineSpec> {
        let lookup = Arc::clone(&lock(&self.0.base_routine));
        lookup(id)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.0.state)
    }

    fn ring(&self) {
        self.0.services.bell.send_modify(|n| *n += 1);
    }

    /// Projeto aberto agora. Vale para retomar, repetir, responder, pedir outra rodada e atualizar o rascunho.
    pub fn set_project(&self, project: Option<SwarmProject>) {
        *lock(&self.0.services.project) = project.clone();
        self.set_draft_project(project);
    }

    /// Sincroniza o projeto do plano em montagem e recalcula a rotina pela decisão única do núcleo.
    pub fn set_draft_project(&self, project: Option<SwarmProject>) {
        let lookup = Arc::clone(&lock(&self.0.base_routine));
        let changed = {
            let mut state = self.state();
            let variants = state.variants.clone();
            if let Some(draft) = &mut state.draft {
                let next_id = project.as_ref().map(|p| p.id.as_str());
                let next_name = project.as_ref().map(|p| p.name.as_str());
                if draft.plan.project_id.as_deref() != next_id
                    || draft.plan.project_name.as_deref() != next_name
                {
                    draft.plan =
                        draft
                            .plan
                            .clone()
                            .with_project(project.as_ref(), &variants, |id| lookup(id));
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if changed {
            self.ring();
        }
    }

    /// Revisão que aumenta a cada mudança em qualquer execução, na lista ou no rascunho.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.0.services.bell.subscribe()
    }

    /// Revisão atual do sino do enxame sem bloquear motores individuais.
    pub fn revision(&self) -> u64 {
        *self.0.services.bell.borrow()
    }

    /// Verdadeiro se existe ao menos uma execução registrada no enxame.
    pub fn has_runs(&self) -> bool {
        !self.state().entries.is_empty()
    }

    /// Execuções, da mais recente para a mais antiga.
    pub fn runs(&self) -> Vec<Arc<SwarmRun>> {
        let mut runs: Vec<_> = self
            .state()
            .entries
            .values()
            .map(|e| e.engine.run())
            .collect();
        runs.sort_by_key(|r| std::cmp::Reverse(r.updated_at));
        runs
    }

    /// Uma execução.
    pub fn run(&self, id: &str) -> Option<Arc<SwarmRun>> {
        Some(self.engine(id)?.run())
    }

    /// Motor de uma execução, para pausar, retomar, cancelar, repetir, responder ou pedir outra rodada.
    pub fn engine(&self, id: &str) -> Option<SwarmEngine> {
        self.state().entries.get(id).map(|e| e.engine.clone())
    }

    /// A execução é privada e nunca vai ao disco?
    pub fn is_private(&self, id: &str) -> bool {
        self.state().entries.get(id).is_some_and(|e| e.is_private)
    }

    /// Execuções guardadas que esta versão não conseguiu ler. Continuam no aparelho.
    pub fn unreadable(&self) -> usize {
        self.state().unreadable
    }

    /// As execuções guardadas já foram lidas?
    pub fn loaded(&self) -> bool {
        self.state().loaded
    }

    /// Plano em montagem.
    pub fn draft(&self) -> Option<SwarmDraft> {
        self.state().draft.clone()
    }

    /// Troca ou descarta o plano em montagem.
    pub fn set_draft(&self, draft: Option<SwarmDraft>) {
        self.state().draft = draft;
        self.ring();
    }

    /// Altera o plano em montagem, se houver.
    pub fn edit_draft(&self, change: impl FnOnce(&mut SwarmDraft)) {
        if let Some(draft) = &mut self.state().draft {
            change(draft);
        }
        self.ring();
    }

    /// Variantes locais de rotina carregadas.
    pub fn variants(&self) -> Vec<RoutineVariant> {
        self.state().variants.clone()
    }

    /// O arquivo de variantes não pôde ser lido (corrompido ou versão mais nova)?
    pub fn variants_unreadable(&self) -> bool {
        self.state().variants_unreadable
    }

    /// Variante salva para `(routine_id, project_id)`, se houver.
    pub fn routine_variant(
        &self,
        routine_id: &str,
        project_id: Option<&str>,
    ) -> Option<RoutineVariant> {
        let project = project_id.filter(|p| !p.trim().is_empty())?;
        self.state()
            .variants
            .iter()
            .find(|v| v.routine == routine_id && v.project == project)
            .cloned()
    }

    /// Garante que as variantes do disco já foram carregadas (chamar apenas sob `variant_lock`).
    async fn ensure_variants_loaded_locked(&self) {
        if self.state().variants_loaded {
            return;
        }
        let variants_load = self.on_disk(|store| store.load_variants()).await;
        {
            let mut state = self.state();
            match variants_load {
                Ok(variants) => {
                    state.variants = variants;
                    state.variants_unreadable = false;
                }
                Err(_) => {
                    state.variants.clear();
                    state.variants_unreadable = true;
                }
            }
            state.variants_loaded = true;
        }
        self.ring();
    }

    /// Valida e salva uma variante de rotina (tudo ou nada). No modo privado nada vai ao disco.
    pub async fn save_routine_variant(
        &self,
        base: &RoutineSpec,
        variant: RoutineVariant,
        is_private: bool,
        subroutines: &BTreeMap<String, RoutineSpec>,
        max_calls_budget: Option<i32>,
    ) -> RoutineVariantApplication {
        if is_private {
            return apply_routine_variant(base, &variant, subroutines, max_calls_budget);
        }
        let _variant_guard = self.0.variant_lock.lock().await;
        self.ensure_variants_loaded_locked().await;
        if self.state().variants_unreadable {
            return RoutineVariantApplication::Rejected(vec![
                RoutineVariantError::VariantsUnreadable,
            ]);
        }
        let applied = apply_routine_variant(base, &variant, subroutines, max_calls_budget);
        let RoutineVariantApplication::Applied { ref spec, .. } = applied else {
            return applied;
        };
        let mut stored = variant;
        stored.version = base.version;
        stored.digest = routine_digest(base);
        stored.last_valid = Some(spec.clone());
        let next: Vec<RoutineVariant> = {
            let state = self.state();
            let mut list: Vec<RoutineVariant> = state
                .variants
                .iter()
                .filter(|v| !(v.routine == stored.routine && v.project == stored.project))
                .cloned()
                .collect();
            list.push(stored);
            list
        };
        let to_save = next.clone();
        match self
            .on_disk(move |store| store.save_variants(&to_save))
            .await
        {
            Ok(()) => {
                self.state().variants = next;
                self.ring();
                applied
            }
            Err(_) => {
                if self.on_disk(|store| store.load_variants()).await.is_err() {
                    self.state().variants_unreadable = true;
                    self.ring();
                    RoutineVariantApplication::Rejected(vec![
                        RoutineVariantError::VariantsUnreadable,
                    ])
                } else {
                    RoutineVariantApplication::Rejected(vec![RoutineVariantError::StorageFailed])
                }
            }
        }
    }

    /// Desfaz a variante do projeto. Execuções em curso mantêm seu próprio plano gravado.
    pub async fn delete_routine_variant(
        &self,
        routine_id: &str,
        project_id: &str,
    ) -> Result<(), StorageError> {
        let _variant_guard = self.0.variant_lock.lock().await;
        self.ensure_variants_loaded_locked().await;
        if self.state().variants_unreadable {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "arquivo de variantes ilegível ou de versão mais nova",
            )
            .into());
        }
        let (changed, next) = {
            let state = self.state();
            let next: Vec<RoutineVariant> = state
                .variants
                .iter()
                .filter(|v| !(v.routine == routine_id && v.project == project_id))
                .cloned()
                .collect();
            (next.len() != state.variants.len(), next)
        };
        if !changed {
            return Ok(());
        }
        let to_save = next.clone();
        match self
            .on_disk(move |store| store.save_variants(&to_save))
            .await
        {
            Ok(()) => {
                self.state().variants = next;
                self.ring();
                Ok(())
            }
            Err(err) => {
                if self.on_disk(|store| store.load_variants()).await.is_err() {
                    self.state().variants_unreadable = true;
                    self.ring();
                }
                Err(err)
            }
        }
    }

    /// Lê as execuções guardadas, sem enviar nada, e apaga as vencidas. Prazo zero guarda para sempre.
    pub async fn restore(&self, retention_days: u32) -> Result<(), StorageError> {
        let load = self.on_disk(|store| store.load()).await?;
        let limit = self.oldest_kept(retention_days);
        let mut expired = Vec::new();
        {
            let _variant_guard = self.0.variant_lock.lock().await;
            let variants_load = self.on_disk(|store| store.load_variants()).await;
            let mut state = self.state();
            let state = &mut *state;
            for run in load.runs {
                let id = run.id.clone();
                if run.updated_at < limit {
                    expired.push(id);
                    continue;
                }
                if state.entries.contains_key(&id) || lock(&self.0.deleted).contains(&id) {
                    continue;
                }
                let services = self.0.services.clone();
                let engine = SwarmEngine::restore(services, self.persist(false), run);
                engine.drop_context(|c| from_any(c, &state.dropped_early));
                let is_private = false;
                state.entries.insert(id, Entry { engine, is_private });
            }
            state.dropped_early.clear();
            state.unreadable = load.unreadable;
            match variants_load {
                Ok(variants) => {
                    state.variants = variants;
                    state.variants_unreadable = false;
                }
                Err(_) => {
                    state.variants.clear();
                    state.variants_unreadable = true;
                }
            }
            state.variants_loaded = true;
            state.loaded = true;
        }
        self.ring();
        self.on_disk(move |store| expired.iter().try_for_each(|id| store.delete(id)))
            .await
    }

    /// Instante da execução mais antiga que o prazo guarda.
    fn oldest_kept(&self, retention_days: u32) -> i64 {
        if retention_days == 0 {
            return i64::MIN;
        }
        (self.0.services.clock)() - i64::from(retention_days) * DAY_MS
    }

    fn expired(&self, retention_days: u32) -> Vec<String> {
        let limit = self.oldest_kept(retention_days);
        let state = self.state();
        let stored = state.entries.iter().filter(|(_, e)| !e.is_private);
        stored
            .filter(|(_, e)| {
                let run = e.engine.run();
                run.updated_at < limit && run.status != SwarmTaskStatus::Running
            })
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Quantas execuções este prazo apagaria. As que estão rodando e as privadas não contam.
    pub fn expired_count(&self, retention_days: u32) -> usize {
        self.expired(retention_days).len()
    }

    /// Apaga as execuções vencidas.
    pub async fn apply_retention(&self, retention_days: u32) -> Result<(), StorageError> {
        let mut result = Ok(());
        for id in self.expired(retention_days) {
            result = result.and(self.delete(&id).await);
        }
        result
    }

    /// Confere e inicia o plano em montagem. Devolve o id da execução.
    pub async fn start(&self) -> Result<String, SwarmStart> {
        // No runtime do enxame: quem chama pode estar em um executor sem tokio.
        let hub = self.clone();
        let task = self
            .0
            .services
            .runtime
            .spawn(async move { hub.start_draft().await });
        task.await.unwrap_or(Err(SwarmStart::MaskFailed))
    }

    async fn start_draft(&self) -> Result<String, SwarmStart> {
        let draft = self.draft().ok_or(SwarmStart::InvalidPlan)?;
        let (plan, redact) = (draft.plan.clone(), Arc::clone(&self.0.services.redact));
        let plan = self
            .blocking(move || masked(plan, &*redact))
            .await
            .flatten()
            .ok_or(SwarmStart::MaskFailed)?;

        let mut reapplied_variant: Option<(RoutineVariant, RoutineVariant)> = None;
        if let Some(routine) = plan.routine.as_ref()
            && routine.isolated_step_id.is_none()
        {
            let (variants, variants_unreadable) = {
                let state = self.state();
                (state.variants.clone(), state.variants_unreadable)
            };
            let base = self
                .base_routine(&routine.spec.id)
                .unwrap_or_else(|| routine.spec.clone());
            match resolve_project_routine(
                &base,
                &variants,
                routine_variant_project_id(&plan),
                &routine.subroutines,
                None,
            ) {
                ResolvedProjectRoutine::Conflict { .. } => {
                    return Err(SwarmStart::VariantConflict);
                }
                ResolvedProjectRoutine::WithVariant {
                    spec,
                    variant,
                    reapplied,
                } => {
                    if routine.variant_conflict {
                        return Err(SwarmStart::VariantConflict);
                    }
                    if !plan_matches_resolved_variant(&plan, &spec, &routine.subroutines) {
                        return Err(SwarmStart::VariantOutdated);
                    }
                    if reapplied
                        && !draft.is_private
                        && !variants_unreadable
                        && let Some(previous) = variants
                            .iter()
                            .find(|v| v.routine == variant.routine && v.project == variant.project)
                            .cloned()
                    {
                        reapplied_variant = Some((previous, variant));
                    }
                }
                ResolvedProjectRoutine::Base { .. } => {
                    if routine.variant_conflict {
                        return Err(SwarmStart::VariantConflict);
                    }
                }
            }
        }

        if !validate_plan(&plan).is_empty() {
            return Err(SwarmStart::InvalidPlan);
        }
        if draft.needs_consent() {
            return Err(SwarmStart::NeedsConsent);
        }
        let access = &self.0.services.access;
        if !plan.accounts().iter().all(|a| access.is_usable(a)) {
            return Err(SwarmStart::AccountUnavailable);
        }
        let ids: Vec<String> = plan.context.iter().map(|c| c.id.clone()).collect();
        if !ids.is_empty() && access.check_sources(&ids).await != SourceCheck::Ok {
            return Err(SwarmStart::SourceBlocked);
        }
        let id = {
            let mut state = self.state();
            // Dois toques no botão: só o primeiro encontra o plano que foi conferido.
            if state.draft.as_ref() != Some(&draft) {
                return Err(SwarmStart::InvalidPlan);
            }
            let is_private = draft.is_private;
            let services = self.0.services.clone();
            let engine = SwarmEngine::start(services, self.persist(is_private), plan)
                .map_err(|_| SwarmStart::InvalidPlan)?;
            state.draft = None;
            let id = engine.run().id.clone();
            state
                .entries
                .insert(id.clone(), Entry { engine, is_private });
            id
        };

        if let Some((previous, updated)) = reapplied_variant {
            let _variant_guard = self.0.variant_lock.lock().await;
            let next: Option<Vec<RoutineVariant>> = {
                let state = self.state();
                let still_unchanged = !state.variants_unreadable
                    && state
                        .variants
                        .iter()
                        .find(|v| v.routine == updated.routine && v.project == updated.project)
                        == Some(&previous);
                if still_unchanged {
                    let mut list: Vec<RoutineVariant> = state
                        .variants
                        .iter()
                        .filter(|v| !(v.routine == updated.routine && v.project == updated.project))
                        .cloned()
                        .collect();
                    list.push(updated);
                    Some(list)
                } else {
                    None
                }
            };
            if let Some(next) = next {
                let to_save = next.clone();
                if self
                    .on_disk(move |store| store.save_variants(&to_save))
                    .await
                    .is_ok()
                {
                    self.state().variants = next;
                }
            }
        }

        self.ring();
        Ok(id)
    }

    /// Para e apaga uma execução. Erro: ela saiu da lista, mas o arquivo ainda está no aparelho.
    pub async fn delete(&self, id: &str) -> Result<(), StorageError> {
        let Some(entry) = self.state().entries.remove(id) else {
            return Ok(());
        };
        lock(&self.0.deleted).insert(id.to_string());
        entry.engine.cancel();
        self.ring();
        if entry.is_private {
            return Ok(());
        }
        let id = id.to_string();
        self.on_disk(move |store| store.delete(&id)).await
    }

    /// O acesso a estas fontes acabou: o texto delas sai das execuções guardadas e do plano em montagem.
    pub fn drop_sources(&self, source_ids: &HashSet<String>) {
        let mut state = self.state();
        if !state.loaded {
            state.dropped_early.extend(source_ids.iter().cloned());
        }
        if !source_ids.is_empty() {
            state.drop_seq = state.drop_seq.saturating_add(1);
            let seq = state.drop_seq;
            for id in source_ids {
                state.dropped_at.insert(id.clone(), seq);
            }
        }
        for entry in state.entries.values() {
            entry.engine.drop_context(|c| from_any(c, source_ids));
        }
        if let Some(draft) = &mut state.draft {
            draft.plan.context.retain(|c| !from_any(&c.id, source_ids));
        }
        drop(state);
        self.ring();
    }

    /// Sequência atual de revogações de fontes.
    pub fn drop_seq(&self) -> u64 {
        self.state().drop_seq
    }

    /// Sequência atual e fontes revogadas após `cursor`.
    pub fn dropped_sources_since(&self, cursor: u64) -> (u64, HashSet<String>) {
        let state = self.state();
        if state.drop_seq <= cursor {
            return (state.drop_seq, HashSet::new());
        }
        let ids = state
            .dropped_at
            .iter()
            .filter(|&(_, &seq)| seq > cursor)
            .map(|(id, _)| id.clone())
            .collect();
        (state.drop_seq, ids)
    }

    fn persist(&self, is_private: bool) -> Persist {
        if is_private {
            return Arc::new(|_| true);
        }
        let store = Arc::clone(&self.0.store);
        let deleted = Arc::clone(&self.0.deleted);
        Arc::new(move |run| {
            let gone = || lock(&deleted).contains(&run.id);
            if gone() {
                return false;
            }
            let saved = store.save(run).is_ok();
            // Apagada enquanto gravava: o arquivo não pode ressuscitar.
            if gone() {
                let _ = store.delete(&run.id);
                return false;
            }
            saved
        })
    }

    /// Roda fora do executor. `None` se o trabalho não chegou ao fim.
    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        self.0.services.runtime.spawn_blocking(work).await.ok()
    }

    async fn on_disk<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn SwarmStore) -> Result<T, StorageError> + Send + 'static,
    ) -> Result<T, StorageError> {
        let store = Arc::clone(&self.0.store);
        self.blocking(move || work(&*store))
            .await
            .unwrap_or_else(|| Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into()))
    }
}

fn from_any(context_id: &str, sources: &HashSet<String>) -> bool {
    SourceAttachmentId::parse(context_id).is_some_and(|id| sources.contains(&id.source_id))
}

fn masked(mut plan: SwarmPlan, redact: &dyn Fn(&str) -> Option<String>) -> Option<SwarmPlan> {
    let mask = |text: &mut String| -> Option<()> {
        *text = redact(text.trim())?;
        Some(())
    };
    mask(&mut plan.goal)?;
    plan.criteria.iter_mut().try_for_each(mask)?;
    plan.criteria.retain(|c| !c.is_empty());
    for task in &mut plan.tasks {
        mask(&mut task.title)?;
        mask(&mut task.instructions)?;
    }
    for item in &mut plan.context {
        item.name = redact(&item.name)?;
        item.text = redact(&item.text)?;
    }
    if let Some(routine) = &mut plan.routine {
        let mut masked_inputs = std::collections::BTreeMap::new();
        for (k, v) in std::mem::take(&mut routine.input_values) {
            masked_inputs.insert(k, super::routine::mask_value(v, redact)?);
        }
        routine.input_values = masked_inputs;
    }
    Some(plan)
}
