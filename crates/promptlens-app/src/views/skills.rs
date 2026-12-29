//! Área **Skills**: catálogo, importação e uso na conversa.

use super::{area, chat};
use crate::app::{self, PromptLens};
use crate::i18n::L;
use crate::state::{AppState, Tab};
use crate::theme::{RADIUS_SM, TEXT_SMALL};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, ClipboardItem, Context, Div, ElementId, Entity, ParentElement, PathPromptOptions,
    Styled, Subscription, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputState, Textarea, TextareaState};
use promptlens_core::agent_hub::AgentHub;
use promptlens_core::context::CancellationToken;
use promptlens_core::skills::catalog::{
    CatalogStatus, ImportError, QUESTIONNAIRE, Skill, SkillBlock, SkillCapability, SkillGroup,
    SkillOrigin, SkillPreview, built_in,
};
use promptlens_core::skills::enhance::{
    SkillEnhanceRequest, SkillEnhanceResult, SkillSelectionMode,
};
use std::io::Read as _;
use std::path::Path;
use std::sync::Arc;

/// Maior arquivo aceito na importação (4 MB). Instruções maiores que a janela segura são condensadas no envio.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Modo do gerador dinâmico na tela Skills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GenMode {
    Manual,
    Combined,
    Auto,
}

/// Campos e escolhas de tela.
pub struct View {
    selected: String,
    /// Mostra as importadas em vez das do app.
    mine: bool,
    preview: Option<SkillPreview>,
    problem: Option<&'static str>,
    working: bool,
    gen_mode: GenMode,
    gen_combined: Vec<String>,
    gen_request: Entity<TextareaState>,
    gen_refinement: Entity<InputState>,
    gen_result_editor: Entity<TextareaState>,
    gen_busy: bool,
    gen_error: Option<String>,
    gen_result: Option<SkillEnhanceResult>,
    gen_copied: bool,
}

impl View {
    pub fn new(window: &mut Window, cx: &mut Context<PromptLens>, l: L) -> Self {
        Self {
            selected: QUESTIONNAIRE.to_string(),
            mine: false,
            preview: None,
            problem: None,
            working: false,
            gen_mode: GenMode::Manual,
            gen_combined: vec![QUESTIONNAIRE.to_string()],
            gen_request: app::textarea(window, cx, &l.t("ui.skills_gen_request_ph"), (2, 6)),
            gen_refinement: app::input(window, cx, &l.t("ui.skills_gen_refinement_ph")),
            gen_result_editor: app::textarea(window, cx, "", (6, 16)),
            gen_busy: false,
            gen_error: None,
            gen_result: None,
            gen_copied: false,
        }
    }

    pub fn selected_id(&self) -> Option<&str> {
        (!self.selected.is_empty()).then_some(self.selected.as_str())
    }

    pub fn subscribe(
        &self,
        _window: &mut Window,
        _cx: &mut Context<PromptLens>,
    ) -> Vec<Subscription> {
        Vec::new()
    }

    pub fn set_placeholders(&self, l: L, window: &mut Window, cx: &mut Context<PromptLens>) {
        self.gen_request.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.skills_gen_request_ph"), window, cx)
        });
        self.gen_refinement.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.skills_gen_refinement_ph"), window, cx)
        });
    }
}

/// Começa a skill na conversa aberta, ou em uma nova, e mostra a conversa. A pessoa ainda
/// confirma lá: nada é enviado aqui.
pub fn use_skill(
    this: &mut PromptLens,
    skill_id: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    let current = hub.chat().current_id();
    let Some(id) = current.or_else(|| this.new_chat(false, window, cx)) else {
        return;
    };
    this.open_chat(&id, window, cx);
    chat::start_skill(this, skill_id, window, cx);
}

/// Ação principal da tela (`Ctrl+Enter`).
pub fn confirm(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if this.areas.skills.preview.is_some() {
        install(this, window, cx);
    } else {
        let selected = this.areas.skills.selected.clone();
        let ready = this
            .agents(cx)
            .is_some_and(|hub| hub.catalog(|c| c.find(&selected).is_some_and(Skill::compatible)));
        if ready {
            use_skill(this, &selected, window, cx);
        }
    }
}

