use super::*;

/// Base selecionada no painel "Ver alterações" (Original, versão da sessão ou histórico SQLite).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CompareBase {
    #[default]
    Original,
    Undo(usize),
    History(i64),
}

/// Eixo de variação na comparação A/B inline (dois modelos, dois estilos ou duas estruturas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AbCompareMode {
    #[default]
    Models,
    Style,
    Structure,
}

/// Identificador de slot na comparação A/B inline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbSlotId {
    A,
    B,
}

/// Fase individual de cada variante em uma comparação A/B paralela.
#[derive(Debug, Clone, PartialEq)]
pub enum AbSlotPhase {
    Gathering,
    Streaming(StreamingState),
    Done {
        enhanced: Box<Enhanced>,
        raw_model: Option<String>,
        assertion_report: Option<OutputAssertionReport>,
    },
    Failed {
        message: String,
        primary_class: Option<ErrorClass>,
        failed_profile_id: Option<String>,
    },
    Cancelled,
}

impl AbSlotPhase {
    pub fn failed(message: impl Into<String>) -> Self {
        Self::Failed {
            message: message.into(),
            primary_class: None,
            failed_profile_id: None,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self, Self::Gathering | Self::Streaming(_))
    }
}

pub(crate) fn classify_ab_slot_failure(
    lang: Lang,
    error: &promptlens_core::pipeline::EnhanceError,
    labels: &HashMap<String, String>,
    fallback_profile_id: Option<&str>,
) -> AbSlotPhase {
    match super::enhance::classify_enhance_failure(lang, error, labels, fallback_profile_id) {
        super::enhance::ClassifiedFailure::Cancelled => AbSlotPhase::Cancelled,
        super::enhance::ClassifiedFailure::Failed {
            message,
            primary_class,
            failed_profile_id,
        } => AbSlotPhase::Failed {
            message,
            primary_class,
            failed_profile_id,
        },
    }
}

struct AbSlotWatchers<H> {
    generation: u64,
    slot_id: AbSlotId,
    slot_cancel: CancellationToken,
    stream_rx: promptlens_core::stream::StreamReceiver,
    handle: H,
    block: ContextBlock,
    original_prompt: String,
    quick: QuickSel,
}

fn spawn_ab_slot_watchers<H, E>(
    this: gpui::WeakEntity<AppState>,
    cx: &gpui::AsyncApp,
    args: AbSlotWatchers<H>,
) where
    H: std::future::Future<Output = Result<RunOutcome, E>> + 'static,
    E: std::fmt::Display,
{
    let AbSlotWatchers {
        generation,
        slot_id,
        slot_cancel,
        stream_rx,
        handle,
        block,
        original_prompt,
        quick,
    } = args;

    let stream_this = this.clone();
    let stream_cancel = slot_cancel.clone();
    cx.spawn(async move |cx| {
        let executor = cx.background_executor().clone();
        drive_stream_consumer(
            stream_rx,
            stream_cancel.clone(),
            |dur| executor.timer(dur),
            |action| {
                if stream_cancel.is_cancelled() {
                    return false;
                }
                match action {
                    StreamConsumerAction::Batch(batch) => stream_this
                        .update(cx, |state, cx| {
                            if state.apply_ab_stream_events(generation, slot_id, &batch) {
                                cx.notify();
                            }
                            state
                                .ab_compare
                                .as_ref()
                                .is_some_and(|ab| ab.generation == generation)
                        })
                        .unwrap_or(false),
                    StreamConsumerAction::IdleTick => stream_this
                        .update(cx, |state, cx| {
                            let active = state.ab_compare.as_ref().is_some_and(|ab| {
                                ab.generation == generation
                                    && matches!(ab.slot(slot_id).phase, AbSlotPhase::Streaming(_))
                            });
                            if active {
                                cx.notify();
                            }
                            active
                        })
                        .unwrap_or(false),
                }
            },
        )
        .await;
    })
    .detach();

    cx.spawn(async move |cx| {
        let outcome = handle.await;
        if slot_cancel.is_cancelled() {
            return;
        }
        let _ = this.update(cx, |state, cx| match outcome {
            Ok(outcome) => state.finish_ab_slot(
                generation,
                slot_id,
                outcome,
                &block,
                original_prompt,
                quick,
                cx,
            ),
            Err(error) => {
                if let Some(ab) = &mut state.ab_compare
                    && ab.generation == generation
                {
                    ab.slot_mut(slot_id).phase = AbSlotPhase::failed(error.to_string());
                    cx.notify();
                }
            }
        });
    })
    .detach();
}

/// Estado de um dos dois slots (A ou B) em execução paralela.
#[derive(Debug, Clone)]
pub struct AbSlot {
    pub slot: AbSlotId,
    pub profile_id: String,
    pub label: String,
    pub variant_label: String,
    pub quick: QuickSel,
    pub phase: AbSlotPhase,
    pub cancel: CancellationToken,
}

