use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PopoverFocusItem {
    ProjectFilter,
    PinFileQuery,
    QuickSearch,
    Key(String),
}

#[derive(Default)]
pub(super) struct PopoverFocusQueries<'a> {
    pub(super) project_filter: &'a str,
    pub(super) pin_file_query: &'a str,
    pub(super) quick_matches: &'a [QuickPromptMatch<'a>],
    pub(super) style_query: &'a str,
}

pub(super) fn show_projects_empty(filter: &str, entries_empty: bool) -> bool {
    !filter.trim().is_empty() && entries_empty
}

pub(super) fn popover_focus_items(
    pop: Pop,
    ui: &Ui,
    s: &AppState,
    queries: PopoverFocusQueries<'_>,
) -> Vec<PopoverFocusItem> {
    match pop {
        Pop::Projects => {
            let entries = project_entries(s, queries.project_filter);
            let mut items = Vec::with_capacity(entries.len() * 2 + 3);
            items.push(PopoverFocusItem::ProjectFilter);
            for pr in entries
                .iter()
                .filter(|p| p.pinned)
                .chain(entries.iter().filter(|p| !p.pinned))
            {
                items.push(PopoverFocusItem::Key(format!("pop-proj:{}", pr.key)));
                items.push(PopoverFocusItem::Key(format!("pop-pin:{}", pr.key)));
            }
            items.push(PopoverFocusItem::Key("pop-proj-none".into()));
            items.push(PopoverFocusItem::Key("pop-proj-add".into()));
            items
        }
        Pop::PinFile => {
            let pinned_count = s.active_project_filters().always_include.len();
            let entry_count = pin_file_entries(s, queries.pin_file_query).len();
            let mut items = Vec::with_capacity(1 + pinned_count + entry_count);
            items.push(PopoverFocusItem::PinFileQuery);
            for i in 0..pinned_count {
                items.push(PopoverFocusItem::Key(format!("pop-unpin:{i}")));
            }
            for i in 0..entry_count {
                items.push(PopoverFocusItem::Key(format!("pop-pin-file:{i}")));
            }
            items
        }
        Pop::QuickPrompts => {
            let mut items = Vec::with_capacity(queries.quick_matches.len() + 4);
            items.push(PopoverFocusItem::QuickSearch);
            items.push(PopoverFocusItem::Key("qp-scope-all".into()));
            items.push(PopoverFocusItem::Key("qp-scope-project".into()));
            items.push(PopoverFocusItem::Key("qp-scope-global".into()));
            for m in queries.quick_matches {
                items.push(PopoverFocusItem::Key(format!("pop-quick:{}", m.prompt.id)));
            }
            items
        }
        Pop::Level => (0..LEVELS.len())
            .map(|i| PopoverFocusItem::Key(format!("pop-level:{i}")))
            .collect(),
        Pop::Skills => (0..skill_entries(ui, s).len())
            .map(|i| PopoverFocusItem::Key(format!("pop-skill:{i}")))
            .collect(),
        Pop::Cli => (0..s.clis.len())
            .map(|i| PopoverFocusItem::Key(format!("pop-cli:{i}")))
            .chain(std::iter::once(PopoverFocusItem::Key("pop-cli-wt".into())))
            .collect(),
        Pop::Model => s
            .profiles
            .iter()
            .map(|profile| PopoverFocusItem::Key(format!("pop-model:{}", profile.id)))
            .chain(std::iter::once(PopoverFocusItem::Key(
                "pop-model-configure".into(),
            )))
            .collect(),
        Pop::Attachments => (0..s.attachments.len())
            .map(|i| PopoverFocusItem::Key(format!("pop-rm-attachment:{i}")))
            .chain(std::iter::once(PopoverFocusItem::Key(
                "pop-attach-more".into(),
            )))
            .collect(),
        Pop::MiniAnchor => (0..crate::prefs::MiniAnchor::ALL.len())
            .map(|i| PopoverFocusItem::Key(format!("pop-mini-anchor:{i}")))
            .collect(),
        Pop::Scope => {
            let mut items: Vec<PopoverFocusItem> = (0..promptlens_core::scope::ScopeMode::ALL
                .len())
                .map(|i| PopoverFocusItem::Key(format!("scope-mode:{i}")))
                .collect();
            if let Some(preview) = s.scope_preview.as_ref() {
                if preview.changed {
                    items.push(PopoverFocusItem::Key("scope-apply".into()));
                }
                if preview.has_existing_scope {
                    items.push(PopoverFocusItem::Key("scope-original".into()));
                }
            }
            items.push(PopoverFocusItem::Key("scope-cancel".into()));
            items
        }
        Pop::DirectiveSkill => (0..directive_skill_options(ui, s).len())
            .map(|i| PopoverFocusItem::Key(format!("pop-directive-skill:{i}")))
            .chain(std::iter::once(PopoverFocusItem::Key(
                "pop-directive-skill-origins".into(),
            )))
            .collect(),
        Pop::DirectiveSwarm => (0..directive_swarm_options(ui).len())
            .map(|i| PopoverFocusItem::Key(format!("pop-directive-swarm:{i}")))
            .chain(std::iter::once(PopoverFocusItem::Key(
                "pop-directive-swarm-origins".into(),
            )))
            .collect(),
        Pop::Style => (0..matching_styles(ui, s, queries.style_query).len())
            .map(|i| PopoverFocusItem::Key(format!("pop-menu:{i}")))
            .collect(),
        other => (0..menu_items(ui, s, other).len())
            .map(|i| PopoverFocusItem::Key(format!("pop-menu:{i}")))
            .collect(),
    }
}