/// `Esc`: verdadeiro se voltou um passo dentro da área.
pub fn back(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) -> bool {
    if this.areas.skills.preview.take().is_none() {
        return false;
    }
    this.focus.get("skills-import", cx).focus(window, cx);
    cx.notify();
    true
}

/// A área acabou de ser aberta.
pub fn entered(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let key = if this.areas.skills.preview.is_some() {
        "skills-install".to_string()
    } else {
        format!("skill:{}", this.areas.skills.selected)
    };
    this.focus.get(key, cx).focus(window, cx);
}

/// Lê o arquivo escolhido, com limite de tamanho e só texto.
fn read_skill_file(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    text_of(bytes)
}

fn text_of(bytes: Vec<u8>) -> Option<String> {
    if bytes.len() as u64 > MAX_FILE_BYTES || bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn import_problem(error: ImportError) -> &'static str {
    match error {
        ImportError::Empty => "ui.skills_import_empty",
        ImportError::ReservedName => "ui.skills_import_reserved",
    }
}

fn choose_file(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    this.areas.skills.problem = None;
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    cx.spawn_in(window, async move |this, cx| {
        let Ok(Ok(Some(paths))) = rx.await else {
            return;
        };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        let read = cx
            .background_executor()
            .spawn(async move {
                let text = read_skill_file(&path).ok_or("ui.skills_import_unreadable")?;
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                hub.catalog(|c| c.preview(&text, name.as_deref()))
                    .map_err(import_problem)
            })
            .await;
        let _ = this.update_in(cx, |this, window, cx| {
            match read {
                Ok(preview) => {
                    this.areas.skills.preview = Some(preview);
                    this.focus.get("skills-install", cx).focus(window, cx);
                }
                Err(key) => this.areas.skills.problem = Some(key),
            }
            cx.notify();
        });
    })
    .detach();
}

fn install(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(preview) = this.areas.skills.preview.clone() else {
        return;
    };
    if this.areas.skills.working || preview.unchanged() {
        return;
    }
    this.areas.skills.working = true;
    let id = preview.skill.id.clone();
    this.run_agent(
        window,
        cx,
        |hub| async move {
            promptlens_core::runtime::shared()
                .spawn_blocking(move || {
                    let saved = hub.catalog(|c| c.install(&preview));
                    hub.ring();
                    saved
                })
                .await
                .unwrap_or(false)
        },
        move |this, saved, window, cx| {
            let v = &mut this.areas.skills;
            v.working = false;
            if saved {
                v.preview = None;
                v.problem = None;
                v.mine = true;
                v.selected.clone_from(&id);
                this.focus.get(format!("skill:{id}"), cx).focus(window, cx);
            } else {
                v.problem = Some("ui.skills_save_failed");
            }
            cx.notify();
        },
    );
}

fn remove(this: &mut PromptLens, id: String, window: &mut Window, cx: &mut Context<PromptLens>) {
    if this.areas.skills.working {
        return;
    }
    this.areas.skills.working = true;
    this.run_agent(
        window,
        cx,
        |hub| async move {
            promptlens_core::runtime::shared()
                .spawn_blocking(move || {
                    let removed = hub.catalog(|c| c.remove(&id));
                    hub.ring();
                    removed
                })
                .await
                .unwrap_or(false)
        },
        |this, removed, _, cx| {
            let v = &mut this.areas.skills;
            v.working = false;
            if removed {
                v.selected = QUESTIONNAIRE.to_string();
                v.problem = None;
            } else {
                v.problem = Some("ui.skills_save_failed");
            }
            cx.notify();
        },
    );
}

fn status_key(status: CatalogStatus) -> Option<&'static str> {
    match status {
        CatalogStatus::Ready => None,
        CatalogStatus::Recovered => Some("ui.skills_recovered"),
        CatalogStatus::NewerVersion => Some("ui.skills_newer"),
        CatalogStatus::ReadFailed => Some("ui.skills_read_failed"),
        CatalogStatus::SaveFailed => Some("ui.skills_save_failed"),
    }
}

fn capability_key(capability: SkillCapability) -> &'static str {
    match capability {
        SkillCapability::AsksQuestions => "ui.skills_capability_asks",
        SkillCapability::WritesDocument => "ui.skills_capability_writes",
        SkillCapability::GuidesChat => "ui.skills_capability_guides",
    }
}