/// Estado completo de uma execução A/B ativa no Workbench (Melhorar).
#[derive(Debug, Clone)]
pub struct AbCompareState {
    pub generation: u64,
    pub mode: AbCompareMode,
    pub original_prompt: String,
    pub sent_prompt: String,
    pub slot_a: AbSlot,
    pub slot_b: AbSlot,
    pub adopted: Option<AbSlotId>,
    pub secrets: usize,
    pub masked_labels: Vec<String>,
    pub redactions: Vec<RedactionGroup>,
    pub dropped_attachments: Vec<DroppedAttachment>,
    pub gather_cancel: CancellationToken,
    pub prepared: Option<Arc<PreparedAbJob>>,
    pub context_block: Option<ContextBlock>,
    pub assertions: OutputAssertions,
    pub origins: Vec<InstructionOrigin>,
    pub skill_label: Option<String>,
    pub swarm_label: Option<String>,
}

impl AbCompareState {
    pub fn is_busy(&self) -> bool {
        self.slot_a.phase.busy() || self.slot_b.phase.busy()
    }

    pub fn slot(&self, id: AbSlotId) -> &AbSlot {
        match id {
            AbSlotId::A => &self.slot_a,
            AbSlotId::B => &self.slot_b,
        }
    }

    pub fn slot_mut(&mut self, id: AbSlotId) -> &mut AbSlot {
        match id {
            AbSlotId::A => &mut self.slot_a,
            AbSlotId::B => &mut self.slot_b,
        }
    }
}

impl AppState {
    /// Resolve o par efetivo `(Modelo A, Modelo B)` para comparação A/B inline.
    pub fn effective_ab_models(&self) -> (Option<String>, Option<String>) {
        let valid = |id: &Option<String>| {
            id.as_deref()
                .filter(|target| self.profiles.iter().any(|p| p.enabled && p.id == *target))
                .map(str::to_string)
        };
        let model_a = valid(&self.ab_model_a)
            .or_else(|| {
                self.active_profile_id()
                    .filter(|target| self.profiles.iter().any(|p| p.enabled && p.id == *target))
                    .map(str::to_string)
            })
            .or_else(|| {
                self.profiles
                    .iter()
                    .find(|p| p.enabled)
                    .map(|p| p.id.clone())
            });
        let model_b = valid(&self.ab_model_b).or_else(|| {
            self.profiles
                .iter()
                .find(|p| p.enabled && Some(p.id.as_str()) != model_a.as_deref())
                .map(|p| p.id.clone())
        });
        (model_a, model_b)
    }

