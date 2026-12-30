use super::*;
use gpui::{Div, HighlightStyle, Rgba, SharedString, StyledText};
use std::ops::Range;

fn words(text: &str) -> Vec<Range<usize>> {
    let mut start = 0;
    text.split_inclusive(char::is_whitespace)
        .map(|part| {
            let range = start..start + part.len();
            start = range.end;
            range
        })
        .collect()
}

pub(crate) type Change = (Range<usize>, Range<usize>);

#[derive(Clone)]
pub(crate) struct DiffResult {
    pub(crate) edits: Vec<Change>,
    pub(crate) truncated_large: bool,
}

// Longest common subsequence, with a hard ceiling on the matrix for large pastes.
pub(crate) fn changes(a: &str, b: &str) -> DiffResult {
    if a == b {
        return DiffResult {
            edits: vec![],
            truncated_large: false,
        };
    }
    let (x, y) = (words(a), words(b));
    let (m, n) = (x.len(), y.len());
    let truncated_large = m.saturating_mul(n) > 500_000;
    if truncated_large || m == 0 || n == 0 {
        return DiffResult {
            edits: vec![(0..a.len(), 0..b.len())],
            truncated_large,
        };
    }
    let at = |i: usize, j: usize| i * (n + 1) + j;
    let same = |i: usize, j: usize| a[x[i].clone()] == b[y[j].clone()];
    let mut lcs = vec![0usize; (m + 1) * (n + 1)];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            lcs[at(i, j)] = if same(i, j) {
                1 + lcs[at(i + 1, j + 1)]
            } else {
                lcs[at(i + 1, j)].max(lcs[at(i, j + 1)])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut edits = vec![];
    let left = |i| x.get(i).map_or(a.len(), |r: &Range<usize>| r.start);
    let right = |j| y.get(j).map_or(b.len(), |r: &Range<usize>| r.start);
    while i < m || j < n {
        if i < m && j < n && same(i, j) {
            i += 1;
            j += 1;
            continue;
        }
        let start = (left(i), right(j));
        while i < m || j < n {
            if i < m && j < n && same(i, j) {
                break;
            }
            if j == n || (i < m && lcs[at(i + 1, j)] >= lcs[at(i, j + 1)]) {
                i += 1;
            } else {
                j += 1;
            }
        }
        edits.push((start.0..left(i), start.1..right(j)));
    }
    DiffResult {
        edits,
        truncated_large: false,
    }
}

/// Largura mínima do painel direito para manter os cartões lado a lado.
pub(crate) const STACK_BREAKPOINT_PX: f32 = 520.0;

pub(crate) fn should_stack_sides(pane_w: f32) -> bool {
    pane_w < STACK_BREAKPOINT_PX
}

fn build_side_diff_highlights(
    edits: &[Change],
    after: bool,
    color: Rgba,
) -> Vec<(Range<usize>, HighlightStyle)> {
    edits
        .iter()
        .map(|(a, b)| if after { b } else { a })
        .filter(|r| !r.is_empty())
        .map(|r| {
            (
                r.clone(),
                HighlightStyle {
                    color: Some(color.into()),
                    background_color: Some(color.opacity(0.12).into()),
                    ..Default::default()
                },
            )
        })
        .collect()
}

pub(crate) fn large_diff_banner(ui: &Ui, pad_x: f32, pad_y: f32) -> Div {
    let p = ui.p;
    div()
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.warning())
        .bg(p.warning_tint())
        .child(
            ui.micro(ui.l.t("ui.large_diff_notice"))
                .text_color(p.warning()),
        )
}

pub(crate) fn side_by_side_diff_cards(
    ui: &Ui,
    edits: &[Change],
    before_label: impl Into<SharedString>,
    before_text: &str,
    after_label: impl Into<SharedString>,
    after_text: &str,
    stack_sides: bool,
) -> Div {
    let p = ui.p;
    let card = |after: bool, label: SharedString, value: &str| {
        let color = if after { p.success() } else { p.danger() };
        let marks = build_side_diff_highlights(edits, after, color);
        ui.card()
            .when(!stack_sides, |d| d.flex_1())
            .when(stack_sides, |d| d.w_full())
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .child(
                div()
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(p.border())
                    .child(ui.label(label).text_color(color)),
            )
            .child(div().child(StyledText::new(value.to_owned()).with_highlights(marks)))
    };

    div()
        .flex()
        .when(stack_sides, |d| d.flex_col())
        .gap(px(10.))
        .child(card(false, before_label.into(), before_text))
        .child(card(true, after_label.into(), after_text))
}