fn block_key(block: SkillBlock) -> &'static str {
    match block {
        SkillBlock::NeedsTools => "ui.skills_block_tools",
        SkillBlock::HasScripts => "ui.skills_block_scripts",
        SkillBlock::TooLarge => "ui.skills_block_large",
    }
}

/// O botão da prévia diz o que vai acontecer.
fn import_label(preview: &SkillPreview) -> &'static str {
    if !preview.skill.compatible() {
        "ui.skills_import_inactive"
    } else if preview.installed.is_some() {
        "ui.skills_import_replace"
    } else {
        "ui.skills_import_action"
    }
}

fn element(text: String) -> ElementId {
    ElementId::Name(text.into())
}

/// Origem, versão, licença, idioma e o que a skill faz.
fn facts(ui: &Ui, skill: &Skill) -> Div {
    let built_in = skill.origin == SkillOrigin::BuiltIn;
    let unknown = ui.l.t("ui.skills_unknown").to_string();
    let origin = if built_in {
        ui.l.t("ui.skills_origin_app").to_string()
    } else {
        skill.source.clone().map_or_else(
            || ui.l.t("ui.skills_origin_file").to_string(),
            |name| format!("{} · {name}", ui.l.t("ui.skills_origin_file")),
        )
    };
    let license = skill.license.clone().unwrap_or_else(|| {
        if built_in {
            ui.l.t("ui.skills_license_app").to_string()
        } else {
            unknown.clone()
        }
    });
    let language = skill.language.clone().unwrap_or_else(|| {
        if built_in {
            ui.l.t("ui.skills_language_request").to_string()
        } else {
            unknown
        }
    });
    let mut out = area::panel(ui);
    for (label, value) in [
        ("ui.skills_fact_origin", origin),
        ("ui.skills_fact_version", skill.version.to_string()),
        ("ui.skills_fact_license", license),
        ("ui.skills_fact_language", language),
        (
            "ui.skills_fact_capability",
            ui.l.t(capability_key(skill.capability)).to_string(),
        ),
    ] {
        out = out.child(
            div()
                .flex()
                .gap(px(10.))
                .child(
                    ui.label(ui.l.t(label))
                        .w(px(110.))
                        .flex_none()
                        .text_color(ui.p.muted()),
                )
                .child(ui.body_sm(value).flex_1().min_w_0()),
        );
    }
    out
}

fn side(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &Arc<AgentHub>,
    cx: &Context<PromptLens>,
) -> Div {
    let v = &this.areas.skills;
    let lang = ui.l.lang();
    let (skills, status, writable) = hub.catalog(|c| {
        let list: Vec<&Skill> = if v.mine {
            c.imported().iter().collect()
        } else {
            promptlens_core::skills::catalog::built_in()
                .iter()
                .collect()
        };
        let list: Vec<(String, String, SkillGroup, bool)> = list
            .into_iter()
            .map(|s| {
                (
                    s.id.clone(),
                    s.title(lang).to_string(),
                    s.group,
                    s.compatible(),
                )
            })
            .collect();
        (list, c.status(), c.writable())
    });
    let mut filters = div().flex().flex_wrap().gap(px(6.));
    for (mine, key, label) in [
        (false, "skills-filter-app", "ui.skills_filter_app"),
        (true, "skills-filter-mine", "ui.skills_filter_mine"),
    ] {
        filters = filters.child(
            area::chip(
                ui,
                key,
                if v.mine == mine { "◉" } else { "○" },
                ui.l.t(label),
                v.mine == mine,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| {
                this.areas.skills.mine = mine;
                cx.notify();
            }),
        );
    }
    let mut out = div()
        .child(area::side_header(
            ui,
            ui.l.t("ui.nav_skills"),
            ui.l.t("ui.skills_subtitle"),
        ))
        .child(filters);
    if let Some(key) = status_key(status) {
        out = out.child(area::notice(ui, ui.l.t(key)));
    }
    if v.mine && skills.is_empty() {
        out = out
            .child(ui.label(ui.l.t("ui.skills_mine_empty_title")))
            .child(ui.body_sm(ui.l.t("ui.skills_mine_empty_body")));
    }
    let mut group = None;
    for (id, title, of, compatible) in skills {
        if group != Some(of) {
            group = Some(of);
            let label = match of {
                SkillGroup::Discovery => Some("ui.skills_group_discovery"),
                SkillGroup::Production => Some("ui.skills_group_production"),
                SkillGroup::Imported => None,
            };
            if let Some(label) = label {
                out = out.child(ui.micro(ui.l.t(label)).pt(px(8.)).text_color(ui.p.muted()));
            }
        }
        let active = v.preview.is_none() && v.selected == id;
        let key = format!("skill:{id}");
        out = out.child(
            area::side_item(
                ui,
                element(key.clone()),
                if compatible { "⚡" } else { "⊘" },
                title,
                active,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| {
                let v = &mut this.areas.skills;
                v.selected.clone_from(&id);
                v.preview = None;
                v.problem = None;
                cx.notify();
            }),
        );
    }
    let can_import = writable && !v.working;
    out.child(
        div().flex().pt(px(8.)).child(
            ui.btn_secondary_state(
                "skills-import",
                ui.l.t("ui.skills_import"),
                can_import,
                this.focus.get("skills-import", cx),
            )
            .when(can_import, |b| b.on_activate(cx, choose_file)),
        ),
    )
    .child(area::project_context(ui, s))
}