pub fn pin_file_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    window: &Window,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let query = this.inp.pin_file_query.read(cx).value().to_string();
    let query_focused = this
        .inp
        .pin_file_query
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let trimmed = query.trim().replace('\\', "/");
    let entries = pin_file_entries(s, &query);
    let pinned_patterns = s.active_project_filters().always_include;
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.pin_file_title"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(
            div().flex_none().px(px(10.)).py(px(8.)).child(
                ui.field_frame()
                    .when(query_focused, |d| {
                        d.border_color(p.primary()).shadow(focus_ring(p))
                    })
                    .child(
                        gpui_component::input::Input::new(&this.inp.pin_file_query)
                            .appearance(false)
                            .bordered(false),
                    ),
            ),
        )
        .when(!pinned_patterns.is_empty(), |d| {
            d.child(
                div()
                    .flex_none()
                    .px(px(10.))
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(p.border())
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .children(pinned_patterns.iter().enumerate().map(|(i, pat)| {
                        let pat_rm = pat.clone();
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(p.primary())
                            .bg(p.primary_tint())
                            .child(ui.mono(pat.clone(), TEXT_MICRO).text_color(p.primary()))
                            .child(
                                div()
                                    .id(("pop-unpin", i))
                                    .px(px(2.))
                                    .cursor_pointer()
                                    .text_size(px(TEXT_MICRO))
                                    .text_color(p.primary())
                                    .focusable_ring(this.focus.get(format!("pop-unpin:{i}"), cx), p)
                                    .aria_label(format!("{}: {pat}", ui.l.t("ui.unpin_file")))
                                    .child("×")
                                    .on_activate(cx, move |this, _w, cx| {
                                        let prompt = this.composer_text(cx);
                                        let pat = pat_rm.clone();
                                        this.st.update(cx, |s, cx| {
                                            s.unpin_context_item(&pat, prompt, cx)
                                        });
                                    }),
                            )
                    })),
            )
        })
        .child(
            div()
                .id("pin-file-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&this.pop_scroll)
                .px(px(6.))
                .pb(px(6.))
                .flex()
                .flex_col()
                .when(entries.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(10.))
                            .py(px(10.))
                            .child(ui.micro(ui.l.t("ui.pin_files_empty")).text_color(p.muted())),
                    )
                })
                .children(entries.into_iter().enumerate().map(|(i, path)| {
                    let is_custom =
                        i == 0 && !trimmed.is_empty() && !s.project_files.contains(&path);
                    let already_pinned = pinned_patterns.contains(&path);
                    let active = this.pop_sel == i;
                    let label = if is_custom {
                        ui.l.f("ui.pin_pattern_action", &[("pattern", &path)])
                    } else {
                        path.clone()
                    };
                    ui.menu_row(
                        ("pin-file-row", i),
                        active,
                        this.focus.get(format!("pop-pin-file:{i}"), cx),
                    )
                    .justify_between()
                    .when(active, |d| d.border_l_2().border_color(p.primary()))
                    .child(
                        ui.mono(label, TEXT_SMALL)
                            .text_color(if is_custom || already_pinned {
                                p.primary()
                            } else {
                                p.text()
                            })
                            .truncate(),
                    )
                    .when(already_pinned, |d| {
                        d.child(ui.micro(ui.l.t("ui.pinned_badge")).text_color(p.primary()))
                    })
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::PinFile, i, window, cx)
                    })
                })),
        )
        .into_any_element()
}

