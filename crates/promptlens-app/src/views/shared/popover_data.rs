use super::*;

/// Entradas navegáveis do seletor de projetos (fixados, recentes), já filtradas pela busca.
pub fn project_entries(s: &AppState, filter: &str) -> Vec<Project> {
    let needle = filter.trim().to_lowercase();
    s.projects
        .iter()
        .filter(|p| {
            needle.is_empty()
                || p.name.to_lowercase().contains(&needle)
                || p.path.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub struct SkillEntry {
    pub title: String,
    pub desc: String,
    pub trigger: String,
    pub quick: Option<QuickSel>,
    /// Skill de conversa: marca no editor em vez de mudar o texto.
    pub agent: Option<String>,
}

pub fn skill_entries(ui: &Ui, s: &AppState) -> Vec<SkillEntry> {
    let mut list = vec![
        SkillEntry {
            title: ui.l.t("ui.skill_fix").into(),
            desc: ui.l.t("ui.skill_fix_desc").into(),
            trigger: "/fix".into(),
            quick: Some(QuickSel::Style(Style::Bugfix)),
            agent: None,
        },
        SkillEntry {
            title: ui.l.t("ui.skill_sdd").into(),
            desc: ui.l.t("ui.skill_sdd_desc").into(),
            trigger: "/sdd".into(),
            quick: Some(QuickSel::Structure("spec".into())),
            agent: None,
        },
        SkillEntry {
            title: ui.l.t("ui.skill_refactor").into(),
            desc: ui.l.t("ui.skill_refactor_desc").into(),
            trigger: "/refactor".into(),
            quick: Some(QuickSel::Style(Style::Refactor)),
            agent: None,
        },
        SkillEntry {
            title: ui.l.t("ui.skill_review").into(),
            desc: ui.l.t("ui.skill_review_desc").into(),
            trigger: "/review".into(),
            quick: Some(QuickSel::Style(Style::Review)),
            agent: None,
        },
    ];
    if s.agents().is_some() {
        list.extend(
            promptlens_core::skills::catalog::built_in()
                .iter()
                .map(|skill| SkillEntry {
                    title: skill.title(ui.l.lang()).into(),
                    desc: skill.summary(ui.l.lang()).into(),
                    trigger: format!("/{}", skill.id),
                    quick: None,
                    agent: Some(skill.id.clone()),
                }),
        );
    }
    for cap in s.capabilities.iter().take(8) {
        if list.iter().any(|e| e.trigger == cap.trigger) {
            continue;
        }
        list.push(SkillEntry {
            title: cap.name.clone(),
            desc: if cap.description.is_empty() {
                ui.l.t("ui.skill_project").into()
            } else {
                cap.description.clone()
            },
            trigger: cap.trigger.clone(),
            quick: None,
            agent: None,
        });
    }
    list
}

/// Opção exibida no seletor de estilos (`Ctrl+Shift+S`): estilo nativo ou preset personalizado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StyleChoice {
    BuiltIn(Style),
    Custom(CustomStyle),
}

impl StyleChoice {
    pub fn is_selected(&self, active_style: &str) -> bool {
        match self {
            StyleChoice::BuiltIn(st) => active_style == st.as_str(),
            StyleChoice::Custom(preset) => active_style == custom_style_tag(&preset.id),
        }
    }

    pub fn label(&self, ui: &Ui) -> String {
        match self {
            StyleChoice::BuiltIn(st) => ui.l.t(style_key(*st)).to_string(),
            StyleChoice::Custom(preset) => preset.name.clone(),
        }
    }

    pub fn color(&self) -> Option<CustomStyleColor> {
        match self {
            StyleChoice::BuiltIn(_) => None,
            StyleChoice::Custom(preset) => Some(preset.color),
        }
    }
}

/// Estilos disponíveis no seletor: os 8 estilos nativos seguidos pelos presets personalizados.
pub fn available_styles(s: &AppState) -> Vec<StyleChoice> {
    Style::BUILT_IN
        .iter()
        .copied()
        .map(StyleChoice::BuiltIn)
        .chain(
            s.settings
                .custom_styles
                .iter()
                .cloned()
                .map(StyleChoice::Custom),
        )
        .collect()
}

fn enabled_model_menu_items(s: &AppState, active_id: Option<&str>) -> Vec<(String, bool)> {
    s.profiles
        .iter()
        .filter(|p| p.enabled)
        .map(|profile| {
            let model = promptlens_core::presets::effective_model(profile);
            let name = profile.label.split(" (").next().unwrap_or(&profile.label);
            let display = if model.is_empty() {
                name.to_string()
            } else {
                format!("{name} · {model}")
            };
            (display, active_id == Some(profile.id.as_str()))
        })
        .collect()
}

/// Itens dos menus simples: `(rótulo, selecionado)`.
pub fn menu_items(ui: &Ui, s: &AppState, pop: Pop) -> Vec<(String, bool)> {
    match pop {
        Pop::Style => available_styles(s)
            .into_iter()
            .map(|choice| (choice.label(ui), choice.is_selected(&s.settings.style)))
            .collect(),
        Pop::Output => vec![
            (
                ui.l.t("ui.output_auto").to_string(),
                s.settings.output_language == "auto",
            ),
            (
                ui.l.t("ui.output_en").to_string(),
                s.settings.output_language == "en",
            ),
            (
                ui.l.t("ui.output_pt").to_string(),
                s.settings.output_language == "pt",
            ),
        ],
        Pop::Structure => {
            let mut items = vec![(
                ui.l.t("ui.structure_none").to_string(),
                s.settings.structure_id.is_none(),
            )];
            for st in built_in_structures()
                .into_iter()
                .chain(s.structures.iter().cloned())
            {
                let label = structure_label(ui.l.lang(), &st.id, &st.label);
                items.push((
                    label,
                    s.settings.structure_id.as_deref() == Some(st.id.as_str()),
                ));
            }
            items
        }
        Pop::HistoryProject => {
            let mut items = vec![(
                ui.l.t("ui.all_projects").to_string(),
                s.history_project.is_none(),
            )];
            for key in &s.history_projects {
                items.push((
                    short_name(key),
                    s.history_project.as_deref() == Some(key.as_str()),
                ));
            }
            items
        }
        Pop::HistoryModel => {
            let mut items = vec![(
                ui.l.t("ui.all_models").to_string(),
                s.history_model.is_none(),
            )];
            for m in &s.history_models {
                items.push((m.clone(), s.history_model.as_deref() == Some(m.as_str())));
            }
            items
        }
        Pop::HistoryStyle => {
            let mut items = vec![(
                ui.l.t("ui.all_styles").to_string(),
                s.history_style.is_none(),
            )];
            for style in &s.history_styles {
                items.push((
                    style.clone(),
                    s.history_style.as_deref() == Some(style.as_str()),
                ));
            }
            items
        }
        Pop::AbModelA | Pop::AbModelB => match s.ab_mode {
            crate::state::AbCompareMode::Models => {
                let (eff_a, eff_b) = s.effective_ab_models();
                let active_id = if pop == Pop::AbModelA { eff_a } else { eff_b };
                enabled_model_menu_items(s, active_id.as_deref())
            }
            crate::state::AbCompareMode::Style => {
                let (eff_a, eff_b) = s.effective_ab_styles();
                let active = if pop == Pop::AbModelA { eff_a } else { eff_b };
                s.ab_available_styles()
                    .into_iter()
                    .map(|st| (ui.l.t(style_key(st)).to_string(), active == Some(st)))
                    .collect()
            }
            crate::state::AbCompareMode::Structure => {
                let (eff_a, eff_b) = s.effective_ab_structures();
                let active_id = if pop == Pop::AbModelA {
                    eff_a.map(|x| x.id)
                } else {
                    eff_b.map(|x| x.id)
                };
                s.all_structures()
                    .into_iter()
                    .map(|st| {
                        let label = structure_label(ui.l.lang(), &st.id, &st.label);
                        (label, active_id.as_deref() == Some(st.id.as_str()))
                    })
                    .collect()
            }
        },
        Pop::AbSlotRecoveryModel(slot_id) => {
            let active_id = s
                .ab_compare
                .as_ref()
                .map(|ab| ab.slot(slot_id).profile_id.as_str());
            enabled_model_menu_items(s, active_id)
        }
        Pop::CompareBase => crate::views::improve::comparison::compare_base_choices(ui, s)
            .into_iter()
            .map(|c| (c.menu_label, c.base == s.compare_base))
            .collect(),
        Pop::EvalStructureA | Pop::EvalStructureB => {
            let (eff_a, eff_b) = s.effective_eval_structures();
            let active_id = if pop == Pop::EvalStructureA {
                eff_a.map(|x| x.id)
            } else {
                eff_b.map(|x| x.id)
            };
            s.all_structures()
                .into_iter()
                .map(|st| {
                    let label = structure_label(ui.l.lang(), &st.id, &st.label);
                    (label, active_id.as_deref() == Some(st.id.as_str()))
                })
                .collect()
        }
        Pop::EvalProfile => {
            let active_id = s.effective_eval_profile();
            enabled_model_menu_items(s, active_id.as_deref())
        }
        Pop::AbAssertionCase => {
            let mut items = vec![(
                ui.l.t("improve.ab_assertions_none").to_string(),
                s.ab_assertions_case_id.is_none() && s.ab_assertions.is_empty(),
            )];
            for case in s
                .eval_cases
                .iter()
                .filter(|c| !c.output_assertions.is_empty())
            {
                items.push((
                    format!(
                        "{} ({})",
                        case.display_label(),
                        case.output_assertions.assertion_count()
                    ),
                    s.ab_assertions_case_id.as_deref() == Some(case.id.as_str()),
                ));
            }
            items
        }
        _ => Vec::new(),
    }
}

pub(super) fn matching_styles(ui: &Ui, s: &AppState, query: &str) -> Vec<StyleChoice> {
    let q = query.trim().to_lowercase();
    available_styles(s)
        .into_iter()
        .filter(|choice| match choice {
            StyleChoice::BuiltIn(st) => {
                ui.l.t(style_key(*st)).to_lowercase().contains(&q) || st.as_str().contains(&q)
            }
            StyleChoice::Custom(preset) => preset.name.to_lowercase().contains(&q),
        })
        .collect()
}

/// Entradas navegáveis do seletor `+ Fixar arquivo`: padrão digitado (se houver) + arquivos filtrados.
pub fn pin_file_entries(s: &AppState, query: &str) -> Vec<String> {
    let trimmed = query.trim().replace('\\', "/");
    let needle = trimmed.to_lowercase();
    let mut out = Vec::new();
    let files: Vec<&String> = s
        .project_files
        .iter()
        .filter(|f| needle.is_empty() || f.to_lowercase().contains(&needle))
        .take(50)
        .collect();
    if !trimmed.is_empty() && !files.iter().any(|f| f.as_str() == trimmed) {
        out.push(trimmed);
    }
    out.extend(files.into_iter().cloned());
    out
}

/// Mapeia `pop_sel` para o índice de filho direto em `projects-scroll`,
/// descontando cabeçalhos opcionais (`Pinned` / `Recent`) e a mensagem de estado vazio,
/// e ignorando o rodapé fixo `proj-add`.
pub(crate) fn projects_scroll_child_index(
    entries: &[Project],
    filter: &str,
    pop_sel: usize,
) -> Option<usize> {
    let pinned_indices: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.pinned.then_some(i))
        .collect();
    let recent_indices: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, p)| (!p.pinned).then_some(i))
        .collect();

    let mut child_idx = 0;
    if !pinned_indices.is_empty() {
        child_idx += 1; // cabeçalho `Pinned`
        if let Some(pos) = pinned_indices.iter().position(|&idx| idx == pop_sel) {
            return Some(child_idx + pos);
        }
        child_idx += pinned_indices.len();
    }
    if !recent_indices.is_empty() {
        child_idx += 1; // cabeçalho `Recent`
        if let Some(pos) = recent_indices.iter().position(|&idx| idx == pop_sel) {
            return Some(child_idx + pos);
        }
        child_idx += recent_indices.len();
    }
    if show_projects_empty(filter, entries.is_empty()) {
        child_idx += 1; // mensagem de busca sem resultados
    }
    if pop_sel == entries.len() {
        return Some(child_idx); // linha `proj-none`
    }
    None
}