pub(crate) struct CompareBaseChoice {
    pub(crate) base: crate::state::CompareBase,
    pub(crate) menu_label: String,
    pub(crate) short_label: String,
    pub(crate) header_label: String,
    pub(crate) text: String,
    pub(crate) restorable: Option<crate::state::Enhanced>,
}

/// Opções disponíveis para o seletor de base em "Ver alterações": Original, pilha `s.undo`
/// da sessão atual e entradas persistidas no SQLite (`s.compare_history_matches`).
pub(crate) fn compare_base_choices(ui: &Ui, s: &AppState) -> Vec<CompareBaseChoice> {
    let Some(r) = &s.result else {
        return Vec::new();
    };
    let mut choices = vec![CompareBaseChoice {
        base: crate::state::CompareBase::Original,
        menu_label: ui.l.t("improve.base_original").to_string(),
        short_label: ui.l.t("improve.base_original").to_string(),
        header_label: ui.l.t("ui.original").to_string(),
        text: r.original.clone(),
        restorable: None,
    }];

    for (idx, entry) in s.undo.iter().enumerate().rev() {
        let Some(other) = entry.result.as_ref() else {
            continue;
        };
        if other.original == r.original && other.text != r.text {
            let model = if other.model.is_empty() {
                ui.l.t("ui.previous_version").to_string()
            } else {
                other.model.clone()
            };
            let source = ui.l.t("improve.base_undo");
            choices.push(CompareBaseChoice {
                base: crate::state::CompareBase::Undo(idx),
                menu_label: format!("{model} · {source}"),
                short_label: format!("{model} ({source})"),
                header_label: model,
                text: other.text.clone(),
                restorable: Some(other.clone()),
            });
        }
    }

    for entry in &s.compare_history_matches {
        if entry.enhanced == r.text {
            continue;
        }
        let model = if entry.model.is_empty() {
            ui.l.t("improve.base_history").to_string()
        } else {
            entry.model.clone()
        };
        let source = ui.l.t("improve.base_history");
        let ms_suffix = if entry.duration_ms > 0 {
            format!(" · {} ms", entry.duration_ms)
        } else {
            String::new()
        };
        let mut restored = r.clone();
        restored.text = entry.enhanced.clone();
        restored.model = model.clone();
        restored.profile_id = (!entry.profile_id.is_empty()).then(|| entry.profile_id.clone());
        restored.ms = u64::try_from(entry.duration_ms.max(0)).unwrap_or(0);
        restored.truncated = false;
        restored.fell_back = None;
        choices.push(CompareBaseChoice {
            base: crate::state::CompareBase::History(entry.id),
            menu_label: format!("{model}{ms_suffix} · {source}"),
            short_label: format!("{source} · {model}"),
            header_label: format!("{model} · {source}"),
            text: entry.enhanced.clone(),
            restorable: Some(restored),
        });
    }

    choices
}