/// Camada de popover: captura o foco/teclado enquanto está aberta e fecha ao clicar fora.
pub(super) fn profile_is_ready(s: &AppState, profile: &promptlens_core::presets::Profile) -> bool {
    if !profile.enabled {
        return false;
    }
    if !promptlens_core::presets::needs_key(profile) {
        return true;
    }
    matches!(
        s.key_sources.get(&profile.id),
        Some(
            promptlens_core::presets::KeySource::Secret
                | promptlens_core::presets::KeySource::Env
                | promptlens_core::presets::KeySource::Subscription
                | promptlens_core::presets::KeySource::NotNeeded
        )
    )
}

pub(super) fn has_active_image_attachments(s: &AppState) -> bool {
    s.attachments
        .iter()
        .any(promptlens_core::attachments::SavedAttachment::is_image)
}

pub(super) fn profile_shows_vision_badge(
    s: &AppState,
    profile: &promptlens_core::presets::Profile,
) -> bool {
    has_active_image_attachments(s)
        && promptlens_core::attachments::image_support(profile)
            != promptlens_core::attachments::ImageSupport::None
}

pub fn model_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let count = s.profiles.len();
    let configure_idx = count;
    let vision_label = ui.l.t("ui.model_vision");
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_none()
                .items_start()
                .justify_between()
                .gap(px(8.))
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(p.border())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            ui.label(ui.l.t("ui.switch_model_title"))
                                .text_color(p.text()),
                        )
                        .child(
                            ui.micro(ui.l.t("ui.switch_model_subtitle"))
                                .text_color(p.muted()),
                        ),
                )
                .child(ui.kbd("Esc")),
        )
        .child(
            div()
                .id("model-pop-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&this.pop_scroll)
                .p(px(6.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(s.profiles.iter().enumerate().map(|(i, profile)| {
                    let active = this.pop_sel == i;
                    let ready = profile_is_ready(s, profile);
                    let show_vision = profile_shows_vision_badge(s, profile);
                    let model = promptlens_core::presets::effective_model(profile);
                    let name = profile.label.split(" (").next().unwrap_or(&profile.label);
                    let display = if model.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name} · {model}")
                    };
                    let badge_label = if ready {
                        ui.l.t("ui.model_ready")
                    } else {
                        ui.l.t("ui.model_offline")
                    };
                    let badge = div()
                        .flex_none()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .when(ready, |b| {
                            b.border_color(p.success())
                                .bg(p.success_tint())
                                .child(ui.micro(badge_label.clone()).text_color(p.success()))
                        })
                        .when(!ready, |b| {
                            b.border_color(p.border())
                                .bg(p.surface())
                                .child(ui.micro(badge_label.clone()).text_color(p.muted()))
                        });
                    let vision_badge = show_vision.then(|| {
                        div()
                            .flex_none()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(p.primary())
                            .bg(p.primary_tint())
                            .child(ui.micro(vision_label.clone()).text_color(p.primary()))
                    });
                    let badges = div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(4.))
                        .child(badge)
                        .children(vision_badge);
                    ui.menu_row(
                        ("model-pop", i),
                        active,
                        this.focus.get(format!("pop-model:{}", profile.id), cx),
                    )
                    .justify_between()
                    .gap(px(8.))
                    .when(active, |d| d.border_l_2().border_color(p.primary()))
                    .child(ui.label(display).min_w_0().truncate().text_color(if ready {
                        p.text()
                    } else {
                        p.muted()
                    }))
                    .child(badges)
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::Model, i, window, cx)
                    })
                })),
        )
        .child(
            div()
                .flex_none()
                .border_t_1()
                .border_color(p.border())
                .p(px(6.))
                .child(
                    ui.menu_row(
                        "model-pop-configure",
                        this.pop_sel == configure_idx,
                        this.focus.get("pop-model-configure", cx),
                    )
                    .justify_between()
                    .when(this.pop_sel == configure_idx, |d| {
                        d.border_l_2().border_color(p.primary())
                    })
                    .child(ui.label(ui.l.t("ui.configure_models")).text_color(p.text()))
                    .child(ui.micro("⚙").text_color(p.muted()))
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::Model, configure_idx, window, cx)
                    }),
                ),
        )
        .into_any_element()
}