/// Mapeia `pop_sel` para o índice de filho direto nos popovers sem seções agrupadas.
/// Retorna `None` quando `pop_sel` aponta para um rodapé fixo (`cli-wt`, `model-pop-configure`,
/// `pop-attach-more`) ou fora do intervalo rolável.
pub(crate) fn flat_popover_scroll_child_index(
    pop: Pop,
    pop_sel: usize,
    total_count: usize,
) -> Option<usize> {
    let scrollable_count = match pop {
        Pop::Cli | Pop::Model | Pop::Attachments | Pop::DirectiveSkill | Pop::DirectiveSwarm => {
            total_count.saturating_sub(1)
        }
        Pop::Level => total_count.min(LEVELS.len()),
        Pop::MiniAnchor | Pop::Scope => return None,
        _ => total_count,
    };
    (pop_sel < scrollable_count).then_some(pop_sel)
}

/// Retorna o índice de filho direto a rolar no contêiner do popover ativo, ou `None` quando
/// o item selecionado está em um rodapé fixo ou a lista está vazia.
pub fn pop_scroll_target(
    this: &PromptLens,
    pop: Pop,
    pop_sel: usize,
    cx: &Context<PromptLens>,
) -> Option<usize> {
    if pop == Pop::Projects {
        let s = this.st.read(cx);
        let filter = this.inp.project_filter.read(cx).value();
        let entries = project_entries(s, filter.as_ref());
        return projects_scroll_child_index(&entries, filter.as_ref(), pop_sel);
    }
    let total_count = pop_len(this, pop, cx);
    flat_popover_scroll_child_index(pop, pop_sel, total_count)
}