pub(crate) fn panel(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    pane_w: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let Some(r) = &s.result else {
        return div().into_any_element();
    };
    let p = ui.p;
    let stack_sides = should_stack_sides(pane_w);
    let choices = compare_base_choices(ui, s);
    let selected_choice = choices
        .iter()
        .find(|c| c.base == s.compare_base)
        .or_else(|| choices.first());
    let base = selected_choice.map_or(r.original.as_str(), |c| c.text.as_str());
    let base_header = selected_choice.map_or_else(
        || ui.l.t("ui.original").to_string(),
        |c| c.header_label.clone(),
    );
    let base_short = selected_choice.map_or_else(
        || ui.l.t("improve.base_original").to_string(),
        |c| c.short_label.clone(),
    );
    let restorable = selected_choice.and_then(|c| c.restorable.clone());
    let has_alt_bases = choices.len() > 1;
    let diff = this.cached_diff(base, &r.text);
    let edits = &diff.edits;

    let base_btn_label = format!(
        "{} ▾",
        ui.l.f("improve.base_label", &[("name", &base_short)])
    );

    let action_bar = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.card())
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .when(has_alt_bases, |d| {
                    d.child(
                        ui.btn_secondary(
                            "compare-base",
                            base_btn_label,
                            this.focus.get("compare-base", cx),
                        )
                        .on_activate(cx, |this, window, cx| {
                            this.open_pop(Pop::CompareBase, window, cx);
                        }),
                    )
                })
                .when_some(restorable, |d, other| {
                    d.child(
                        ui.btn_secondary(
                            "use-previous",
                            ui.l.t("ui.use_version"),
                            this.focus.get("use-previous", cx),
                        )
                        .on_activate(cx, move |this, _, cx| {
                            this.st.update(cx, |s, cx| {
                                s.switch_result_version_undoable(other.clone(), cx);
                                s.compare_base = crate::state::CompareBase::Original;
                            });
                            this.comparing = false;
                            cx.notify();
                        }),
                    )
                }),
        )
        .child(
            ui.btn_secondary(
                "restore",
                ui.l.t("ui.restore_original"),
                this.focus.get("restore", cx),
            )
            .on_activate(cx, |this, _, cx| {
                this.st.update(cx, |s, cx| {
                    if let Some(r) = &s.result {
                        s.replace_result_text_undoable(r.original.clone(), cx);
                    }
                });
                this.comparing = false;
                cx.notify();
            }),
        );

    let overflow_count = edits.len().saturating_sub(64);
    let hunks_card = (!edits.is_empty()).then(|| {
        ui.card()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        ui.micro(ui.l.t("ui.hunk_revert_title"))
                            .text_color(p.muted()),
                    )
                    .when(overflow_count > 0, |d| {
                        d.child(
                            ui.micro(
                                ui.l.f("ui.hunk_overflow", &[("n", &overflow_count.to_string())]),
                            )
                            .text_color(p.warning()),
                        )
                    }),
            )
            .child(div().flex().flex_wrap().gap(px(6.)).children(
                edits.iter().enumerate().take(64).map(|(i, (a, b))| {
                    let replacement = base[a.clone()].to_owned();
                    let removed = &r.text[b.clone()];
                    let label = if replacement.is_empty() {
                        format!("− {removed}")
                    } else {
                        format!("↶ {replacement}")
                    };
                    let b = b.clone();
                    ui.btn_ghost(
                        ("revert", i),
                        label.chars().take(48).collect::<String>(),
                        this.focus.get(format!("revert:{i}"), cx),
                    )
                    .border_1()
                    .border_color(p.border())
                    .bg(p.surface())
                    .on_activate(cx, move |this, _, cx| {
                        this.st.update(cx, |s, cx| {
                            if let Some(result) = &s.result {
                                let mut text = result.text.clone();
                                if text.get(b.clone()).is_some() {
                                    text.replace_range(b.clone(), &replacement);
                                    s.replace_result_text_undoable(text, cx);
                                }
                            }
                        });
                    })
                }),
            ))
    });

    div()
        .id("revision")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(12.))
        .overflow_y_scroll()
        .child(action_bar)
        .when(diff.truncated_large, |d| {
            d.child(large_diff_banner(ui, 10., 8.))
        })
        .child(side_by_side_diff_cards(
            ui,
            edits,
            format!("− {base_header}"),
            base,
            format!("+ {}", r.model),
            &r.text,
            stack_sides,
        ))
        .children(hunks_card)
        .into_any_element()
}

/// Modo de diff exibido nos cartões da comparação A/B.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AbDiffMode {
    Off,
    #[default]
    VsOriginal,
    CrossAB,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AbSlotDiffView<'a> {
    Plain,
    WaitingForOtherSlot,
    Diff { base: &'a str },
}

pub(crate) fn resolve_ab_slot_diff<'a>(
    mode: AbDiffMode,
    original: &'a str,
    other_phase: &'a crate::state::AbSlotPhase,
) -> AbSlotDiffView<'a> {
    match mode {
        AbDiffMode::Off => AbSlotDiffView::Plain,
        AbDiffMode::VsOriginal => AbSlotDiffView::Diff { base: original },
        AbDiffMode::CrossAB => match other_phase {
            crate::state::AbSlotPhase::Done {
                enhanced: other, ..
            } => AbSlotDiffView::Diff { base: &other.text },
            _ => AbSlotDiffView::WaitingForOtherSlot,
        },
    }
}

fn build_inline_diff_spans(
    ui: &Ui,
    base: &str,
    text: &str,
    diff: &DiffResult,
) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    let p = ui.p;
    let mut merged = String::with_capacity(base.len().max(text.len()) + 32);
    let mut marks = Vec::new();
    let mut cursor = 0usize;
    for (old_r, new_r) in &diff.edits {
        if new_r.start > cursor {
            merged.push_str(&text[cursor..new_r.start]);
        }
        if !old_r.is_empty() {
            let start = merged.len();
            merged.push_str(&base[old_r.clone()]);
            let end = merged.len();
            marks.push((
                start..end,
                HighlightStyle {
                    color: Some(p.danger().into()),
                    background_color: Some(p.danger().opacity(0.14).into()),
                    strikethrough: Some(gpui::StrikethroughStyle {
                        thickness: px(1.),
                        color: Some(p.danger().into()),
                    }),
                    ..Default::default()
                },
            ));
        }
        if !new_r.is_empty() {
            let start = merged.len();
            merged.push_str(&text[new_r.clone()]);
            let end = merged.len();
            marks.push((
                start..end,
                HighlightStyle {
                    color: Some(p.success().into()),
                    background_color: Some(p.success().opacity(0.14).into()),
                    ..Default::default()
                },
            ));
        }
        cursor = new_r.end;
    }
    if cursor < text.len() {
        merged.push_str(&text[cursor..]);
    }
    (merged, marks)
}