fn preview_view(
    this: &PromptLens,
    ui: &Ui,
    preview: &SkillPreview,
    cx: &Context<PromptLens>,
) -> Div {
    let skill = &preview.skill;
    let lang = ui.l.lang();
    let mut out = div()
        .child(area::main_title(ui, ui.l.t("ui.skills_import_title")))
        .child(ui.title_md(skill.title(lang).to_string()))
        .child(ui.body_sm(skill.summary(lang).to_string()));
    if preview.unchanged() {
        out = out.child(area::notice(ui, ui.l.t("ui.skills_import_unchanged")));
    } else if let Some(old) = &preview.installed {
        out = out.child(area::notice(
            ui,
            ui.l.f(
                "ui.skills_import_conflict",
                &[
                    ("old", &old.version.to_string()),
                    ("new", &skill.version.to_string()),
                ],
            ),
        ));
    }
    for block in &skill.blocks {
        out = out.child(area::notice(ui, ui.l.t(block_key(*block))));
    }
    out = out
        .child(facts(ui, skill))
        .child(ui.label(ui.l.t("ui.skills_instructions")))
        .child(area::panel(ui).child(ui.mono(skill.instructions.clone(), TEXT_SMALL)));
    let ready = !preview.unchanged() && !this.areas.skills.working;
    out.child(
        area::cta(
            ui,
            "skills-install",
            ui.l.t(import_label(preview)),
            ready,
            this.focus.get("skills-install", cx),
        )
        .when(ready, |b| b.on_activate(cx, install)),
    )
    .child(
        div().flex().child(
            ui.btn_ghost(
                "skills-cancel",
                ui.l.t("ui.skills_cancel"),
                this.focus.get("skills-cancel", cx),
            )
            .on_activate(cx, |this, window, cx| {
                back(this, window, cx);
            }),
        ),
    )
}