pub fn pop_len(this: &PromptLens, pop: Pop, cx: &Context<PromptLens>) -> usize {
    let s = this.st.read(cx);
    let ui = Ui {
        p: &crate::theme::DARK,
        fonts: this.fonts.clone(),
        l: s.l(),
    };
    match pop {
        Pop::Projects => {
            project_entries(s, this.inp.project_filter.read(cx).value().as_ref()).len() + 2
        }
        Pop::PinFile => {
            pin_file_entries(s, this.inp.pin_file_query.read(cx).value().as_ref()).len()
        }
        Pop::QuickPrompts => {
            let query = this.inp.quick_search.read(cx).value();
            s.quick_search_index
                .search(
                    &s.quick_lib,
                    s.project_key().as_deref(),
                    this.quick_pop_scope,
                    query.as_ref(),
                )
                .len()
        }
        Pop::Level => 5,
        Pop::Skills => skill_entries(&ui, s).len(),
        Pop::Cli => s.clis.len() + 1,
        Pop::Model => s.profiles.len() + 1,
        Pop::Attachments => s.attachments.len() + 1,
        Pop::MiniAnchor => crate::prefs::MiniAnchor::ALL.len(),
        Pop::Scope => 0,
        Pop::DirectiveSkill => directive_skill_options(&ui, s).len() + 1,
        Pop::DirectiveSwarm => directive_swarm_options(&ui).len() + 1,
        Pop::Style => matching_styles(&ui, s, &this.style_query).len(),
        other => menu_items(&ui, s, other).len(),
    }
}