fn render_inline_diff_from_result(
    ui: &Ui,
    base: &str,
    text: &str,
    diff: &DiffResult,
) -> StyledText {
    let (merged, marks) = build_inline_diff_spans(ui, base, text, diff);
    StyledText::new(merged).with_highlights(marks)
}

/// Painel lado a lado da comparação A/B em tempo real no Workbench (Melhorar).
pub(crate) fn ab_panel(
    this: &PromptLens,
    ui: &Ui,
    ab: &crate::state::AbCompareState,
    pane_w: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let stack_sides = should_stack_sides(pane_w);
    let diff_mode = this.ab_diff_mode;

    let diff_btn = |id: &'static str, label_key: &'static str, target: AbDiffMode| {
        let active = diff_mode == target;
        div()
            .id(id)
            .px(px(8.))
            .py(px(4.))
            .rounded(px(4.))
            .cursor_pointer()
            .focusable_ring(this.focus.get(id, cx), p)
            .when(active, |d| d.bg(p.primary()).text_color(p.on_primary()))
            .when(!active, |d| {
                d.text_color(p.text2())
                    .hover(move |h| h.bg(p.hover()).text_color(p.text()))
            })
            .child(ui.micro(ui.l.t(label_key)).text_color(if active {
                p.on_primary()
            } else {
                p.text2()
            }))
            .on_activate(cx, move |this, _, cx| {
                if this.ab_diff_mode != target {
                    this.ab_diff_mode = target;
                    cx.notify();
                }
            })
    };

    let directive_badges: Vec<&str> = [ab.skill_label.as_deref(), ab.swarm_label.as_deref()]
        .into_iter()
        .flatten()
        .collect();

    let top_bar = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.card())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .p(px(2.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(p.border())
                .bg(p.surface())
                .child(diff_btn(
                    "ab-diff-off",
                    "improve.ab_diff_mode_off",
                    AbDiffMode::Off,
                ))
                .child(diff_btn(
                    "ab-diff-original",
                    "improve.ab_diff_mode_original",
                    AbDiffMode::VsOriginal,
                ))
                .child(diff_btn(
                    "ab-diff-cross",
                    "improve.ab_diff_mode_cross",
                    AbDiffMode::CrossAB,
                )),
        )
        .when(!directive_badges.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .children(directive_badges.into_iter().map(|label| {
                        div()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(RADIUS_MD))
                            .border_1()
                            .border_color(p.primary())
                            .bg(p.primary_tint())
                            .child(ui.micro(label.to_string()).text_color(p.primary()))
                    })),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(crate::views::shared::origins_toggle_button(
                    this,
                    ui,
                    "ab-origins-toggle",
                    this.ab_origins_open,
                    |this, _, cx| {
                        this.ab_origins_open = !this.ab_origins_open;
                        cx.notify();
                    },
                    cx,
                ))
                .child(
                    ui.btn_ghost(
                        "ab-close",
                        ui.l.t("improve.ab_close"),
                        this.focus.get("ab-close", cx),
                    )
                    .on_activate(cx, |this, _, cx| {
                        this.ab_origins_open = false;
                        this.st.update(cx, |s, cx| s.dismiss_ab_compare(cx));
                    }),
                ),
        );

    let render_slot = |slot: &crate::state::AbSlot, other: &crate::state::AbSlot| {
        let slot_id = slot.slot;
        let slot_tag = match slot_id {
            crate::state::AbSlotId::A => "a",
            crate::state::AbSlotId::B => "b",
        };
        let adopted = ab.adopted == Some(slot_id);
        let latency_badge: Option<AnyElement> = match &slot.phase {
            crate::state::AbSlotPhase::Done { enhanced, .. } => Some(
                div()
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(p.border())
                    .bg(p.surface())
                    .flex_none()
                    .child(
                        ui.mono(format!("{} ms", enhanced.ms), TEXT_MICRO)
                            .text_color(p.text2()),
                    )
                    .into_any_element(),
            ),
            crate::state::AbSlotPhase::Streaming(st) => Some(
                div()
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(p.border())
                    .bg(p.surface())
                    .flex_none()
                    .child(
                        ui.mono(
                            format!("{} ms", st.started_at.elapsed().as_millis()),
                            TEXT_MICRO,
                        )
                        .text_color(p.primary()),
                    )
                    .into_any_element(),
            ),
            crate::state::AbSlotPhase::Gathering => Some(
                ui.micro(ui.l.t("improve.ab_gathering"))
                    .text_color(p.muted())
                    .flex_none()
                    .into_any_element(),
            ),
            crate::state::AbSlotPhase::Cancelled => Some(
                ui.micro(ui.l.t("improve.ab_cancelled"))
                    .text_color(p.muted())
                    .flex_none()
                    .into_any_element(),
            ),
            crate::state::AbSlotPhase::Failed { .. } => None,
        };
        let assertion_badge: Option<AnyElement> = match &slot.phase {
            crate::state::AbSlotPhase::Done {
                assertion_report: Some(report),
                ..
            } if !report.is_empty() => {
                let (fg, bg, border, label_key) = if report.passed() {
                    (
                        p.success(),
                        p.alpha(p.success, 24),
                        p.success(),
                        "improve.ab_assertions_pass",
                    )
                } else {
                    (
                        p.danger(),
                        p.alpha(p.danger, 24),
                        p.danger(),
                        "improve.ab_assertions_fail",
                    )
                };
                Some(
                    div()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(border)
                        .bg(bg)
                        .flex_none()
                        .child(
                            ui.micro(ui.l.f(
                                label_key,
                                &[
                                    ("passed", &report.passed_count().to_string()),
                                    ("total", &report.total_count().to_string()),
                                ],
                            ))
                            .text_color(fg),
                        )
                        .into_any_element(),
                )
            }
            _ => None,
        };

        let slot_idx: usize = match slot_id {
            crate::state::AbSlotId::A => 0,
            crate::state::AbSlotId::B => 1,
        };
        let (primary_title, subtitle) = match ab.mode {
            crate::state::AbCompareMode::Models => (slot.label.clone(), slot.variant_label.clone()),
            crate::state::AbCompareMode::Style | crate::state::AbCompareMode::Structure => {
                (slot.variant_label.clone(), slot.label.clone())
            }
        };
        let header = div()
            .flex()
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
                    .min_w_0()
                    .child(ui.title_md(primary_title).truncate())
                    .when(!subtitle.is_empty(), |d| {
                        d.child(ui.micro(subtitle).text_color(p.text2()).truncate())
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .flex_none()
                    .children(assertion_badge)
                    .children(latency_badge)
                    .when(slot.phase.busy(), |d| {
                        d.child(
                            ui.btn_ghost(
                                ("ab-cancel", slot_idx),
                                ui.l.t("improve.cancel"),
                                this.focus.get(format!("ab-cancel:{slot_tag}"), cx),
                            )
                            .text_color(p.danger())
                            .on_activate(cx, move |this, _, cx| {
                                this.st.update(cx, |s, cx| s.cancel_ab_slot(slot_id, cx));
                            }),
                        )
                    }),
            );

        let body: AnyElement = match &slot.phase {
            crate::state::AbSlotPhase::Gathering => div()
                .p(px(12.))
                .child(
                    ui.body_sm(ui.l.t("improve.ab_gathering"))
                        .text_color(p.muted()),
                )
                .into_any_element(),
            crate::state::AbSlotPhase::Streaming(st) => div()
                .id(("ab-stream", slot_idx))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(12.))
                .child(if st.text.is_empty() {
                    ui.body_sm(ui.l.t("improve.ab_streaming"))
                        .text_color(p.muted())
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(TEXT_SMALL))
                        .text_color(p.text())
                        .child(st.text.clone())
                        .into_any_element()
                })
                .into_any_element(),
            crate::state::AbSlotPhase::Done {
                enhanced,
                assertion_report,
                ..
            } => {
                let assertion_strip: Option<AnyElement> = assertion_report
                    .as_ref()
                    .filter(|r| !r.is_empty())
                    .map(|report| {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .p(px(8.))
                            .mb(px(8.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(if report.passed() {
                                p.success()
                            } else {
                                p.danger()
                            })
                            .bg(if report.passed() {
                                p.alpha(p.success, 24)
                            } else {
                                p.alpha(p.danger, 24)
                            })
                            .children(report.checks.iter().map(|chk| {
                                let label =
                                    ui.l.t(crate::views::rules::assertion_kind_key(chk.kind));
                                let mark = if chk.passed { "✓" } else { "✕" };
                                let fg = if chk.passed { p.success() } else { p.danger() };
                                let line = if chk.passed {
                                    format!("{mark} {label}")
                                } else if let Some(reason) = &chk.reason {
                                    format!("{mark} {label}: {reason}")
                                } else {
                                    format!("{mark} {label}")
                                };
                                ui.micro(line).text_color(fg)
                            }))
                            .into_any_element()
                    });
                let content: AnyElement =
                    match resolve_ab_slot_diff(diff_mode, &ab.original_prompt, &other.phase) {
                        AbSlotDiffView::Plain => div()
                            .text_size(px(TEXT_SMALL))
                            .text_color(p.text())
                            .child(enhanced.text.clone())
                            .into_any_element(),
                        AbSlotDiffView::WaitingForOtherSlot => div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .px(px(8.))
                                    .py(px(6.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .border_color(p.border())
                                    .bg(p.surface())
                                    .child(
                                        ui.micro(ui.l.t("improve.ab_cross_waiting"))
                                            .text_color(p.text2()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(TEXT_SMALL))
                                    .text_color(p.text())
                                    .child(enhanced.text.clone()),
                            )
                            .into_any_element(),
                        AbSlotDiffView::Diff { base } => {
                            let diff = this.cached_diff(base, &enhanced.text);
                            if diff.truncated_large {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(large_diff_banner(ui, 8., 6.))
                                    .child(
                                        div()
                                            .text_size(px(TEXT_SMALL))
                                            .text_color(p.text())
                                            .child(enhanced.text.clone()),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .text_size(px(TEXT_SMALL))
                                    .text_color(p.text())
                                    .child(render_inline_diff_from_result(
                                        ui,
                                        base,
                                        &enhanced.text,
                                        &diff,
                                    ))
                                    .into_any_element()
                            }
                        }
                    };
                div()
                    .id(("ab-done", slot_idx))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(12.))
                    .children(assertion_strip)
                    .child(content)
                    .into_any_element()
            }
            crate::state::AbSlotPhase::Failed {
                message,
                primary_class,
                failed_profile_id,
            } => div()
                .id(("ab-failed", slot_idx))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(12.))
                .child(crate::views::shared::ab_slot_failure_view(
                    this,
                    ui,
                    slot_id,
                    message,
                    *primary_class,
                    failed_profile_id.as_deref(),
                    cx,
                ))
                .into_any_element(),
            crate::state::AbSlotPhase::Cancelled => div()
                .id(("ab-cancelled", slot_idx))
                .flex_1()
                .min_h_0()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    ui.body_sm(ui.l.t("improve.ab_cancelled"))
                        .text_color(p.muted()),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .children(crate::views::shared::render_recovery_actions_for_target(
                            this,
                            ui,
                            None,
                            None,
                            crate::views::shared::RecoveryTarget::AbSlot(slot_id),
                            cx,
                        )),
                )
                .into_any_element(),
        };

        let footer = matches!(slot.phase, crate::state::AbSlotPhase::Done { .. }).then(|| {
            let control: AnyElement = if adopted {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(p.primary())
                    .bg(p.primary_tint())
                    .child(
                        ui.micro(format!("✓ {}", ui.l.t("improve.ab_selected")))
                            .text_color(p.primary()),
                    )
                    .into_any_element()
            } else {
                ui.btn_secondary(
                    ("ab-adopt", slot_idx),
                    ui.l.t("improve.ab_use_version"),
                    this.focus.get(format!("ab-adopt:{slot_tag}"), cx),
                )
                .on_activate(cx, move |this, _, cx| {
                    this.st.update(cx, |s, cx| {
                        s.adopt_ab_slot(slot_id, cx);
                    });
                })
                .into_any_element()
            };
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .px(px(12.))
                .py(px(8.))
                .border_t_1()
                .border_color(p.border())
                .child(control)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            ui.btn_secondary(
                                ("ab-copy", slot_idx),
                                ui.l.t("improve.ab_copy"),
                                this.focus.get(format!("ab-copy:{slot_tag}"), cx),
                            )
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    let ready = this.st.update(cx, |s, cx| {
                                        s.adopt_ab_slot(slot_id, cx)
                                            || s.ab_compare
                                                .as_ref()
                                                .is_some_and(|ab| ab.adopted == Some(slot_id))
                                    });
                                    if ready {
                                        this.copy_delivery(window, cx);
                                    }
                                },
                            ),
                        )
                        .child(
                            ui.btn_primary(
                                ("ab-paste", slot_idx),
                                ui.l.t("improve.ab_paste_back"),
                                None,
                                this.focus.get(format!("ab-paste:{slot_tag}"), cx),
                            )
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    let ready = this.st.update(cx, |s, cx| {
                                        s.adopt_ab_slot(slot_id, cx)
                                            || s.ab_compare
                                                .as_ref()
                                                .is_some_and(|ab| ab.adopted == Some(slot_id))
                                    });
                                    if ready {
                                        this.paste_back(window, cx);
                                    }
                                },
                            ),
                        ),
                )
        });

        ui.card()
            .when(!stack_sides, |d| d.flex_1())
            .when(stack_sides, |d| d.w_full())
            .when(adopted, |d| d.border_color(p.primary()))
            .min_w_0()
            .min_h(px(220.))
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .children(footer)
    };

    let s = this.st.read(cx);
    let directives_bar = crate::views::shared::active_directives_strip(this, ui, s, "ab", true, cx);

    div()
        .id("ab-compare-panel")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(10.))
        .child(top_bar)
        .children(directives_bar)
        .when(this.ab_origins_open, |d| {
            d.child(crate::views::shared::origins_panel(
                ui,
                "ab-origins-panel",
                &ab.origins,
                160.,
            ))
        })
        .child(
            div()
                .id("ab-cards-scroll")
                .flex()
                .flex_1()
                .min_h_0()
                .when(stack_sides, |d| d.flex_col().overflow_y_scroll())
                .gap(px(10.))
                .child(render_slot(&ab.slot_a, &ab.slot_b))
                .child(render_slot(&ab.slot_b, &ab.slot_a)),
        )
        .into_any_element()
}