fn detail(this: &PromptLens, ui: &Ui, hub: &Arc<AgentHub>, cx: &Context<PromptLens>) -> Div {
    let v = &this.areas.skills;
    let skill = hub.catalog(|c| c.find(&v.selected).cloned());
    let Some(skill) = skill else {
        return div().child(area::notice(ui, ui.l.t("ui.skills_missing")));
    };
    let lang = ui.l.lang();
    let mut out = div()
        .child(area::main_title(ui, skill.title(lang).to_string()))
        .child(ui.text(skill.summary(lang).to_string()));
    if !skill.compatible() {
        out = out.child(area::notice(ui, ui.l.t("ui.skills_inactive")));
    }
    if skill.has_unexecuted_references() {
        out = out.child(area::notice(ui, ui.l.t("ui.skills_gen_ref_note")));
    }
    for block in &skill.blocks {
        out = out.child(area::notice(ui, ui.l.t(block_key(*block))));
    }
    out = out.child(facts(ui, &skill));
    if skill.compatible() {
        let current = hub.chat().current_id();
        let id = skill.id.clone();
        out = out.child(
            area::cta(
                ui,
                "skills-use",
                ui.l.t("ui.skills_use"),
                true,
                this.focus.get("skills-use", cx),
            )
            .on_activate(cx, move |this, window, cx| use_skill(this, &id, window, cx)),
        );
        if current.is_some() {
            let id = skill.id.clone();
            out = out.child(
                div().flex().child(
                    ui.btn_secondary(
                        "skills-use-new",
                        ui.l.t("ui.skills_use_new"),
                        this.focus.get("skills-use-new", cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        if this.new_chat(false, window, cx).is_some() {
                            use_skill(this, &id, window, cx);
                        }
                    }),
                ),
            );
        }
    }
    if skill.origin == SkillOrigin::Imported {
        let key = format!("skills-remove:{}", skill.id);
        let armed = this.is_armed(&key);
        let id = skill.id.clone();
        out = out
            .child(ui.body_sm(ui.l.t("ui.skills_remove_note")))
            .child(
                div().flex().child(
                    ui.btn_confirm(
                        "skills-remove",
                        ui.l.t("ui.skills_remove"),
                        armed,
                        this.focus.get("skills-remove", cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        if this.confirm_click(&key, cx) {
                            remove(this, id.clone(), window, cx);
                        }
                    }),
                ),
            );
    }
    let instructions = if skill.origin == SkillOrigin::Imported {
        skill.instructions
    } else {
        join_wrapped_lines(&skill.instructions)
    };
    out.child(ui.label(ui.l.t("ui.skills_instructions")))
        .child(area::panel(ui).child(ui.mono(instructions, TEXT_SMALL)))
        .child(generator_panel(this, ui, hub, cx))
}

fn run_generate(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if this.areas.skills.gen_busy {
        return;
    }
    let request_text = this.areas.skills.gen_request.read(cx).value().to_string();
    let refinement_text = this
        .areas
        .skills
        .gen_refinement
        .read(cx)
        .value()
        .to_string();
    let lang = match this.st.read(cx).lang {
        promptlens_core::i18n::Lang::PtBr => "pt-BR",
        promptlens_core::i18n::Lang::En => "en",
    }
    .to_string();
    let mode = match this.areas.skills.gen_mode {
        GenMode::Manual => SkillSelectionMode::Manual(this.areas.skills.selected.clone()),
        GenMode::Combined => {
            if this.areas.skills.gen_combined.is_empty() {
                this.areas.skills.gen_error = Some(
                    this.st
                        .read(cx)
                        .l()
                        .t("ui.skills_gen_none_selected")
                        .to_string(),
                );
                cx.notify();
                return;
            }
            SkillSelectionMode::Combined(this.areas.skills.gen_combined.clone())
        }
        GenMode::Auto => SkillSelectionMode::Auto,
    };
    let req = SkillEnhanceRequest {
        request: request_text,
        mode,
        refinement: (!refinement_text.trim().is_empty()).then_some(refinement_text),
        language: lang,
    };
    this.areas.skills.gen_busy = true;
    this.areas.skills.gen_error = None;
    this.areas.skills.gen_copied = false;
    cx.notify();

    this.run_agent(
        window,
        cx,
        move |hub| async move {
            let cancel = CancellationToken::new();
            hub.enhance_with_skills(&req, &cancel).await
        },
        |this, outcome, window, cx| {
            let v = &mut this.areas.skills;
            v.gen_busy = false;
            match outcome {
                Ok(result) => {
                    v.gen_error = None;
                    v.gen_result_editor.update(cx, |editor, cx| {
                        editor.set_value(result.prompt_markdown.clone(), window, cx);
                    });
                    v.gen_result = Some(result);
                }
                Err(err) => {
                    v.gen_error = Some(err.to_string());
                }
            }
            cx.notify();
        },
    );
}