pub fn attachments_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let count = s.attachments.len();
    let count_str = count.to_string();
    let title = ui.l.f("ui.attachments_title", &[("count", &count_str)]);
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            title,
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(
            div()
                .id("attachments-pop-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&this.pop_scroll)
                .p(px(6.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(s.attachments.iter().enumerate().map(|(i, attachment)| {
                    let active = this.pop_sel == i;
                    div()
                        .id(("pop-attachment-row", i))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(RADIUS_SM))
                        .when(active, |d| d.bg(p.primary_tint()))
                        .hover(move |h| h.bg(p.hover()))
                        .child(
                            ui.mono(attachment.name.clone(), TEXT_MICRO)
                                .text_color(p.text())
                                .min_w_0()
                                .truncate(),
                        )
                        .child(
                            ui.icon_btn_danger(
                                ("pop-rm-attachment", i),
                                "✕",
                                ui.l.t("ui.remove_attachment"),
                                this.focus.get(format!("pop-rm-attachment:{i}"), cx),
                            )
                            .flex_none()
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    this.remove_attachment_from_pop(i, window, cx);
                                },
                            ),
                        )
                })),
        )
        .child(
            div()
                .flex_none()
                .border_t_1()
                .border_color(p.border())
                .p(px(6.))
                .child(
                    ui.btn_secondary(
                        "pop-attach-more",
                        format!("+ {}", ui.l.t("ui.attach")),
                        this.focus.get("pop-attach-more", cx),
                    )
                    .w_full()
                    .justify_center()
                    .when(this.pop_sel == count, |d| d.border_color(p.primary()))
                    .on_activate(cx, |this, _window, cx| this.pick_attachments(cx)),
                ),
        )
        .into_any_element()
}

pub(super) const MINI_ANCHOR_POP_WIDTH: f32 = 176.0;
pub(super) const MINI_ANCHOR_POP_MAX_HEIGHT: f32 = 200.0;
pub(super) const MINI_ANCHOR_POP_LEFT: f32 = 24.0;
pub(super) const MINI_ANCHOR_POP_TOP: f32 = 38.0;