#[test]
fn highlights_lost_constraint_and_round_trips_unicode() {
    let a = "Corrija ação.rs e preserve os dados antes de sair.";
    let b = "Corrija ação.rs antes de sair. Teste.";
    let diff = changes(a, b);
    assert!(!diff.truncated_large);
    assert!(
        diff.edits
            .iter()
            .any(|(r, _)| a[r.clone()].contains("preserve os dados"))
    );
    let mut text = b.to_string();
    for (x, y) in diff.edits.into_iter().rev() {
        text.replace_range(y, &a[x]);
    }
    assert_eq!(text, a);
    assert!(changes(a, a).edits.is_empty());
}

#[test]
fn large_diff_sets_truncated_large_flag() {
    let a = "word ".repeat(800);
    let b = "other ".repeat(800);
    let diff = changes(&a, &b);
    assert!(diff.truncated_large);
    assert_eq!(diff.edits.len(), 1);
}

#[test]
fn stacks_diff_sides_below_520px_pane_width() {
    assert!(should_stack_sides(380.0));
    assert!(should_stack_sides(440.0));
    assert!(should_stack_sides(519.5));
    assert!(!should_stack_sides(520.0));
    assert!(!should_stack_sides(540.0));
    assert!(!should_stack_sides(640.0));
}

