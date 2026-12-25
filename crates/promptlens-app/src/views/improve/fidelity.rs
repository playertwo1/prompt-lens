//! Painel da conferência automática depois de Melhorar (R5).

use crate::app::PromptLens;
use crate::i18n::{L, Lang};
use crate::state::AppState;
use crate::theme::RADIUS_SM;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, px};
use promptlens_core::fidelity::{FidelityReport, Finding};

fn list(findings: &[Finding]) -> String {
    let texts: Vec<&str> = findings.iter().map(|f| f.text.as_str()).collect();
    texts.join("; ")
}

/// Pedido de correção em uma linha: o campo de refinamento é de linha única.
pub fn correction_text(l: L, report: &FidelityReport) -> String {
    let mut parts = vec![l.t("ui.fidelity_fix_intro").to_string()];
    if !report.missing.is_empty() {
        parts.push(l.f(
            "ui.fidelity_fix_missing",
            &[("items", &list(&report.missing))],
        ));
    }
    if !report.added.is_empty() {
        parts.push(l.f("ui.fidelity_fix_added", &[("items", &list(&report.added))]));
    }
    parts.join(" ")
}

pub fn is_correction(text: &str) -> bool {
    [Lang::PtBr, Lang::En]
        .into_iter()
        .any(|lang| text.contains(&*L(lang).t("ui.fidelity_fix_intro")))
}

/// Coloca o pedido no campo de refinamento, sem enviar e sem apagar o que já estava lá.
fn prepare(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let st = this.st.read(cx);
    let Some(text) = st
        .current_fidelity()
        .map(|f| correction_text(st.l(), &f.report))
    else {
        return;
    };
    let typed = this.inp.followup.read(cx).value().trim().to_string();
    let value = if typed.is_empty() || is_correction(&typed) {
        text
    } else {
        format!("{typed} {text}")
    };
    this.comparing = false;
    this.set_followup(value, window, cx);
}

pub fn panel(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let found = s.current_fidelity()?;
    let l = ui.l;
    let p = ui.p;
    let report = &found.report;
    let counts = [
        ("ui.fidelity_missing", &report.missing),
        ("ui.fidelity_added", &report.added),
    ];
    let summary: Vec<String> = counts
        .iter()
        .filter(|(_, items)| !items.is_empty())
        .map(|(key, items)| l.f(key, &[("n", &items.len().to_string())]))
        .collect();
    let mut panel = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(4.))
        .px(px(12.))
        .py(px(6.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.card())
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    ui.btn_ghost(
                        "fidelity-toggle",
                        format!(
                            "{} {}",
                            if found.open { "▾" } else { "▸" },
                            summary.join(" · ")
                        ),
                        this.focus.get("fidelity-toggle", cx),
                    )
                    .on_activate(cx, |this, _, cx| {
                        this.st.update(cx, |s, cx| {
                            if let Some(f) = &mut s.fidelity {
                                f.open = !f.open;
                                cx.notify();
                            }
                        });
                    }),
                )
                // No topo: a área de avisos rola e esconderia o botão no fim da lista.
                .children(found.open.then(|| {
                    ui.btn_secondary(
                        "fidelity-fix",
                        l.t("ui.fidelity_prepare"),
                        this.focus.get("fidelity-fix", cx),
                    )
                    .on_activate(cx, prepare)
                })),
        );
    if found.open {
        panel = panel.child(ui.micro(l.t("ui.fidelity_note")).text_color(p.muted()));
        for (key, items) in counts {
            if items.is_empty() {
                continue;
            }
            // Com uma lista só, o título do painel já diz qual é.
            if summary.len() > 1 {
                panel = panel.child(
                    ui.label(l.f(key, &[("n", &items.len().to_string())]))
                        .text_color(p.text()),
                );
            }
            for item in items.iter() {
                panel = panel.child(ui.body_sm(format!("• {}", item.text)).text_color(p.text2()));
            }
        }
    }
    Some(panel.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use promptlens_core::fidelity::check_fidelity;

    #[test]
    fn so_confere_resultado_completo() {
        use crate::state::{Phase, should_check};
        assert!(should_check(&Phase::Done, false, false));
        assert!(!should_check(&Phase::Done, true, false));
        assert!(!should_check(&Phase::Done, false, true));
        assert!(!should_check(&Phase::Cancelled, false, false));
        assert!(!should_check(&Phase::failed("x"), false, false));
    }

    #[test]
    fn texto_de_correcao_cita_os_dois_lados() {
        let report = check_fidelity(
            "Ajuste src/a.rs sem mexer no resto",
            "",
            "Ajuste o código em src/b.rs sem mexer no resto",
        );
        let text = correction_text(L(Lang::PtBr), &report);
        assert!(text.contains("src/a.rs") && text.contains("src/b.rs"));
        assert!(!text.contains('\n'));
        assert!(is_correction(&text));
        assert!(is_correction(&correction_text(L(Lang::En), &report)));
        assert!(!is_correction("deixe mais curto"));
    }
}