pub fn mini_anchor_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let effective = s.prefs.effective_mini_anchor();
    const GRID: [[Option<usize>; 3]; 3] = [
        [Some(0), Some(1), Some(2)],
        [Some(3), None, Some(4)],
        [Some(5), Some(6), Some(7)],
    ];
    let rows = GRID.into_iter().enumerate().map(|(row_ix, row)| {
        div()
            .id(("pop-mini-anchor-row", row_ix))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .children(row.into_iter().map(|cell| {
                match cell {
                    Some(idx) => {
                        let anchor = crate::prefs::MiniAnchor::ALL[idx];
                        let active = anchor == effective;
                        let selected = this.pop_sel == idx;
                        let tip = ui.l.t(anchor.label_key());
                        div()
                            .id(("pop-mini-anchor", idx))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(34.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .cursor_pointer()
                            .text_size(px(14.))
                            .when(active, |d| {
                                d.bg(p.primary_tint())
                                    .border_color(p.primary())
                                    .text_color(p.primary())
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(!active && selected, |d| {
                                d.bg(p.hover())
                                    .border_color(p.primary())
                                    .text_color(p.text())
                            })
                            .when(!active && !selected, |d| {
                                d.border_color(p.border())
                                    .text_color(p.text2())
                                    .hover(move |h| h.bg(p.hover()).text_color(p.text()))
                            })
                            .focusable_ring(this.focus.get(format!("pop-mini-anchor:{idx}"), cx), p)
                            .child(anchor.glyph())
                            .tooltip(move |window, cx| {
                                gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                            })
                            .on_activate(cx, move |this, window, cx| {
                                pop_apply(this, Pop::MiniAnchor, idx, window, cx)
                            })
                            .into_any_element()
                    }
                    None => div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(34.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(p.border())
                        .child(div().size(px(6.)).rounded(px(9999.)).bg(p.border()))
                        .into_any_element(),
                }
            }))
    });
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.mini_corner_label"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .p(px(10.))
                .children(rows),
        )
        .into_any_element()
}

pub fn overlay(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    mode: Mode,
    window: &Window,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let pop = this.pop?;
    let viewport = window.viewport_size();
    let (pref_w, pref_max_h) = match pop {
        Pop::Projects => (380.0, if mode == Mode::Mini { 258.0 } else { 340.0 }),
        Pop::PinFile => (420.0, if mode == Mode::Mini { 258.0 } else { 360.0 }),
        Pop::QuickPrompts => (500.0, if mode == Mode::Mini { 268.0 } else { 400.0 }),
        Pop::Level => (380.0, if mode == Mode::Mini { 258.0 } else { 360.0 }),
        Pop::Skills => (440.0, if mode == Mode::Mini { 258.0 } else { 300.0 }),
        Pop::Cli => (320.0, if mode == Mode::Mini { 258.0 } else { 320.0 }),
        Pop::Model => (320.0, if mode == Mode::Mini { 240.0 } else { 280.0 }),
        Pop::AbModelA | Pop::AbModelB | Pop::AbSlotRecoveryModel(_) => {
            (320.0, if mode == Mode::Mini { 240.0 } else { 300.0 })
        }
        Pop::CompareBase => (340.0, if mode == Mode::Mini { 258.0 } else { 320.0 }),
        Pop::EvalStructureA | Pop::EvalStructureB | Pop::EvalProfile | Pop::AbAssertionCase => {
            (320.0, if mode == Mode::Mini { 258.0 } else { 300.0 })
        }
        Pop::Attachments => (224.0, if mode == Mode::Mini { 220.0 } else { 280.0 }),
        Pop::MiniAnchor => (MINI_ANCHOR_POP_WIDTH, MINI_ANCHOR_POP_MAX_HEIGHT),
        Pop::Scope => (
            if mode == Mode::Mini { 360.0 } else { 460.0 },
            if mode == Mode::Mini { 268.0 } else { 440.0 },
        ),
        Pop::DirectiveSkill | Pop::DirectiveSwarm => (
            if mode == Mode::Mini { 280.0 } else { 300.0 },
            if mode == Mode::Mini { 236.0 } else { 300.0 },
        ),
        _ => (300.0, if mode == Mode::Mini { 258.0 } else { 340.0 }),
    };
    let (left, top, right, bottom): (Option<f32>, Option<f32>, Option<f32>, Option<f32>) =
        match (mode, pop) {
            (Mode::Floating, Pop::Projects) => (Some(14.), Some(50.), None, None),
            (Mode::Floating, Pop::QuickPrompts) => (Some(14.), Some(44.), None, None),
            (Mode::Floating, Pop::Level) => (Some(150.), Some(50.), None, None),
            (Mode::Floating, Pop::Skills) => (None, Some(166.), Some(14.), None),
            (Mode::Floating, Pop::DirectiveSkill | Pop::DirectiveSwarm) => {
                (None, Some(166.), Some(14.), None)
            }
            (Mode::Floating, Pop::Cli) => (None, None, Some(14.), Some(58.)),
            (_, Pop::Model | Pop::AbModelA | Pop::AbModelB | Pop::AbSlotRecoveryModel(_))
                if this.pop_anchor.is_some() =>
            {
                let anchor = this.pop_anchor.unwrap_or_default();
                (
                    Some(anchor.x.as_f32() - 20.),
                    Some(anchor.y.as_f32() + 18.),
                    None,
                    None,
                )
            }
            (Mode::Floating, Pop::Model) => (
                Some(if s.has_visible_result() { 112. } else { 14. }),
                None,
                None,
                Some(52.),
            ),
            (Mode::Workbench, Pop::Model) => (None, None, Some(48.), Some(70.)),
            (
                Mode::Workbench,
                Pop::AbModelA | Pop::AbSlotRecoveryModel(crate::state::AbSlotId::A),
            ) => (Some(240.), Some(244.), None, None),
            (
                Mode::Workbench,
                Pop::AbModelB | Pop::AbSlotRecoveryModel(crate::state::AbSlotId::B),
            ) => (Some(380.), Some(244.), None, None),
            (Mode::Workbench, Pop::CompareBase) => (None, Some(120.), Some(24.), None),
            (Mode::Workbench, Pop::EvalStructureA) => (Some(280.), Some(220.), None, None),
            (Mode::Workbench, Pop::EvalStructureB) => (Some(460.), Some(220.), None, None),
            (Mode::Workbench, Pop::EvalProfile) => (Some(640.), Some(220.), None, None),
            (Mode::Workbench, Pop::AbAssertionCase) => (Some(240.), Some(290.), None, None),
            (Mode::Mini, Pop::Model) => (Some(10.), None, None, Some(56.)),
            (Mode::Workbench, Pop::Style | Pop::Level) => (Some(240.), Some(90.), None, None),
            (Mode::Workbench, Pop::Projects) => (Some(216.), Some(44.), None, None),
            (Mode::Workbench, Pop::QuickPrompts) => (Some(240.), Some(60.), None, None),
            (Mode::Workbench, Pop::Skills) => (Some(300.), Some(250.), None, None),
            (Mode::Workbench, Pop::Scope) => (Some(240.), Some(120.), None, None),
            (Mode::Workbench, Pop::Cli) => (None, None, Some(24.), Some(70.)),
            // Ancorado no clique; aberto pelo teclado cai na posição fixa.
            (Mode::Workbench, Pop::HistoryProject | Pop::HistoryModel | Pop::HistoryStyle)
                if this.pop_anchor.is_some() =>
            {
                let anchor = this.pop_anchor.unwrap_or_default();
                (
                    Some(anchor.x.as_f32() - 40.),
                    Some(anchor.y.as_f32() + 18.),
                    None,
                    None,
                )
            }
            (Mode::Workbench, Pop::HistoryProject) => (Some(560.), Some(120.), None, None),
            (Mode::Workbench, Pop::HistoryModel) => (Some(720.), Some(120.), None, None),
            (Mode::Workbench, Pop::HistoryStyle) => (Some(860.), Some(120.), None, None),
            (Mode::Workbench, _) => (Some(240.), Some(360.), None, None),
            (Mode::Floating, _) => (Some(14.), Some(50.), None, None),
            (Mode::Mini, Pop::QuickPrompts) => (Some(10.), Some(38.), None, None),
            (Mode::Mini, Pop::DirectiveSkill | Pop::DirectiveSwarm) => {
                (Some(10.), Some(66.), None, None)
            }
            (Mode::Mini, Pop::Attachments) => (None, Some(66.), Some(10.), None),
            (Mode::Mini, Pop::MiniAnchor) => (
                Some(MINI_ANCHOR_POP_LEFT),
                Some(MINI_ANCHOR_POP_TOP),
                None,
                None,
            ),
            (Mode::Mini, _) => (Some(10.), Some(44.), None, None),
        };
    let placement = clamp_overlay(
        viewport.width.as_f32(),
        viewport.height.as_f32(),
        pref_w,
        pref_max_h,
        OverlayAnchor {
            left,
            top,
            right,
            bottom,
        },
        OVERLAY_MARGIN,
    );
    let quick_matches: Vec<QuickPromptMatch<'_>> = if pop == Pop::QuickPrompts {
        let query = this.inp.quick_search.read(cx).value();
        let project_key = s.project_key();
        s.quick_search_index.search(
            &s.quick_lib,
            project_key.as_deref(),
            this.quick_pop_scope,
            query.as_ref(),
        )
    } else {
        Vec::new()
    };
    let panel = match pop {
        Pop::Projects => projects_popover(
            this,
            ui,
            s,
            placement.width,
            placement.max_height,
            window,
            cx,
        ),
        Pop::PinFile => pin_file_popover(
            this,
            ui,
            s,
            placement.width,
            placement.max_height,
            window,
            cx,
        ),
        Pop::QuickPrompts => quick_prompts_popover(
            this,
            ui,
            &quick_matches,
            placement.width,
            placement.max_height,
            window,
            cx,
        ),
        Pop::Level => level_popover(this, ui, s, placement.width, placement.max_height, cx),
        Pop::Skills => skills_popover(this, ui, s, placement.width, placement.max_height, cx),
        Pop::Cli => cli_popover(this, ui, s, placement.width, placement.max_height, cx),
        Pop::Model => model_popover(this, ui, s, placement.width, placement.max_height, cx),
        Pop::Attachments => {
            attachments_popover(this, ui, s, placement.width, placement.max_height, cx)
        }
        Pop::MiniAnchor => {
            mini_anchor_popover(this, ui, s, placement.width, placement.max_height, cx)
        }
        Pop::Scope => div()
            .id("pop-scope-scroll")
            .w(px(placement.width))
            .max_h(px(placement.max_height))
            .overflow_y_scroll()
            .children(crate::views::improve::scope::panel(this, ui, s, cx))
            .into_any_element(),
        Pop::DirectiveSkill => {
            directive_skill_popover(this, ui, s, placement.width, placement.max_height, cx)
        }
        Pop::DirectiveSwarm => {
            directive_swarm_popover(this, ui, s, placement.width, placement.max_height, cx)
        }
        other => menu_popover(
            this,
            ui,
            s,
            other,
            placement.width,
            placement.max_height,
            cx,
        ),
    };
    let project_filter_text = this.inp.project_filter.read(cx).value().to_string();
    let pin_file_query_text = this.inp.pin_file_query.read(cx).value().to_string();
    let tab_order: Vec<FocusHandle> = popover_focus_items(
        pop,
        ui,
        s,
        PopoverFocusQueries {
            project_filter: &project_filter_text,
            pin_file_query: &pin_file_query_text,
            quick_matches: &quick_matches,
            style_query: &this.style_query,
        },
    )
    .into_iter()
    .map(|item| match item {
        PopoverFocusItem::ProjectFilter => this.inp.project_filter.read(cx).focus_handle(cx),
        PopoverFocusItem::PinFileQuery => this.inp.pin_file_query.read(cx).focus_handle(cx),
        PopoverFocusItem::QuickSearch => this.inp.quick_search.read(cx).focus_handle(cx),
        PopoverFocusItem::Key(key) => this.focus.get(key, cx),
    })
    .collect();
    let anchored = div().absolute().left(px(placement.left));
    let anchored = match placement.vertical {
        VerticalEdge::Top(t) => anchored.top(px(t)),
        VerticalEdge::Bottom(b) => anchored.bottom(px(b)),
    };
    let anchored = anchored
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(panel);
    Some(
        div()
            .id("popover-layer")
            .absolute()
            .inset_0()
            .track_focus(&this.overlay_focus)
            .key_context("PromptLens Popover")
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let no_mods = !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt
                    && !event.keystroke.modifiers.platform;
                if event.keystroke.key == "tab" && no_mods {
                    cx.stop_propagation();
                    trap_modal_tab(&tab_order, event.keystroke.modifiers.shift, window, cx);
                    return;
                }
                this.on_overlay_key(event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_pop(window, cx)),
            )
            .child(anchored)
            .into_any_element(),
    )
}