#[test]
fn compare_base_choices_includes_original_undo_and_sqlite_history_matches() {
    let mut state = AppState::new();
    let res = crate::state::Enhanced {
        text: "Versão atual".into(),
        original: "Corrija bug no auth".into(),
        model: "claude-sonnet".into(),
        profile_id: Some("p1".into()),
        ms: 420,
        bypassed: false,
        truncated: false,
        quick: crate::state::QuickSel::Auto,
        fell_back: None,
        secrets: 0,
        masked_labels: vec![],
        redactions: vec![],
        notes: vec![],
        redacted_files: vec![],
        dropped_attachments: vec![],
    };
    state.undo.push_back(crate::state::UndoEntry {
        text: res.original.clone(),
        result: Some(crate::state::Enhanced {
            text: "Versão anterior na memória".into(),
            ..res.clone()
        }),
    });
    state
        .compare_history_matches
        .push(promptlens_core::storage::history::Entry {
            id: 42,
            created_ms: 1_700_000_000,
            project: Some("prompt-lens".into()),
            model: "gpt-4o".into(),
            profile_id: "p2".into(),
            style: "auto".into(),
            original: res.original.clone(),
            enhanced: "Versão salva no SQLite".into(),
            duration_ms: 310,
            pinned: false,
        });
    state.result = Some(res);
    let ui = Ui {
        p: &crate::theme::DARK,
        fonts: crate::theme::Fonts {
            ui: "Inter".into(),
            mono: "JetBrains Mono".into(),
        },
        l: crate::i18n::L(promptlens_core::i18n::Lang::PtBr),
    };
    let choices = compare_base_choices(&ui, &state);
    assert_eq!(choices.len(), 3);
    assert_eq!(choices[0].base, crate::state::CompareBase::Original);
    assert_eq!(choices[0].text, "Corrija bug no auth");
    assert_eq!(choices[1].base, crate::state::CompareBase::Undo(0));
    assert_eq!(choices[1].text, "Versão anterior na memória");
    assert_eq!(choices[2].base, crate::state::CompareBase::History(42));
    assert_eq!(choices[2].text, "Versão salva no SQLite");
    assert!(choices[2].menu_label.contains("gpt-4o"));
}