    /// Rótulo curto de um perfil pelo ID (para exibir nos seletores de Modelo A / Modelo B).
    pub fn ab_model_label(&self, profile_id: Option<&str>) -> Option<String> {
        let id = profile_id?;
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.label.split(" (").next().unwrap_or(&p.label).to_string())
    }

    /// Atualiza o eixo de comparação A/B (`Models`, `Style`, `Structure`).
    pub fn set_ab_mode(&mut self, mode: AbCompareMode, cx: &mut Context<Self>) {
        if self.ab_mode != mode {
            self.ab_mode = mode;
            cx.notify();
        }
    }

    /// Resolve o modelo único efetivo para comparações por Estilo ou Estrutura.
    pub fn effective_ab_single_model(&self) -> Option<String> {
        self.active_profile_id()
            .filter(|target| self.profiles.iter().any(|p| p.enabled && p.id == *target))
            .map(str::to_string)
            .or_else(|| self.effective_ab_models().0)
    }

    /// Estilos elegíveis para comparação A/B (oculta `Style::Custom` sem instruções personalizadas).
    pub fn ab_available_styles(&self) -> Vec<Style> {
        let (_, custom_instructions) = self.resolve_active_style_and_custom();
        let has_custom = !custom_instructions.trim().is_empty();
        Style::ALL
            .iter()
            .copied()
            .filter(|st| *st != Style::Custom || has_custom)
            .collect()
    }

    /// Resolve o par efetivo `(Estilo A, Estilo B)` para comparação A/B por estilo.
    pub fn effective_ab_styles(&self) -> (Option<Style>, Option<Style>) {
        let styles = self.ab_available_styles();
        let valid = |s: Option<Style>| s.filter(|target| styles.contains(target));
        let style_a = valid(self.ab_style_a)
            .or_else(|| valid(Style::parse(&self.settings.style)))
            .or_else(|| styles.first().copied());
        let style_b = valid(self.ab_style_b)
            .or_else(|| styles.iter().copied().find(|st| Some(*st) != style_a))
            .or(style_a);
        (style_a, style_b)
    }

    /// Resolve o par efetivo `(Estrutura A, Estrutura B)` para comparação A/B por estrutura.
    pub fn effective_ab_structures(&self) -> (Option<Structure>, Option<Structure>) {
        let all = self.all_structures();
        let find = |id: &Option<String>| {
            id.as_deref()
                .and_then(|target| all.iter().find(|s| s.id == target).cloned())
        };
        let struct_a = find(&self.ab_struct_a)
            .or_else(|| find(&self.settings.structure_id))
            .or_else(|| all.first().cloned());
        let struct_b = find(&self.ab_struct_b)
            .or_else(|| {
                all.iter()
                    .find(|s| Some(s.id.as_str()) != struct_a.as_ref().map(|a| a.id.as_str()))
                    .cloned()
            })
            .or_else(|| struct_a.clone());
        (struct_a, struct_b)
    }

    /// Atualiza as asserções determinísticas de saída usadas na próxima comparação A/B.
    pub fn set_ab_assertions(&mut self, assertions: OutputAssertions, cx: &mut Context<Self>) {
        self.ab_assertions = assertions.sanitize();
        self.ab_assertions_case_id = None;
        cx.notify();
    }

    /// Seleciona um `EvalCase` existente como preset de asserções de saída para o A/B (`None` limpa).
    pub fn select_ab_assertion_case(&mut self, case_id: Option<String>, cx: &mut Context<Self>) {
        match case_id {
            Some(id) => {
                if let Some(case) = self.eval_cases.iter().find(|c| c.id == id) {
                    self.ab_assertions = case.output_assertions.clone().sanitize();
                    self.ab_assertions_case_id = Some(id);
                }
            }
            None => {
                self.ab_assertions = OutputAssertions::default();
                self.ab_assertions_case_id = None;
            }
        }
        cx.notify();
    }

    /// Atualiza o modelo escolhido para o slot A ou B.
    pub fn set_ab_model(&mut self, slot: AbSlotId, profile_id: String, cx: &mut Context<Self>) {
        match slot {
            AbSlotId::A => self.ab_model_a = Some(profile_id),
            AbSlotId::B => self.ab_model_b = Some(profile_id),
        }
        cx.notify();
    }

    /// Atualiza o estilo escolhido para o slot A ou B.
    pub fn set_ab_style(&mut self, slot: AbSlotId, style: Style, cx: &mut Context<Self>) {
        match slot {
            AbSlotId::A => self.ab_style_a = Some(style),
            AbSlotId::B => self.ab_style_b = Some(style),
        }
        cx.notify();
    }

    /// Atualiza a estrutura escolhida para o slot A ou B.
    pub fn set_ab_structure(
        &mut self,
        slot: AbSlotId,
        structure_id: String,
        cx: &mut Context<Self>,
    ) {
        match slot {
            AbSlotId::A => self.ab_struct_a = Some(structure_id),
            AbSlotId::B => self.ab_struct_b = Some(structure_id),
        }
        cx.notify();
    }

    /// `true` quando há uma comparação A/B em execução (coleta ou streaming).
    pub fn ab_compare_busy(&self) -> bool {
        self.ab_compare
            .as_ref()
            .is_some_and(AbCompareState::is_busy)
    }

    /// `true` quando uma melhoria única ou qualquer slot A/B está em execução.
    pub fn is_enhance_or_ab_busy(&self) -> bool {
        self.phase.busy() || self.ab_compare_busy()
    }

    /// `true` quando os pré-requisitos do eixo ativo (`Models`, `Style` ou `Structure`) estão prontos.
    pub fn can_start_ab_compare(&self) -> bool {
        if self.is_enhance_or_ab_busy() {
            return false;
        }
        match self.ab_mode {
            AbCompareMode::Models => {
                let (a, b) = self.effective_ab_models();
                a.is_some() && b.is_some()
            }
            AbCompareMode::Style => {
                let (a, b) = self.effective_ab_styles();
                self.effective_ab_single_model().is_some() && a.is_some() && b.is_some()
            }
            AbCompareMode::Structure => {
                let (a, b) = self.effective_ab_structures();
                self.effective_ab_single_model().is_some() && a.is_some() && b.is_some()
            }
        }
    }

    /// Rótulo compacto da diretiva de Skills ativa para exibir na barra superior do A/B.
    pub fn active_skill_directive_label(&self) -> Option<String> {
        use promptlens_core::skills::enhance::SkillSelectionMode;

        let detail = match &self.improve_skill_mode {
            SkillSelectionMode::Off => return None,
            SkillSelectionMode::Auto => tx(self.lang, "ui.skills_gen_mode_auto").to_string(),
            SkillSelectionMode::Manual(id) => self.resolve_skill_title(id),
            SkillSelectionMode::Combined(ids) => {
                if ids.is_empty() {
                    return None;
                }
                ids.iter()
                    .map(|id| self.resolve_skill_title(id))
                    .collect::<Vec<_>>()
                    .join(" + ")
            }
        };
        Some(format!(
            "{} {detail}",
            tx(self.lang, "ui.skills_improve_label")
        ))
    }

    fn resolve_skill_title(&self, id: &str) -> String {
        use promptlens_core::skills::catalog::built_in;

        let lang = self.lang;
        self.agents
            .as_ref()
            .and_then(|hub| {
                hub.catalog(|c| {
                    built_in()
                        .iter()
                        .chain(c.imported().iter())
                        .find(|sk| sk.id == id)
                        .map(|sk| sk.title(lang).to_string())
                })
            })
            .or_else(|| {
                built_in()
                    .iter()
                    .find(|sk| sk.id == id)
                    .map(|sk| sk.title(lang).to_string())
            })
            .unwrap_or_else(|| id.to_string())
    }

    /// Rótulo compacto da diretiva de Enxame ativa para exibir na barra superior do A/B.
    pub fn active_swarm_directive_label(&self) -> Option<String> {
        use crate::views::swarm::template_title_key;
        use promptlens_core::swarm::SwarmSelectionMode;

        let detail = match &self.improve_swarm_mode {
            SwarmSelectionMode::Off => return None,
            SwarmSelectionMode::Auto => tx(self.lang, "ui.swarm_mode_auto").to_string(),
            SwarmSelectionMode::Manual(id) => tx(self.lang, template_title_key(*id)).to_string(),
            SwarmSelectionMode::Combined(ids) => {
                if ids.is_empty() {
                    return None;
                }
                ids.iter()
                    .map(|id| tx(self.lang, template_title_key(*id)))
                    .collect::<Vec<_>>()
                    .join(" + ")
            }
        };
        Some(format!(
            "{} {detail}",
            tx(self.lang, "ui.swarm_improve_label")
        ))
    }

    /// Inicia comparação A/B paralela: coleta contexto e mascara segredos uma única vez,
    /// depois dispara Slot A e Slot B em paralelo no runtime Tokio compartilhado.
    pub fn start_ab_compare(&mut self, prompt: String, cx: &mut Context<Self>) {
        if self.is_enhance_or_ab_busy() {
            return;
        }
        if prompt.trim().is_empty() {
            let text = tx(self.lang, "ui.empty_prompt").to_string();
            self.notify_user(text, cx);
            return;
        }
        let Some(backend) = self.backend.clone() else {
            let text = tx(self.lang, "ui.loading").to_string();
            self.notify_user(text, cx);
            return;
        };

        let (skill_directive, swarm_directive) = match self.resolve_improve_directives() {
            Ok(directives) => directives,
            Err(err) => {
                self.notify_user(err, cx);
                return;
            }
        };

        let mode = self.ab_mode;
        let (base_style, custom_instructions) = self.resolve_active_style_and_custom();
        let (
            model_a,
            model_b,
            style_a,
            style_b,
            structure_a,
            structure_b,
            quick_a,
            quick_b,
            variant_label_a,
            variant_label_b,
        ) = match mode {
            AbCompareMode::Models => {
                let (Some(model_a), Some(model_b)) = self.effective_ab_models() else {
                    let text = tx(self.lang, "improve.ab_need_two_models").to_string();
                    self.notify_user(text, cx);
                    return;
                };
                let quick = self.quick.clone();
                let structure = match &quick {
                    QuickSel::Structure(id) => find_structure(id, &self.structures),
                    _ => None,
                };
                let style = match &quick {
                    QuickSel::Style(s) => *s,
                    QuickSel::CustomStyle(_) => Style::Custom,
                    _ => base_style,
                };
                let variant_label = if let Some(st) = &structure {
                    crate::views::shared::structure_label(self.lang, &st.id, &st.label)
                } else if let QuickSel::CustomStyle(id) = &quick
                    && let Some(cs) = self.settings.custom_styles.iter().find(|c| c.id == *id)
                {
                    cs.name.clone()
                } else {
                    tx(self.lang, crate::views::shared::style_key(style)).to_string()
                };
                (
                    model_a,
                    model_b,
                    style,
                    style,
                    structure.clone(),
                    structure,
                    quick.clone(),
                    quick,
                    variant_label.clone(),
                    variant_label,
                )
            }
            AbCompareMode::Style => {
                let Some(model) = self.effective_ab_single_model() else {
                    let text = tx(self.lang, "improve.ab_need_one_model").to_string();
                    self.notify_user(text, cx);
                    return;
                };
                let (Some(style_a), Some(style_b)) = self.effective_ab_styles() else {
                    return;
                };
                let label_a = tx(self.lang, crate::views::shared::style_key(style_a)).to_string();
                let label_b = tx(self.lang, crate::views::shared::style_key(style_b)).to_string();
                (
                    model.clone(),
                    model,
                    style_a,
                    style_b,
                    None,
                    None,
                    QuickSel::Style(style_a),
                    QuickSel::Style(style_b),
                    label_a,
                    label_b,
                )
            }
            AbCompareMode::Structure => {
                let Some(model) = self.effective_ab_single_model() else {
                    let text = tx(self.lang, "improve.ab_need_one_model").to_string();
                    self.notify_user(text, cx);
                    return;
                };
                let (Some(struct_a), Some(struct_b)) = self.effective_ab_structures() else {
                    return;
                };
                let label_a =
                    crate::views::shared::structure_label(self.lang, &struct_a.id, &struct_a.label);
                let label_b =
                    crate::views::shared::structure_label(self.lang, &struct_b.id, &struct_b.label);
                let quick_a = QuickSel::Structure(struct_a.id.clone());
                let quick_b = QuickSel::Structure(struct_b.id.clone());
                (
                    model.clone(),
                    model,
                    base_style,
                    base_style,
                    Some(struct_a),
                    Some(struct_b),
                    quick_a,
                    quick_b,
                    label_a,
                    label_b,
                )
            }
        };

        let label_a = self
            .profiles
            .iter()
            .find(|p| p.id == model_a)
            .map_or_else(|| model_a.clone(), |p| p.label.clone());
        let label_b = self
            .profiles
            .iter()
            .find(|p| p.id == model_b)
            .map_or_else(|| model_b.clone(), |p| p.label.clone());

        let skill_label = self.active_skill_directive_label();
        let swarm_label = self.active_swarm_directive_label();

        self.enhance_gen = self.enhance_gen.wrapping_add(1);
        let generation = self.enhance_gen;
        let gather_cancel = CancellationToken::new();
        let cancel_a = CancellationToken::new();
        let cancel_b = CancellationToken::new();

        let ab_origins = self.record_previewed_origins(&prompt);

        self.ab_compare = Some(AbCompareState {
            generation,
            mode,
            original_prompt: prompt.clone(),
            sent_prompt: prompt.clone(),
            slot_a: AbSlot {
                slot: AbSlotId::A,
                profile_id: model_a.clone(),
                label: label_a,
                variant_label: variant_label_a,
                quick: quick_a.clone(),
                phase: AbSlotPhase::Gathering,
                cancel: cancel_a.clone(),
            },
            slot_b: AbSlot {
                slot: AbSlotId::B,
                profile_id: model_b.clone(),
                label: label_b,
                variant_label: variant_label_b,
                quick: quick_b.clone(),
                phase: AbSlotPhase::Gathering,
                cancel: cancel_b.clone(),
            },
            adopted: None,
            secrets: 0,
            masked_labels: Vec::new(),
            redactions: Vec::new(),
            dropped_attachments: Vec::new(),
            gather_cancel: gather_cancel.clone(),
            prepared: None,
            context_block: None,
            assertions: self.ab_assertions.clone().sanitize(),
            origins: ab_origins,
            skill_label,
            swarm_label,
        });

        let live_vars_gen = self.live_vars_gen;
        let request = self.context_request(&prompt);
        let preview = self.cached_preview_for(&prompt, request.root.as_deref(), false);
        let excluded = self.excluded.clone();
        let url_mention_items = self.ready_url_mention_items();
        let project_key = self.project_key();
        let rules = applicable_rules(&self.rules, &request.workspace_name, project_key.as_deref());
        let (var_root, var_workspace) = (request.root.clone(), request.workspace_name.clone());
        let (settings, prefs, profiles, clis, attachments) = (
            self.settings.clone(),
            self.prefs.clone(),
            self.profiles.clone(),
            self.clis.clone(),
            self.attachments.clone(),
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let gathered = match preview {
                Some(block) => Ok(block),
                None => {
                    backend
                        .engine
                        .gather_async(request, gather_cancel.clone())
                        .await
                }
            };
            let Ok(mut block) = gathered else {
                let _ = this.update(cx, |state, cx| {
                    if let Some(ab) = &mut state.ab_compare
                        && ab.generation == generation
                    {
                        if ab.slot_a.phase.busy() {
                            ab.slot_a.phase = AbSlotPhase::Cancelled;
                        }
                        if ab.slot_b.phase.busy() {
                            ab.slot_b.phase = AbSlotPhase::Cancelled;
                        }
                        cx.notify();
                    }
                });
                return;
            };

            for item in url_mention_items {
                if !block.items.iter().any(|existing| existing.id == item.id) {
                    block.items.push(item);
                }
            }
            filter_preview(&mut block, &excluded);

            let wants_clipboard = mentions_clipboard(&prompt)
                || rules.iter().any(|r| mentions_clipboard(r))
                || structure_a
                    .as_ref()
                    .is_some_and(super::enhance::structure_mentions_clipboard)
                || structure_b
                    .as_ref()
                    .is_some_and(super::enhance::structure_mentions_clipboard);
            let Some(vars) = super::enhance::resolve_live_variables(
                &this,
                cx,
                wants_clipboard,
                var_root,
                var_workspace,
                live_vars_gen,
                |state| {
                    state
                        .ab_compare
                        .as_ref()
                        .is_some_and(|ab| ab.generation == generation)
                },
            )
            .await
            else {
                return;
            };

            let rules = expand_all(&rules, &vars);
            let structure_a = structure_a.map(|s| expand_structure(&s, &vars));
            let structure_b = structure_b.map(|s| expand_structure(&s, &vars));
            let ab_job = AbRunJob {
                backend: backend.clone(),
                prompt: expand(&prompt, &vars),
                context: block.clone(),
                slot_a: AbSlotSpec {
                    profile_id: model_a,
                    style: style_a,
                    structure: structure_a,
                },
                slot_b: AbSlotSpec {
                    profile_id: model_b,
                    style: style_b,
                    structure: structure_b,
                },
                target: settings.optimization_target,
                agent: settings.agent.clone(),
                output_language: settings.output_language.clone(),
                custom_instructions,
                rules,
                skill_directive,
                swarm_directive,
                attachments,
                mask_secrets: prefs.mask_secrets,
                profiles,
                clis,
                fallback_on: settings.fallback_on,
                timeout_s: settings.timeout_seconds,
                allow_env: settings.allow_env_keys,
            };

            let runtime = promptlens_core::runtime::shared();
            let prepared_res = runtime
                .spawn(prepare_ab_job(ab_job, gather_cancel.clone()))
                .await;
            let prepared = match prepared_res {
                Ok(Ok(prepared)) => Arc::new(prepared),
                Ok(Err(_cancelled)) => {
                    let _ = this.update(cx, |state, cx| {
                        if let Some(ab) = &mut state.ab_compare
                            && ab.generation == generation
                        {
                            if ab.slot_a.phase.busy() {
                                ab.slot_a.phase = AbSlotPhase::Cancelled;
                            }
                            if ab.slot_b.phase.busy() {
                                ab.slot_b.phase = AbSlotPhase::Cancelled;
                            }
                            cx.notify();
                        }
                    });
                    return;
                }
                Err(error) => {
                    let msg = error.to_string();
                    let _ = this.update(cx, |state, cx| {
                        if let Some(ab) = &mut state.ab_compare
                            && ab.generation == generation
                        {
                            if ab.slot_a.phase.busy() {
                                ab.slot_a.phase = AbSlotPhase::failed(msg.clone());
                            }
                            if ab.slot_b.phase.busy() {
                                ab.slot_b.phase = AbSlotPhase::failed(msg.clone());
                            }
                            cx.notify();
                        }
                    });
                    return;
                }
            };

            let (total_secrets, masked_labels, redactions) = AppState::collect_redactions_summary(
                &block,
                prepared.prompt_secrets,
                &prepared.redactions,
            );

            let should_dispatch = this
                .update(cx, |state, cx| {
                    let Some(ab) = &mut state.ab_compare else {
                        return false;
                    };
                    if ab.generation != generation {
                        return false;
                    }
                    ab.sent_prompt = prepared.sent_prompt.clone();
                    ab.secrets = total_secrets;
                    ab.masked_labels = masked_labels;
                    ab.redactions = redactions;
                    ab.dropped_attachments = prepared.dropped_attachments.clone();
                    ab.prepared = Some(prepared.clone());
                    ab.context_block = Some(block.clone());
                    let now = std::time::Instant::now();
                    if !ab.slot_a.cancel.is_cancelled() {
                        ab.slot_a.phase = AbSlotPhase::Streaming(StreamingState {
                            profile_id: ab.slot_a.profile_id.clone(),
                            model: ab.slot_a.label.clone(),
                            text: String::new(),
                            started_at: now,
                            truncated: false,
                        });
                    }
                    if !ab.slot_b.cancel.is_cancelled() {
                        ab.slot_b.phase = AbSlotPhase::Streaming(StreamingState {
                            profile_id: ab.slot_b.profile_id.clone(),
                            model: ab.slot_b.label.clone(),
                            text: String::new(),
                            started_at: now,
                            truncated: false,
                        });
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !should_dispatch {
                return;
            }

            for (slot_id, use_slot_b, slot_cancel, quick_for_slot) in [
                (AbSlotId::A, false, cancel_a, quick_a),
                (AbSlotId::B, true, cancel_b, quick_b),
            ] {
                let (stream_tx, stream_rx) = stream_channel();
                let handle = runtime.spawn(run_ab_slot(
                    prepared.clone(),
                    use_slot_b,
                    slot_cancel.clone(),
                    Some(stream_tx),
                ));

                spawn_ab_slot_watchers(
                    this.clone(),
                    cx,
                    AbSlotWatchers {
                        generation,
                        slot_id,
                        slot_cancel,
                        stream_rx,
                        handle,
                        block: block.clone(),
                        original_prompt: prompt.clone(),
                        quick: quick_for_slot,
                    },
                );
            }
        })
        .detach();
    }

    /// Persiste a escolha de modelo no composer apenas quando a comparação ativa é por modelos.
    pub(crate) fn persist_ab_slot_retry_model(
        &mut self,
        slot_id: AbSlotId,
        override_profile_id: Option<&str>,
    ) {
        let should_persist = self
            .ab_compare
            .as_ref()
            .is_some_and(|ab| ab.mode == AbCompareMode::Models && !ab.slot(slot_id).phase.busy());
        if should_persist && let Some(pid) = override_profile_id {
            match slot_id {
                AbSlotId::A => self.ab_model_a = Some(pid.to_string()),
                AbSlotId::B => self.ab_model_b = Some(pid.to_string()),
            }
        }
    }

    /// Atualiza o estado em memória de um slot A/B para iniciar a nova tentativa,
    /// preservando `variant_label` e retornando os metadados necessários para execução.
    pub(crate) fn apply_ab_slot_retry_transition(
        &mut self,
        slot_id: AbSlotId,
        override_profile_id: Option<String>,
        slot_cancel: CancellationToken,
    ) -> Option<(String, u64, String, QuickSel)> {
        let ab = self.ab_compare.as_ref()?;
        if ab.slot(slot_id).phase.busy() {
            return None;
        }
        let target_profile_id =
            override_profile_id.unwrap_or_else(|| ab.slot(slot_id).profile_id.clone());
        let target_label = self
            .profiles
            .iter()
            .find(|p| p.id == target_profile_id)
            .map_or_else(|| target_profile_id.clone(), |p| p.label.clone());
        let generation = ab.generation;
        let original_prompt = ab.original_prompt.clone();
        let quick = ab.slot(slot_id).quick.clone();

        if let Some(ab) = &mut self.ab_compare {
            if ab.adopted == Some(slot_id) {
                ab.adopted = None;
            }
            let slot = ab.slot_mut(slot_id);
            slot.cancel.cancel();
            slot.profile_id = target_profile_id.clone();
            slot.label = target_label.clone();
            slot.cancel = slot_cancel;
            slot.phase = AbSlotPhase::Streaming(StreamingState {
                profile_id: target_profile_id.clone(),
                model: target_label,
                text: String::new(),
                started_at: std::time::Instant::now(),
                truncated: false,
            });
        }

        Some((target_profile_id, generation, original_prompt, quick))
    }

    /// Reexecuta apenas um slot A/B usando o [`PreparedAbJob`] em cache (sem recoletar contexto),
    /// resolvendo credenciais/modelo atualizado no runtime Tokio em segundo plano.
    pub fn retry_ab_slot(
        &mut self,
        slot_id: AbSlotId,
        override_profile_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.persist_ab_slot_retry_model(slot_id, override_profile_id.as_deref());
        let Some(ab) = &self.ab_compare else {
            return;
        };
        if ab.slot(slot_id).phase.busy() {
            return;
        }
        let (Some(prepared), Some(block)) = (ab.prepared.clone(), ab.context_block.clone()) else {
            let original = ab.original_prompt.clone();
            self.start_ab_compare(original, cx);
            return;
        };
        let Some(backend) = self.backend.clone() else {
            return;
        };

        let slot_cancel = CancellationToken::new();
        let Some((target_profile_id, generation, original_prompt, quick)) =
            self.apply_ab_slot_retry_transition(slot_id, override_profile_id, slot_cancel.clone())
        else {
            return;
        };

        let profiles = self.profiles.clone();
        let clis = self.clis.clone();
        let allow_env = self.settings.allow_env_keys;
        let timeout_s = self.settings.timeout_seconds;
        let fallback_on = self.settings.fallback_on;
        cx.notify();

        let runtime = promptlens_core::runtime::shared();
        let (stream_tx, stream_rx) = stream_channel();
        let use_slot_b = slot_id == AbSlotId::B;
        let run_cancel = slot_cancel.clone();
        let handle = runtime.spawn(async move {
            let (chain, labels) = resolve_ab_slot_chain(
                backend,
                profiles,
                clis,
                target_profile_id,
                allow_env,
                run_cancel.clone(),
            )
            .await;
            run_ab_slot_with_chain(
                &prepared,
                use_slot_b,
                &chain,
                Some(&labels),
                timeout_s,
                fallback_on,
                run_cancel,
                Some(stream_tx),
            )
            .await
        });

        spawn_ab_slot_watchers(
            cx.weak_entity(),
            &cx.to_async(),
            AbSlotWatchers {
                generation,
                slot_id,
                slot_cancel,
                stream_rx,
                handle,
                block,
                original_prompt,
                quick,
            },
        );
    }

    pub(super) fn apply_ab_stream_events(
        &mut self,
        generation: u64,
        slot_id: AbSlotId,
        events: &[StreamEvent],
    ) -> bool {
        let Some(ab) = &mut self.ab_compare else {
            return false;
        };
        if ab.generation != generation {
            return false;
        }
        let slot = ab.slot_mut(slot_id);
        let AbSlotPhase::Streaming(st) = &mut slot.phase else {
            return false;
        };
        let mut changed = false;
        for ev in events {
            match ev {
                StreamEvent::Started { profile_id, model } => {
                    st.profile_id = profile_id.clone();
                    if !model.is_empty() {
                        st.model = model.clone();
                    }
                    changed = true;
                }
                StreamEvent::Delta(chunk) => {
                    st.text.push_str(chunk);
                    changed = true;
                }
                StreamEvent::Reset => {
                    st.text.clear();
                    changed = true;
                }
                StreamEvent::Truncated => {
                    st.truncated = true;
                    changed = true;
                }
            }
        }
        changed
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Finaliza um slot A/B com resultado, contexto, prompt original e modo rápido."
    )]
    pub(super) fn finish_ab_slot(
        &mut self,
        generation: u64,
        slot_id: AbSlotId,
        outcome: RunOutcome,
        block: &ContextBlock,
        original: String,
        quick: QuickSel,
        cx: &mut Context<Self>,
    ) {
        if let Some(telemetry) = outcome.telemetry.clone() {
            self.telemetry = telemetry;
            self.sync_process_cache(cx);
        }
        let lang = self.lang;
        let active_assertions = self
            .ab_compare
            .as_ref()
            .filter(|ab| ab.generation == generation)
            .map(|ab| ab.assertions.clone())
            .unwrap_or_default();
        let built = match &outcome.result {
            Ok(out) => {
                if let Some(pid) = &out.profile_id {
                    self.conn.insert(pid.clone(), Conn::Ok(out.ms));
                }
                let enhanced = self.build_enhanced(out, block, &outcome, original, quick, lang);
                let assertion_report = (!active_assertions.is_empty()).then(|| {
                    evaluate_output_assertions(&enhanced.text, enhanced.ms, &active_assertions)
                });
                AbSlotPhase::Done {
                    enhanced: Box::new(enhanced),
                    raw_model: out.model.clone(),
                    assertion_report,
                }
            }
            Err(error) => {
                let fallback_profile_id = self
                    .ab_compare
                    .as_ref()
                    .map(|ab| ab.slot(slot_id).profile_id.as_str());
                classify_ab_slot_failure(lang, error, &outcome.labels, fallback_profile_id)
            }
        };
        if let Some(ab) = &mut self.ab_compare
            && ab.generation == generation
            && ab.slot(slot_id).phase != AbSlotPhase::Cancelled
        {
            ab.dropped_attachments = outcome.dropped_attachments;
            ab.slot_mut(slot_id).phase = built;
            cx.notify();
        }
    }

    /// Cancela apenas um dos dois slots A/B sem interromper o outro.
    pub fn cancel_ab_slot(&mut self, slot_id: AbSlotId, cx: &mut Context<Self>) {
        if let Some(ab) = &mut self.ab_compare {
            let slot = ab.slot_mut(slot_id);
            slot.cancel.cancel();
            if slot.phase.busy() {
                slot.phase = AbSlotPhase::Cancelled;
            }
            if !ab.is_busy() {
                ab.gather_cancel.cancel();
            }
            cx.notify();
        }
    }

    /// Cancela ambos os slots A/B.
    pub fn cancel_ab_compare(&mut self, cx: &mut Context<Self>) {
        if let Some(ab) = &mut self.ab_compare {
            ab.gather_cancel.cancel();
            ab.slot_a.cancel.cancel();
            ab.slot_b.cancel.cancel();
            if ab.slot_a.phase.busy() {
                ab.slot_a.phase = AbSlotPhase::Cancelled;
            }
            if ab.slot_b.phase.busy() {
                ab.slot_b.phase = AbSlotPhase::Cancelled;
            }
            cx.notify();
        }
    }

    /// Aplica a adoção de um slot A/B ao estado em memória de forma idempotente.
    pub(crate) fn adopt_ab_slot_state(
        &mut self,
        slot_id: AbSlotId,
    ) -> Option<(EnhanceOutput, String, String)> {
        let ab = self.ab_compare.as_ref()?;
        if ab.adopted == Some(slot_id) {
            return None;
        }
        let AbSlotPhase::Done {
            enhanced,
            raw_model,
            ..
        } = &ab.slot(slot_id).phase
        else {
            return None;
        };
        let enhanced = (**enhanced).clone();
        let raw_model = raw_model.clone();
        let sent_prompt = ab.sent_prompt.clone();
        if let Some(current) = self.result.replace(enhanced.clone()) {
            self.push_undo(UndoEntry {
                text: current.original.clone(),
                result: Some(current),
            });
        }
        self.phase = Phase::Done;
        self.mini_review_pending = true;
        if let Some(ab) = &mut self.ab_compare {
            ab.adopted = Some(slot_id);
        }
        let out = EnhanceOutput {
            text: enhanced.text.clone(),
            truncated: enhanced.truncated,
            profile_id: enhanced.profile_id.clone(),
            model: raw_model,
            bypassed: enhanced.bypassed,
            attempts: Vec::new(),
            ms: enhanced.ms,
        };
        let style = self.history_style_for_quick(&enhanced.quick);
        Some((out, sent_prompt, style))
    }

    /// Adota o resultado de um slot A/B como resultado ativo e salva no histórico SQLite.
    pub fn adopt_ab_slot(&mut self, slot_id: AbSlotId, cx: &mut Context<Self>) -> bool {
        let Some((out, sent_prompt, style)) = self.adopt_ab_slot_state(slot_id) else {
            return false;
        };
        self.save_history_entry_with_style(&out, &sent_prompt, style, cx);
        cx.notify();
        true
    }

    /// Fecha o painel de comparação A/B, cancelando eventuais slots ainda em execução.
    pub fn dismiss_ab_compare(&mut self, cx: &mut Context<Self>) {
        if self.ab_compare.is_some() {
            self.cancel_ab_compare(cx);
            self.ab_compare = None;
            cx.notify();
        }
    }

    /// Carrega entradas salvas no SQLite com o mesmo prompt original para o seletor de comparação.
    pub fn load_compare_history(&mut self, original: String, cx: &mut Context<Self>) {
        if original.trim().is_empty() {
            self.compare_history_matches.clear();
            self.compare_history_for = None;
            return;
        }
        if self.compare_history_for.as_deref() == Some(original.as_str()) {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        self.compare_history_gen = self.compare_history_gen.wrapping_add(1);
        let generation = self.compare_history_gen;
        let query_original = original.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    backend
                        .storage
                        .history()
                        .and_then(|h| h.find_by_original(&query_original, 20))
                })
                .await;
            if let Ok(entries) = result {
                let _ = this.update(cx, |state, cx| {
                    if state.compare_history_gen != generation {
                        return;
                    }
                    state.compare_history_for = Some(original);
                    state.compare_history_matches = entries;
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
