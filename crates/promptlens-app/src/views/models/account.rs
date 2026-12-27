//! Modelos de uma conta: catálogo consultado, escolha e aviso de indisponível.

use super::*;
use crate::views::area;
use gpui::SharedString;
use std::collections::HashMap;

/// Conta aberta na coluna central, se ainda existir.
fn selected<'a>(this: &PromptLens, s: &'a AppState) -> Option<(usize, &'a Profile)> {
    let id = this.models_account.as_deref()?;
    s.profiles.iter().enumerate().find(|(_, p)| p.id == id)
}

/// Prefixo base antes do qualificador entre parênteses (ex.: `"Claude Code (work)"` → `"Claude Code"`).
fn base_label(label: &str) -> &str {
    label.split(" (").next().unwrap_or(label)
}

/// Resolve os rótulos da coluna lateral: encurta perfis de prefixo único e preserva o rótulo inteiro
/// quando duas ou mais contas compartilham o mesmo prefixo base.
pub(super) fn sidebar_labels(profiles: &[Profile]) -> Vec<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for profile in profiles {
        *counts.entry(base_label(&profile.label)).or_insert(0) += 1;
    }
    profiles
        .iter()
        .map(|profile| {
            let base = base_label(&profile.label);
            if counts.get(base).copied().unwrap_or(0) > 1 {
                profile.label.clone()
            } else {
                base.to_string()
            }
        })
        .collect()
}

pub(super) fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let current = selected(this, s);
    let labels = sidebar_labels(&s.profiles);
    let side = div()
        .child(area::side_header(
            ui,
            ui.l.t("ui.nav_models"),
            ui.l.t("ui.models_side_sub"),
        ))
        .child(
            area::side_item(
                ui,
                "models-all",
                "⇅",
                ui.l.t("ui.models_all"),
                current.is_none(),
                this.focus.get("models-all", cx),
            )
            .on_activate(cx, |this, window, cx| {
                this.select_models_account(None, window, cx);
            }),
        )
        .children(s.profiles.iter().zip(labels).map(|(profile, label)| {
            let id = profile.id.clone();
            area::side_item(
                ui,
                SharedString::from(format!("models-account:{id}")),
                if profile.enabled { "◉" } else { "○" },
                label,
                current.is_some_and(|(_, p)| p.id == id),
                this.focus.get(format!("models-account:{id}"), cx),
            )
            .on_activate(cx, move |this, window, cx| {
                this.select_models_account(Some(id.clone()), window, cx);
            })
        }))
        .child(
            area::side_action(
                ui,
                "models-add",
                ui.l.t("ui.models_add"),
                this.focus.get("models-add", cx),
            )
            .on_activate(cx, |this, window, cx| {
                this.open_provider_modal(None, window, cx)
            }),
        )
        .child(area::project_context(ui, s));
    let main = match current {
        Some((index, profile)) => account(this, ui, s, index, profile, cx),
        None => div()
            .child(area::main_title(ui, ui.l.t("ui.models_title")))
            .child(ui.body_sm(ui.l.t("ui.models_sub")))
            .child(cli_section(this, ui, s, cx))
            .child(chain_section(this, ui, s, cx)),
    };
    area::frame("models", ui, width, side, main)
}