pub fn pop_apply(
    this: &mut PromptLens,
    pop: Pop,
    index: usize,
    window: &mut gpui::Window,
    cx: &mut Context<PromptLens>,
) {
    pop_apply_with_shift(this, pop, index, false, window, cx);
}

pub fn pop_apply_with_shift(
    this: &mut PromptLens,
    pop: Pop,
    index: usize,
    shift: bool,
    window: &mut gpui::Window,
    cx: &mut Context<PromptLens>,
) {
    let (items_ui, prompt) = {
        let s = this.st.read(cx);
        (
            Ui {
                p: &crate::theme::DARK,
                fonts: this.fonts.clone(),
                l: s.l(),
            },
            this.composer_text(cx),
        )
    };
    match pop {
        Pop::Projects => {
            let (entries, filter) = {
                let s = this.st.read(cx);
                let filter = this.inp.project_filter.read(cx).value().to_string();
                (project_entries(s, &filter), filter)
            };
            let _ = filter;
            if index < entries.len() {
                let project = entries[index].clone();
                this.st
                    .update(cx, |s, cx| s.select_project(Some(project), prompt, cx));
            } else if index == entries.len() {
                this.st
                    .update(cx, |s, cx| s.select_project(None, prompt, cx));
            } else {
                this.pick_folder(window, cx);
                return;
            }
        }
        Pop::QuickPrompts => {
            let id = {
                let s = this.st.read(cx);
                let query = this.inp.quick_search.read(cx).value();
                s.quick_search_index
                    .search(
                        &s.quick_lib,
                        s.project_key().as_deref(),
                        this.quick_pop_scope,
                        query.as_ref(),
                    )
                    .get(index)
                    .map(|m| m.prompt.id.clone())
            };
            if let Some(id) = id {
                this.pop_sel = index;
                this.run_quick(&id, shift, window, cx);
                // Se armou a trava de 2 cliques, mantém o popover aberto para o 2º disparo.
                if this.is_armed(&format!("quick:{id}")) {
                    return;
                }
                // Se abriu o formulário dinâmico (`PendingForm`), `run_quick` já fechou o
                // popover e focou o primeiro campo; não roubar o foco dele.
                if this.quick_form.is_some() {
                    return;
                }
                this.pop = None;
                this.pop_anchor = None;
                this.reconcile_mini_collapse(window, cx);
                cx.notify();
            }
            return;
        }
        Pop::Level => {
            if let Some(level) = LEVELS.get(index).copied() {
                this.st.update(cx, |s, cx| s.set_level(level, prompt, cx));
            }
        }
        Pop::Skills => {
            let entry = {
                let s = this.st.read(cx);
                skill_entries(&items_ui, s).into_iter().nth(index)
            };
            if let Some(entry) = entry {
                if let Some(skill) = entry.agent {
                    this.close_pop(window, cx);
                    this.pick_agent_skill(&skill, window, cx);
                    return;
                }
                match entry.quick {
                    Some(quick) => this.st.update(cx, |s, cx| s.set_quick(quick, cx)),
                    None => {
                        let text = format!("{} {}", entry.trigger, prompt.trim_start());
                        this.close_pop(window, cx);
                        this.set_composer(&text, window, cx);
                        return;
                    }
                }
            }
        }
        Pop::Cli => {
            // Trava de 2 cliques: o 1º arma a linha (vermelha), o 2º dispara.
            if !this.confirm_click(&format!("cli:{index}"), cx) {
                this.pop_sel = index;
                return;
            }
            let kind = this.st.read(cx).clis.get(index).map(|c| c.kind);
            this.launch_cli(kind, cx);
            this.close_pop(window, cx);
            return;
        }
        Pop::Model => {
            let profile_id = this.st.read(cx).profiles.get(index).map(|p| p.id.clone());
            if let Some(pid) = profile_id {
                this.st.update(cx, |s, cx| {
                    s.set_active_profile_override(Some(pid.clone()), cx)
                });
                if shift {
                    this.enhance_with_profile(pid, cx);
                }
                this.close_pop(window, cx);
            } else {
                this.close_pop(window, cx);
                this.open_workbench_at(Tab::Models, window, cx);
            }
            return;
        }
        Pop::AbModelA | Pop::AbModelB => {
            let slot = if pop == Pop::AbModelA {
                crate::state::AbSlotId::A
            } else {
                crate::state::AbSlotId::B
            };
            let mode = this.st.read(cx).ab_mode;
            match mode {
                crate::state::AbCompareMode::Models => {
                    if let Some(pid) = ab_model_profile_id_at(this.st.read(cx), index) {
                        this.st.update(cx, |s, cx| {
                            s.set_ab_model(slot, pid.clone(), cx);
                            let should_retry_slot = s.ab_compare.as_ref().is_some_and(|ab| {
                                ab.mode == crate::state::AbCompareMode::Models
                                    && matches!(
                                        ab.slot(slot).phase,
                                        crate::state::AbSlotPhase::Failed { .. }
                                            | crate::state::AbSlotPhase::Cancelled
                                    )
                            });
                            if should_retry_slot {
                                s.retry_ab_slot(slot, Some(pid), cx);
                            }
                        });
                    }
                }
                crate::state::AbCompareMode::Style => {
                    let chosen = this.st.read(cx).ab_available_styles().get(index).copied();
                    if let Some(style) = chosen {
                        this.st.update(cx, |s, cx| s.set_ab_style(slot, style, cx));
                    }
                }
                crate::state::AbCompareMode::Structure => {
                    let chosen = this
                        .st
                        .read(cx)
                        .all_structures()
                        .get(index)
                        .map(|st| st.id.clone());
                    if let Some(id) = chosen {
                        this.st.update(cx, |s, cx| s.set_ab_structure(slot, id, cx));
                    }
                }
            }
            this.close_pop(window, cx);
            return;
        }
        Pop::AbSlotRecoveryModel(slot_id) => {
            if let Some(pid) = ab_model_profile_id_at(this.st.read(cx), index) {
                this.st
                    .update(cx, |s, cx| s.retry_ab_slot(slot_id, Some(pid), cx));
            }
            this.close_pop(window, cx);
            return;
        }
        Pop::CompareBase => {
            let chosen = {
                let s = this.st.read(cx);
                crate::views::improve::comparison::compare_base_choices(&items_ui, s)
                    .get(index)
                    .map(|c| c.base.clone())
            };
            if let Some(base) = chosen {
                this.st.update(cx, |s, cx| {
                    s.compare_base = base;
                    cx.notify();
                });
            }
            this.close_pop(window, cx);
            return;
        }
        Pop::EvalStructureA | Pop::EvalStructureB => {
            let chosen = {
                let s = this.st.read(cx);
                s.all_structures().get(index).map(|st| st.id.clone())
            };
            if let Some(id) = chosen {
                this.st.update(cx, |s, cx| {
                    if pop == Pop::EvalStructureA {
                        s.eval_struct_a = Some(id);
                    } else {
                        s.eval_struct_b = Some(id);
                    }
                    s.eval_report = None;
                    cx.notify();
                });
            }
            this.close_pop(window, cx);
            return;
        }
        Pop::EvalProfile => {
            let chosen = {
                let s = this.st.read(cx);
                s.profiles
                    .iter()
                    .filter(|p| p.enabled)
                    .nth(index)
                    .map(|p| p.id.clone())
            };
            if let Some(id) = chosen {
                this.st.update(cx, |s, cx| s.set_eval_profile(id, cx));
            }
            this.close_pop(window, cx);
            return;
        }
        Pop::AbAssertionCase => {
            let chosen = if index == 0 {
                None
            } else {
                let s = this.st.read(cx);
                s.eval_cases
                    .iter()
                    .filter(|c| !c.output_assertions.is_empty())
                    .nth(index - 1)
                    .map(|c| c.id.clone())
            };
            let assertions = this.st.update(cx, |s, cx| {
                s.select_ab_assertion_case(chosen, cx);
                s.ab_assertions.clone()
            });
            this.fill_ab_assertion_inputs(&assertions, window, cx);
            this.close_pop(window, cx);
            return;
        }
        Pop::Style => {
            let choice = {
                let s = this.st.read(cx);
                matching_styles(&items_ui, s, &this.style_query)
                    .into_iter()
                    .nth(index)
            };
            if let Some(choice) = choice {
                match choice {
                    StyleChoice::BuiltIn(style) => {
                        this.st.update(cx, |s, cx| s.set_style(style, cx));
                    }
                    StyleChoice::Custom(preset) => {
                        this.st
                            .update(cx, |s, cx| s.set_custom_style(preset.id, cx));
                    }
                }
            }
        }
        Pop::Output => {
            let code = ["auto", "en", "pt"].get(index).copied().unwrap_or("auto");
            this.st.update(cx, |s, cx| s.set_output_language(code, cx));
        }
        Pop::Structure => {
            let id = {
                let s = this.st.read(cx);
                let all: Vec<String> = built_in_structures()
                    .into_iter()
                    .chain(s.structures.iter().cloned())
                    .map(|x| x.id)
                    .collect();
                if index == 0 {
                    None
                } else {
                    all.get(index - 1).cloned()
                }
            };
            this.st.update(cx, |s, cx| s.set_default_structure(id, cx));
        }
        Pop::HistoryProject => {
            let key = if index == 0 {
                None
            } else {
                this.st.read(cx).history_projects.get(index - 1).cloned()
            };
            this.st.update(cx, |s, cx| {
                s.history_project = key;
                s.search_history(cx);
            });
        }
        Pop::HistoryModel => {
            let model = if index == 0 {
                None
            } else {
                this.st.read(cx).history_models.get(index - 1).cloned()
            };
            this.st.update(cx, |s, cx| {
                s.history_model = model;
                s.search_history(cx);
            });
        }
        Pop::HistoryStyle => {
            let style = if index == 0 {
                None
            } else {
                this.st.read(cx).history_styles.get(index - 1).cloned()
            };
            this.st.update(cx, |s, cx| {
                s.history_style = style;
                s.search_history(cx);
            });
        }
        Pop::PinFile => {
            let entry = {
                let s = this.st.read(cx);
                let q = this.inp.pin_file_query.read(cx).value().to_string();
                pin_file_entries(s, &q).get(index).cloned()
            };
            if let Some(pat) = entry {
                this.st
                    .update(cx, |s, cx| s.pin_context_pattern(pat, prompt, cx));
            }
        }
        Pop::Attachments => {
            let count = this.st.read(cx).attachments.len();
            if index < count {
                this.remove_attachment_from_pop(index, window, cx);
            } else {
                this.pick_attachments(cx);
            }
            return;
        }
        Pop::MiniAnchor => {
            if let Some(anchor) = crate::prefs::MiniAnchor::ALL.get(index).copied() {
                this.set_mini_anchor(anchor, 500, window, cx);
            }
        }
        Pop::DirectiveSkill => {
            let options = {
                let s = this.st.read(cx);
                let ui = Ui {
                    p: &crate::theme::DARK,
                    fonts: this.fonts.clone(),
                    l: s.l(),
                };
                directive_skill_options(&ui, s)
            };
            if let Some((_, mode)) = options.into_iter().nth(index) {
                this.st
                    .update(cx, |s, cx| s.set_improve_skill_mode(mode, &prompt, cx));
            } else {
                open_origins_from_directive_popover(this, window, cx);
                return;
            }
        }
        Pop::DirectiveSwarm => {
            let options = {
                let s = this.st.read(cx);
                let ui = Ui {
                    p: &crate::theme::DARK,
                    fonts: this.fonts.clone(),
                    l: s.l(),
                };
                directive_swarm_options(&ui)
            };
            if let Some((_, mode)) = options.into_iter().nth(index) {
                this.st
                    .update(cx, |s, cx| s.set_improve_swarm_mode(mode, &prompt, cx));
            } else {
                open_origins_from_directive_popover(this, window, cx);
                return;
            }
        }
        Pop::Scope => return,
    }
    this.close_pop(window, cx);
}

