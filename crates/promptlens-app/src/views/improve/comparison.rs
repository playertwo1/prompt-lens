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

type Change = (Range<usize>, Range<usize>);

// Longest common subsequence, with a hard ceiling on the matrix for large pastes.
fn changes(a: &str, b: &str) -> Vec<Change> {
    if a == b {
        return vec![];
    }
    let (x, y) = (words(a), words(b));
    let (m, n) = (x.len(), y.len());
    if m.saturating_mul(n) > 500_000 || m == 0 || n == 0 {
        return vec![(0..a.len(), 0..b.len())];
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
    edits
}

pub(super) fn panel(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let Some(r) = &s.result else {
        return div().into_any_element();
    };
    let previous = s
        .undo
        .iter()
        .rev()
        .filter_map(|entry| entry.result.as_ref())
        .find(|other| other.original == r.original && other.text != r.text);
    let active = previous.filter(|_| this.compare_previous);
    let base = active.map_or(&r.original, |other| &other.text);
    let edits = changes(base, &r.text);
    let side = |new: bool, value: &str| {
        let color = if new { ui.p.success() } else { ui.p.danger() };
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
        div()
            .flex_1()
            .min_w_0()
            .p(px(6.))
            .child(
                ui.label(if new {
                    format!("+ {}", r.model)
                } else {
                    active.map_or_else(|| "− Original".into(), |other| format!("− {}", other.model))
                })
                .text_color(color),
            )
            .child(div().child(StyledText::new(value.to_owned()).with_highlights(marks)))
    };
    div()
        .id("revision")
        .when(previous.is_some(), |d| {
            d.child(
                ui.btn_secondary(
                    "compare-base",
                    if active.is_some() {
                        "Original".into()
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
        })
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(side(false, base))
                .child(side(true, &r.text)),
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
                        s.set_result_text(r.original.clone(), cx);
                    }
                });
                this.comparing = false;
                cx.notify();
            }),
        )
        .children(edits.iter().enumerate().take(64).map(|(i, (a, b))| {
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
            .on_activate(cx, move |this, _, cx| {
                this.st.update(cx, |s, cx| {
                    if let Some(result) = &s.result {
                        let mut text = result.text.clone();
                        if text.get(b.clone()).is_some() {
                            text.replace_range(b.clone(), &replacement);
                            s.set_result_text(text, cx);
                        }
                    }
                });
            })
        }))
        .into_any_element()
}

#[test]
fn highlights_lost_constraint_and_round_trips_unicode() {
    let a = "Corrija ação.rs e preserve os dados antes de sair.";
    let b = "Corrija ação.rs antes de sair. Teste.";
    let edits = changes(a, b);
    assert!(
        edits
            .iter()
            .any(|(r, _)| a[r.clone()].contains("preserve os dados"))
    );
    let mut text = b.to_string();
    for (x, y) in edits.into_iter().rev() {
        text.replace_range(y, &a[x]);
    }
    assert_eq!(text, a);
    assert!(changes(a, a).is_empty());
}