fn generator_panel(
    this: &PromptLens,
    ui: &Ui,
    hub: &Arc<AgentHub>,
    cx: &Context<PromptLens>,
) -> Div {
    let v = &this.areas.skills;
    let lang = ui.l.lang();
    let catalog: Vec<(String, String)> = hub.catalog(|c| {
        built_in()
            .iter()
            .chain(c.imported().iter())
            .filter(|s| s.usable_for_prompt())
            .map(|s| (s.id.clone(), s.title(lang).to_string()))
            .collect()
    });

    let mut mode_row = div().flex().flex_wrap().gap(px(6.));
    for (mode, key, label) in [
        (
            GenMode::Manual,
            "skills-gen-manual",
            "ui.skills_gen_mode_manual",
        ),
        (
            GenMode::Combined,
            "skills-gen-combined",
            "ui.skills_gen_mode_combined",
        ),
        (GenMode::Auto, "skills-gen-auto", "ui.skills_gen_mode_auto"),
    ] {
        mode_row = mode_row.child(
            area::chip(
                ui,
                key,
                if v.gen_mode == mode { "◉" } else { "○" },
                ui.l.t(label),
                v.gen_mode == mode,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| {
                this.areas.skills.gen_mode = mode;
                this.areas.skills.gen_error = None;
                cx.notify();
            }),
        );
    }

    let mut panel = area::panel(ui)
        .gap(px(10.))
        .child(ui.title_md(ui.l.t("ui.skills_gen_title")))
        .child(ui.body_sm(ui.l.t("ui.skills_gen_subtitle")))
        .child(mode_row);

    if v.gen_mode == GenMode::Combined {
        let mut picks = div().flex().flex_wrap().gap(px(6.));
        for (id, title) in catalog {
            let active = v.gen_combined.iter().any(|x| x == &id);
            let key = format!("skills-gen-pick:{id}");
            picks = picks.child(
                area::chip(
                    ui,
                    element(key.clone()),
                    if active { "✓" } else { "+" },
                    title,
                    active,
                    this.focus.get(key, cx),
                )
                .on_activate(cx, move |this, _, cx| {
                    let list = &mut this.areas.skills.gen_combined;
                    if let Some(pos) = list.iter().position(|x| x == &id) {
                        list.remove(pos);
                    } else {
                        list.push(id.clone());
                    }
                    this.areas.skills.gen_error = None;
                    cx.notify();
                }),
            );
        }
        panel = panel.child(picks);
    }

    panel = panel
        .child(ui.label(ui.l.t("ui.skills_gen_request")))
        .child(
            div()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(ui.p.border())
                .bg(ui.p.surface())
                .px(px(8.))
                .py(px(6.))
                .child(Textarea::new(&v.gen_request)),
        )
        .child(ui.label(ui.l.t("ui.skills_gen_refinement")))
        .child(
            div()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(ui.p.border())
                .bg(ui.p.surface())
                .px(px(8.))
                .py(px(4.))
                .child(Input::new(&v.gen_refinement).cleanable(false)),
        )
        .child(
            div().flex().flex_wrap().gap(px(8.)).child(
                area::cta(
                    ui,
                    "skills-gen-run",
                    ui.l.t(if v.gen_busy {
                        "ui.skills_gen_running"
                    } else {
                        "ui.skills_gen_run"
                    }),
                    !v.gen_busy,
                    this.focus.get("skills-gen-run", cx),
                )
                .when(!v.gen_busy, |b| b.on_activate(cx, run_generate)),
            ),
        );

    if let Some(err) = &v.gen_error {
        panel = panel.child(area::notice(ui, err.clone())).child(
            div().flex().child(
                ui.btn_secondary(
                    "skills-gen-retry",
                    ui.l.t("ui.skills_gen_retry"),
                    this.focus.get("skills-gen-retry", cx),
                )
                .on_activate(cx, run_generate),
            ),
        );
    }

    if let Some(result) = &v.gen_result {
        if !result.applied_skills.is_empty() {
            panel = panel.child(ui.body_sm(format!(
                "{}: {}",
                ui.l.t("ui.skills_gen_applied"),
                result.applied_skills.join(", ")
            )));
        }
        if let Some(reason) = &result.selection_reason {
            panel =
                panel.child(ui.body_sm(format!("{}: {reason}", ui.l.t("ui.skills_gen_reason"))));
        }
        for warning in &result.warnings {
            panel = panel.child(area::notice(ui, warning.clone()));
        }
        panel = panel
            .child(ui.label(ui.l.t("ui.skills_gen_result")))
            .child(
                div()
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(ui.p.border())
                    .bg(ui.p.surface())
                    .px(px(8.))
                    .py(px(6.))
                    .child(Textarea::new(&v.gen_result_editor)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        ui.btn_secondary(
                            "skills-gen-copy",
                            ui.l.t(if v.gen_copied {
                                "ui.skills_gen_copied"
                            } else {
                                "ui.skills_gen_copy"
                            }),
                            this.focus.get("skills-gen-copy", cx),
                        )
                        .on_activate(cx, |this, _, cx| {
                            let text = this
                                .areas
                                .skills
                                .gen_result_editor
                                .read(cx)
                                .value()
                                .to_string();
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                            this.areas.skills.gen_copied = true;
                            cx.notify();
                        }),
                    )
                    .child(
                        ui.btn_secondary(
                            "skills-gen-send-improve",
                            ui.l.t("ui.skills_gen_send_improve"),
                            this.focus.get("skills-gen-send-improve", cx),
                        )
                        .on_activate(cx, |this, window, cx| {
                            let text = this
                                .areas
                                .skills
                                .gen_result_editor
                                .read(cx)
                                .value()
                                .to_string();
                            this.set_composer(&text, window, cx);
                            this.set_tab(Tab::Improve, window, cx);
                        }),
                    ),
            );
    }

    panel
}