pub(crate) fn ab_model_profile_id_at(s: &AppState, index: usize) -> Option<String> {
    s.profiles
        .iter()
        .filter(|p| p.enabled)
        .nth(index)
        .map(|p| p.id.clone())
}

pub(super) fn popover_header(
    ui: &Ui,
    title: impl Into<SharedString>,
    right: Option<AnyElement>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .px(px(12.))
        .py(px(8.))
        .border_b_1()
        .border_color(ui.p.border())
        .child(ui.label(title).text_color(ui.p.text()))
        .children(right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use promptlens_core::i18n::Lang;
    use promptlens_core::presets::Profile;

    #[test]
    fn ab_model_picker_filters_disabled_profiles_and_maps_indices() {
        let mut state = AppState::new();
        let mut disabled_first = Profile::from_preset("p-disabled-0", "openai");
        disabled_first.label = "Disabled First (OpenAI)".into();
        disabled_first.enabled = false;

        let mut enabled_a = Profile::from_preset("p-enabled-a", "anthropic");
        enabled_a.label = "Enabled Alpha (Anthropic)".into();
        enabled_a.enabled = true;

        let mut disabled_mid = Profile::from_preset("p-disabled-1", "gemini");
        disabled_mid.label = "Disabled Middle (Gemini)".into();
        disabled_mid.enabled = false;

        let mut enabled_b = Profile::from_preset("p-enabled-b", "openai");
        enabled_b.label = "Enabled Beta (OpenAI)".into();
        enabled_b.enabled = true;

        state.profiles = vec![disabled_first, enabled_a, disabled_mid, enabled_b];

        let ui = Ui {
            p: &crate::theme::DARK,
            fonts: crate::theme::Fonts {
                ui: "Inter".into(),
                mono: "JetBrains Mono".into(),
            },
            l: crate::i18n::L(Lang::En),
        };

        let items_a = menu_items(&ui, &state, Pop::AbModelA);
        let items_b = menu_items(&ui, &state, Pop::AbModelB);
        assert_eq!(items_a.len(), 2);
        assert_eq!(items_b.len(), 2);
        assert!(items_a[0].0.starts_with("Enabled Alpha"));
        assert!(items_a[0].1);
        assert!(items_a[1].0.starts_with("Enabled Beta"));
        assert!(!items_a[1].1);

        assert!(!items_b[0].1);
        assert!(items_b[1].1);

        // Click indices must map to the filtered enabled profiles, skipping disabled ones.
        assert_eq!(
            ab_model_profile_id_at(&state, 0).as_deref(),
            Some("p-enabled-a")
        );
        assert_eq!(
            ab_model_profile_id_at(&state, 1).as_deref(),
            Some("p-enabled-b")
        );
        assert_eq!(ab_model_profile_id_at(&state, 2), None);
    }

    #[test]
    fn ab_slot_recovery_model_lists_enabled_models_and_ignores_composer_ab_mode() {
        use crate::state::{AbCompareMode, AbCompareState, AbSlot, AbSlotId, AbSlotPhase};
        use promptlens_core::context::CancellationToken;

        let mut state = AppState::new();
        let mut disabled = Profile::from_preset("p-disabled", "gemini");
        disabled.label = "Disabled (Gemini)".into();
        disabled.enabled = false;

        let mut enabled_a = Profile::from_preset("p-alpha", "anthropic");
        enabled_a.label = "Alpha (Anthropic)".into();
        enabled_a.enabled = true;

        let mut enabled_b = Profile::from_preset("p-beta", "openai");
        enabled_b.label = "Beta (OpenAI)".into();
        enabled_b.enabled = true;

        state.profiles = vec![disabled, enabled_a, enabled_b];

        let ui = Ui {
            p: &crate::theme::DARK,
            fonts: crate::theme::Fonts {
                ui: "Inter".into(),
                mono: "JetBrains Mono".into(),
            },
            l: crate::i18n::L(Lang::En),
        };

        let make_ab = |mode: AbCompareMode, phase_b: AbSlotPhase| AbCompareState {
            generation: 1,
            mode,
            original_prompt: "Refactor parser".into(),
            sent_prompt: "Refactor parser".into(),
            slot_a: AbSlot {
                slot: AbSlotId::A,
                profile_id: "p-alpha".into(),
                label: "Alpha (Anthropic)".into(),
                variant_label: "Concise".into(),
                quick: QuickSel::Auto,
                phase: AbSlotPhase::Cancelled,
                cancel: CancellationToken::new(),
            },
            slot_b: AbSlot {
                slot: AbSlotId::B,
                profile_id: "p-beta".into(),
                label: "Beta (OpenAI)".into(),
                variant_label: "Detailed".into(),
                quick: QuickSel::Auto,
                phase: phase_b,
                cancel: CancellationToken::new(),
            },
            adopted: None,
            secrets: 0,
            masked_labels: vec![],
            redactions: vec![],
            dropped_attachments: vec![],
            gather_cancel: CancellationToken::new(),
            prepared: None,
            context_block: None,
            assertions: promptlens_core::eval_structure::OutputAssertions::default(),
            origins: vec![],
            skill_label: None,
            swarm_label: None,
        };

        // Diverged composer ab_mode (Style/Structure) during an active Models comparison
        // must not change the recovery picker items away from enabled models.
        for (active_mode, composer_mode, phase_b) in [
            (
                AbCompareMode::Models,
                AbCompareMode::Style,
                AbSlotPhase::failed("rate limited"),
            ),
            (
                AbCompareMode::Models,
                AbCompareMode::Structure,
                AbSlotPhase::Cancelled,
            ),
            (
                AbCompareMode::Style,
                AbCompareMode::Style,
                AbSlotPhase::failed("rate limited"),
            ),
            (
                AbCompareMode::Structure,
                AbCompareMode::Structure,
                AbSlotPhase::Cancelled,
            ),
        ] {
            state.ab_mode = composer_mode;
            state.ab_compare = Some(make_ab(active_mode, phase_b));

            let items_a = menu_items(&ui, &state, Pop::AbSlotRecoveryModel(AbSlotId::A));
            let items_b = menu_items(&ui, &state, Pop::AbSlotRecoveryModel(AbSlotId::B));

            assert_eq!(items_a.len(), 2);
            assert!(items_a[0].0.starts_with("Alpha"));
            assert!(items_a[0].1);
            assert!(items_a[1].0.starts_with("Beta"));
            assert!(!items_a[1].1);

            assert_eq!(items_b.len(), 2);
            assert!(items_b[0].0.starts_with("Alpha"));
            assert!(!items_b[0].1);
            assert!(items_b[1].0.starts_with("Beta"));
            assert!(items_b[1].1);
        }
    }
}