fn account(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    index: usize,
    profile: &Profile,
    cx: &Context<PromptLens>,
) -> gpui::Div {
    let source = s.key_sources.get(&profile.id).copied();
    let edit = profile.clone();
    let head = div()
        .child(area::main_title(ui, profile.label.clone()))
        .child(
            area::row(
                ui,
                "models-edit",
                "◉",
                chain_row_detail(ui.l, profile, source),
                ui.l.t("ui.edit"),
                this.focus.get("models-edit", cx),
            )
            .on_activate(cx, move |this, window, cx| {
                this.open_provider_modal(Some(edit.clone()), window, cx)
            }),
        );
    if profile.provider == ProviderKind::Cli {
        let conn = s.conn.get(&profile.id);
        let testing = matches!(conn, Some(Conn::Testing));
        let sign_in_needed = matches!(conn, Some(Conn::AuthRequired(_)));
        let login_cmd = CliKind::from_preset(&profile.preset)
            .map(cli_login_command)
            .unwrap_or("");
        let test = profile.clone();
        return head
            .child(ui.body_sm(ui.l.t("ui.models_cli_note")))
            .child(model_controls(this, ui, index, profile, cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(8.))
                    .child(
                        ui.btn_secondary_state(
                            "account-cli-test",
                            ui.l.t("ui.test"),
                            !testing,
                            this.focus
                                .get(format!("account-cli-test:{}", profile.id), cx),
                        )
                        .when(!testing, |d| {
                            d.on_activate(cx, move |this, _window, cx| {
                                let profile = test.clone();
                                this.st.update(cx, |s, cx| {
                                    s.test_profile(profile, None, false, true, cx)
                                });
                            })
                        }),
                    )
                    .children(conn_label("account-cli-conn", ui, conn)),
            )
            .when(sign_in_needed && !login_cmd.is_empty(), |d| {
                d.child(
                    ui.micro(ui.l.f("ui.cli_sign_in_cmd", &[("cmd", login_cmd)]))
                        .text_color(ui.p.warning()),
                )
            });
    }
    let model = effective_model(profile);
    let catalog = s.catalog(&profile.id, &profile.preset, &profile.base_url);
    let conn = s.conn.get(&profile.id);
    let testing = matches!(conn, Some(Conn::Testing));
    let test = profile.clone();
    head.child(ui.section_header(
        ui.label(ui.l.t("ui.models_catalog")),
        catalog.map(|(_, at)| ui.micro(at.clone()).into_any_element()),
    ))
    .children(match catalog {
        None => Some(ui.body_sm(ui.l.t("ui.models_no_catalog"))),
        // O modelo escolhido continua visível e nunca é trocado sozinho.
        Some(_) if model.is_empty() => None,
        Some(_) => matches!(model_status(&model, catalog), ModelStatus::Unavailable(_))
            .then(|| area::notice(ui, format!("{model} · {}", ui.l.t("ui.models_replace")))),
    })
    .children(catalog.map(|(models, _)| {
        let default = preset_or_custom(&profile.preset).model;
        let query = this.inp.account_model_search.read(cx).value().to_string();
        let ranked = filter_and_rank_models_with_limit(
            models,
            &query,
            &model,
            default,
            this.models_account_visible_limit,
        );
        let empty_matches = ranked.visible.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(framed_input_state(
                ui,
                ui.l.t("ui.models_search_placeholder"),
                &this.inp.account_model_search,
                false,
            ))
            .when(empty_matches, |d| {
                d.child(
                    div().px(px(4.)).py(px(10.)).child(
                        ui.body_sm(ui.l.t("ui.model_picker_no_matches"))
                            .text_color(ui.p.muted()),
                    ),
                )
            })
            .when(!empty_matches, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .children(ranked.visible.into_iter().map(|found| {
                            let active = matches!(
                                model_status(&model, Some(&(vec![found.clone()], String::new()))),
                                ModelStatus::Confirmed(_)
                            );
                            let (id, value) = (profile.id.clone(), found.id.clone());
                            let title = if found.name.is_empty() {
                                found.id.clone()
                            } else {
                                found.name.clone()
                            };
                            let state = ui.l.t(if active {
                                "ui.models_chosen"
                            } else {
                                "ui.models_choose"
                            });
                            area::row(
                                ui,
                                SharedString::from(format!("models-pick:{value}")),
                                if active { "✓" } else { "✧" },
                                title,
                                format!("{state} · {value}"),
                                this.focus.get(format!("models-pick:{value}"), cx),
                            )
                            .on_activate(
                                cx,
                                move |this, _window, cx| {
                                    let (id, value) = (id.clone(), value.clone());
                                    this.st
                                        .update(cx, |s, cx| s.set_profile_model(&id, value, cx));
                                },
                            )
                        })),
                )
            })
            .when(ranked.remaining_count > 0, |d| {
                d.child(
                    ui.btn_secondary(
                        "models-show-more",
                        ui.l.f(
                            "ui.models_remaining",
                            &[("n", &ranked.remaining_count.to_string())],
                        ),
                        this.focus.get("models-show-more", cx),
                    )
                    .w_full()
                    .justify_center()
                    .on_activate(cx, |this, _window, cx| {
                        this.show_more_models_account(cx);
                    }),
                )
            })
    }))
    .child(
        ui.btn_secondary_state(
            "models-refresh",
            ui.l.t("ui.models_refresh"),
            !testing,
            this.focus.get("models-refresh", cx),
        )
        .w_full()
        .justify_center()
        .when(!testing, |d| {
            d.on_activate(cx, move |this, _window, cx| {
                let profile = test.clone();
                this.st
                    .update(cx, |s, cx| s.test_profile(profile, None, false, true, cx));
            })
        }),
    )
    .children(conn_label("models-conn", ui, conn))
}