#[test]
fn resolve_ab_slot_diff_handles_off_original_and_cross_ab_states() {
    let done_other = crate::state::AbSlotPhase::Done {
        enhanced: Box::new(crate::state::Enhanced {
            text: "Variant B output".into(),
            original: "Original draft".into(),
            model: "Claude Sonnet".into(),
            profile_id: Some("p1".into()),
            ms: 300,
            bypassed: false,
            truncated: false,
            quick: crate::state::QuickSel::Structure("spec".into()),
            fell_back: None,
            secrets: 0,
            masked_labels: vec![],
            redactions: vec![],
            notes: vec![],
            redacted_files: vec![],
            dropped_attachments: vec![],
        }),
        raw_model: Some("claude-sonnet".into()),
        assertion_report: None,
    };

    assert_eq!(
        resolve_ab_slot_diff(AbDiffMode::Off, "Original draft", &done_other),
        AbSlotDiffView::Plain
    );
    assert_eq!(
        resolve_ab_slot_diff(AbDiffMode::VsOriginal, "Original draft", &done_other),
        AbSlotDiffView::Diff {
            base: "Original draft"
        }
    );
    assert_eq!(
        resolve_ab_slot_diff(AbDiffMode::CrossAB, "Original draft", &done_other),
        AbSlotDiffView::Diff {
            base: "Variant B output"
        }
    );
    assert_eq!(
        resolve_ab_slot_diff(
            AbDiffMode::CrossAB,
            "Original draft",
            &crate::state::AbSlotPhase::Gathering
        ),
        AbSlotDiffView::WaitingForOtherSlot
    );
    assert_eq!(
        resolve_ab_slot_diff(
            AbDiffMode::CrossAB,
            "Original draft",
            &crate::state::AbSlotPhase::Failed {
                message: "timeout".into(),
                primary_class: None,
                failed_profile_id: None,
            }
        ),
        AbSlotDiffView::WaitingForOtherSlot
    );
}