/// As skills do aplicativo têm quebras de linha do código-fonte e o painel já quebra sozinho.
/// Junta só as linhas do mesmo parágrafo: linhas em branco, títulos e listas ficam onde estão.
fn join_wrapped_lines(text: &str) -> String {
    let is_heading = |line: &str| line.starts_with('#');
    let is_item = |line: &str| {
        let line = line.trim_start();
        let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
        line.starts_with("- ")
            || line.starts_with("* ")
            || (digits.len() < line.len() && digits.starts_with(". "))
    };
    let mut out = String::with_capacity(text.len());
    let mut previous = "";
    for (i, line) in text.lines().enumerate() {
        if i > 0 {
            let keep = line.trim().is_empty()
                || previous.trim().is_empty()
                || is_heading(line)
                || is_heading(previous)
                || is_item(line);
            out.push(if keep { '\n' } else { ' ' });
        }
        out.push_str(line);
        previous = line;
    }
    out
}

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let Some(hub) = s.agents() else {
        return area::frame("skills", ui, width, div(), area::unavailable(ui, s));
    };
    let v = &this.areas.skills;
    let mut main = div().flex().flex_col().gap(px(14.));
    if let Some(key) = v.problem {
        main = main.child(area::notice(ui, ui.l.t(key)));
    }
    let body = match &v.preview {
        Some(preview) => preview_view(this, ui, preview, cx),
        None => detail(this, ui, hub, cx),
    };
    main = main.child(body.flex().flex_col().gap(px(14.)));
    area::frame("skills", ui, width, side(this, ui, s, hub, cx), main)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_instructions_keep_headings_and_lists() {
        assert_eq!(
            join_wrapped_lines(
                "Um texto\nquebrado.\n\n## Saída\nSeções:\n- a\n- b\ncontinua\n1. c"
            ),
            "Um texto quebrado.\n\n## Saída\nSeções:\n- a\n- b continua\n1. c"
        );
    }

    #[test]
    fn only_small_text_files_are_read() {
        assert_eq!(text_of(b"oi".to_vec()).as_deref(), Some("oi"));
        assert_eq!(text_of(b"a\0b".to_vec()), None);
        assert_eq!(text_of(vec![0xff, 0xfe]), None);
        assert_eq!(text_of(vec![b'a'; MAX_FILE_BYTES as usize + 1]), None);
    }

    #[test]
    fn every_status_but_ready_is_explained() {
        assert_eq!(status_key(CatalogStatus::Ready), None);
        assert_eq!(
            status_key(CatalogStatus::NewerVersion),
            Some("ui.skills_newer")
        );
        assert_eq!(
            import_problem(ImportError::ReservedName),
            "ui.skills_import_reserved"
        );
    }
}
