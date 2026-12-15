use super::*;
use gpui::{HighlightStyle, StyledText};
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
    let previous = s
        .undo
        .iter()
        .rev()
        .filter_map(|entry| entry.result.as_ref())
        .find(|other| other.original == r.original && other.text != r.text);
    let active = previous.filter(|_| this.compare_previous);
    let base = active.map_or(&r.original, |other| &other.text);
    let diff = this.cached_diff(base, &r.text);
    let edits = &diff.edits;
    let side = |new: bool, value: &str| {
        let color = if new { p.success() } else { p.danger() };
        let marks: Vec<_> = edits
            .iter()
            .map(|(a, b)| if new { b } else { a })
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
            .collect();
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
                    .child(
                        ui.label(if new {
                            format!("+ {}", r.model)
                        } else {
                            active.map_or_else(
                                || format!("− {}", ui.l.t("ui.original")),
                                |other| format!("− {}", other.model),
                            )
                        })
                        .text_color(color),
                    ),
            )
            .child(div().child(StyledText::new(value.to_owned()).with_highlights(marks)))
    };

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
                .when(previous.is_some(), |d| {
                    d.child(
                        ui.btn_secondary(
                            "compare-base",
                            if active.is_some() {
                                ui.l.t("ui.original")
                            } else {
                                ui.l.t("ui.previous_version")
                            },
                            this.focus.get("compare-base", cx),
                        )
                        .on_activate(cx, |this, _, cx| {
                            this.compare_previous = !this.compare_previous;
                            cx.notify();
                        }),
                    )
                })
                .when_some(active, |d, other| {
                    let other = other.clone();
                    d.child(
                        ui.btn_secondary(
                            "use-previous",
                            ui.l.t("ui.use_version"),
                            this.focus.get("use-previous", cx),
                        )
                        .on_activate(cx, move |this, _, cx| {
                            this.st.update(cx, |s, cx| {
                                if let Some(current) = s.result.replace(other.clone()) {
                                    s.undo.push(crate::state::UndoEntry {
                                        text: current.original.clone(),
                                        result: Some(current),
                                    });
                                }
                                cx.notify();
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
            d.child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(p.warning())
                    .bg(p.warning_tint())
                    .child(
                        ui.micro(ui.l.t("ui.large_diff_notice"))
                            .text_color(p.warning()),
                    ),
            )
        })
        .child(
            div()
                .flex()
                .when(stack_sides, |d| d.flex_col())
                .gap(px(10.))
                .child(side(false, base))
                .child(side(true, &r.text)),
        )
        .children(hunks_card)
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