#[test]
fn render_inline_diff_from_result_highlights_cross_ab_changes() {
    let ui = Ui {
        p: &crate::theme::DARK,
        fonts: crate::theme::Fonts {
            ui: "Inter".into(),
            mono: "JetBrains Mono".into(),
        },
        l: crate::i18n::L(promptlens_core::i18n::Lang::En),
    };
    let a = "Fix auth session handling in client.ts";
    let b = "Specify auth token contract in client.ts";
    let diff = changes(b, a);
    assert!(!diff.truncated_large);
    assert!(!diff.edits.is_empty());
    let (merged, marks) = build_inline_diff_spans(&ui, b, a, &diff);
    assert!(merged.contains("Fix"));
    assert!(merged.contains("Specify"));
    assert!(merged.contains("client.ts"));
    assert!(marks.iter().any(|(_, style)| style.strikethrough.is_some()));
    assert!(marks.iter().any(|(_, style)| style.strikethrough.is_none()));
    let _styled = render_inline_diff_from_result(&ui, b, a, &diff);
}

#[test]
fn build_side_diff_highlights_maps_ranges_filters_empty_and_uses_opacity_012() {
    let edits: Vec<Change> = vec![(0..3, 0..4), (5..8, 6..6), (10..10, 8..12)];
    let danger = crate::theme::DARK.danger();
    let success = crate::theme::DARK.success();

    let before_marks = build_side_diff_highlights(&edits, false, danger);
    assert_eq!(before_marks.len(), 2);
    assert_eq!(before_marks[0].0, 0..3);
    assert_eq!(before_marks[1].0, 5..8);
    for (_, style) in &before_marks {
        assert_eq!(style.color, Some(danger.into()));
        assert_eq!(style.background_color, Some(danger.opacity(0.12).into()));
    }

    let after_marks = build_side_diff_highlights(&edits, true, success);
    assert_eq!(after_marks.len(), 2);
    assert_eq!(after_marks[0].0, 0..4);
    assert_eq!(after_marks[1].0, 8..12);
    for (_, style) in &after_marks {
        assert_eq!(style.color, Some(success.into()));
        assert_eq!(style.background_color, Some(success.opacity(0.12).into()));
    }
}

#[test]
fn build_side_diff_highlights_returns_empty_for_identical_inputs() {
    let diff = changes("Keep this prompt identical.", "Keep this prompt identical.");
    assert!(diff.edits.is_empty());
    assert!(build_side_diff_highlights(&diff.edits, false, crate::theme::DARK.danger()).is_empty());
    assert!(build_side_diff_highlights(&diff.edits, true, crate::theme::DARK.success()).is_empty());
}