/// `Testar` / estado da conexão como texto curto colorido.
pub fn conn_label(
    id: impl Into<gpui::ElementId>,
    ui: &Ui,
    conn: Option<&Conn>,
) -> Option<AnyElement> {
    let p = ui.p;
    Some(match conn? {
        Conn::Testing => ui
            .micro(ui.l.t("ui.testing"))
            .flex_none()
            .into_any_element(),
        Conn::Ok(ms) => ui
            .micro(ui.l.f("ui.conn_ok", &[("ms", &ms.to_string())]))
            .text_color(p.success())
            .flex_none()
            .into_any_element(),
        Conn::OnlineModelsDisabled => ui
            .micro(ui.l.t("ui.conn_online_models_disabled"))
            .text_color(p.warning())
            .flex_none()
            .into_any_element(),
        Conn::AuthRequired(error) => {
            let text = error.clone();
            let tip = text.clone();
            div()
                .id(id)
                .min_w_0()
                .max_w(px(360.))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                .child(ui.micro(text).text_color(p.warning()).min_w_0().truncate())
                .into_any_element()
        }
        Conn::Failed(error) => {
            let text = ui.l.f("ui.conn_fail", &[("error", error)]);
            let tip = text.clone();
            div()
                .id(id)
                .min_w_0()
                .max_w(px(360.))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                .child(ui.micro(text).text_color(p.danger()).min_w_0().truncate())
                .into_any_element()
        }
    })
}
