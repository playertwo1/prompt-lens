//! Aba **Modelos & Fallback** (T4) e modal **Adicionar Provedor de IA** (T13).

use crate::app::PromptLens;
use crate::state::{AppState, Conn, ProviderDraft};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::views::shared::conn_label;
use crate::widgets::Ui;
use gpui::{
    AnyElement, Context, IntoElement, MouseButton, ParentElement, Styled, Window, div, prelude::*,
    px,
};
use gpui_component::input::Input;
use promptlens_core::cli_runner::{CliKind, DetectedCli};
use promptlens_core::fallback::FallbackOn;
use promptlens_core::presets::{
    KeySource, Profile, ProviderKind, effective_base_url, effective_model, preset_or_custom,
};
use promptlens_core::storage::new_id;

/// Provedores oferecidos no modal (ordem do Stitch + os que o núcleo já suporta).
pub const MODAL_PRESETS: [&str; 10] = [
    "anthropic",
    "openai",
    "gemini",
    "groq",
    "deepseek",
    "mistral",
    "openrouter",
    "ollama",
    "lmstudio",
    "custom",
];

fn cli_rows() -> [(CliKind, &'static str, &'static str); 3] {
    [
        (CliKind::ClaudeCode, "Claude Code CLI", "ui.cli_desc_claude"),
        (CliKind::Codex, "Codex CLI", "ui.cli_desc_codex"),
        (CliKind::AgyCli, "Agy CLI", "ui.cli_desc_agy"),
    ]
}

fn chain_position(s: &AppState, kind: CliKind) -> Option<usize> {
    s.profiles
        .iter()
        .position(|p| p.preset == kind.preset_id())
        .map(|i| i + 1)
}

fn detected(s: &AppState, kind: CliKind) -> Option<&DetectedCli> {
    s.clis.iter().find(|c| c.kind == kind)
}

fn cli_section(ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> impl IntoElement {
    let p = ui.p;
    let any_detected = !s.clis.is_empty();
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(10.))
                        .child(ui.headline_md(ui.l.t("ui.cli_section")))
                        .child(ui.micro(ui.l.t("ui.cli_detect_auto")).text_color(p.muted())),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            ui.btn_ghost("detect-again", ui.l.t("ui.detect_again"))
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.st.update(cx, |s, cx| s.detect_clis(cx))
                                })),
                        )
                        .when(any_detected, |d| {
                            d.child(
                                ui.btn_secondary("add-all-clis", ui.l.t("ui.cli_add_all"))
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        this.st.update(cx, |s, cx| {
                                            s.add_detected_clis(None, cx);
                                        })
                                    })),
                            )
                        }),
                ),
        )
        .child(
            ui.card()
                .flex()
                .flex_col()
                .children(
                    cli_rows()
                        .into_iter()
                        .enumerate()
                        .map(|(i, (kind, name, desc))| {
                            let found = detected(s, kind);
                            let pos = chain_position(s, kind);
                            let status: AnyElement = match (found, pos) {
                                (Some(_), Some(n)) => ui
                                    .status_badge(
                                        p.success(),
                                        p.success_tint(),
                                        format!("{} · #{n}", ui.l.t("ui.cli_connected")),
                                    )
                                    .into_any_element(),
                                (Some(_), None) => ui
                                    .status_badge(p.text2(), p.hover(), ui.l.t("ui.cli_detected"))
                                    .into_any_element(),
                                (None, _) => ui
                                    .status_badge(p.muted(), p.hover(), ui.l.t("ui.cli_missing"))
                                    .into_any_element(),
                            };
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .px(px(14.))
                                .py(px(10.))
                                .when(i > 0, |d| d.border_t_1().border_color(p.border()))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(ui.title_md(name))
                                        .child(ui.body_sm(ui.l.t(desc)))
                                        .when_some(
                                            found.map(|c| c.path.to_string_lossy().into_owned()),
                                            |d, path| {
                                                d.child(
                                                    ui.mono(path, TEXT_MICRO)
                                                        .text_color(p.muted())
                                                        .truncate(),
                                                )
                                            },
                                        ),
                                )
                                .child(div().flex().items_center().gap(px(8.)).child(status).when(
                                    found.is_some() && pos.is_none(),
                                    |d| {
                                        d.child(
                                            ui.btn_secondary(
                                                ("add-cli", i),
                                                ui.l.t("ui.cli_add_chain"),
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _window, cx| {
                                                    this.st.update(cx, |s, cx| {
                                                        s.add_detected_clis(Some(kind), cx);
                                                    })
                                                }),
                                            ),
                                        )
                                    },
                                ))
                        }),
                ),
        )
}

/// Modelos sugeridos por CLI de assinatura (chips); o campo livre fica em "Outro…" (Editar).
fn suggested_models(preset: &str) -> &'static [&'static str] {
    match preset {
        "claude-code" => &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"],
        "codex" => &[
            "gpt-6.2-sol",
            "gpt-6.2-astra",
            "gpt-6.1-sol",
            "gpt-6.1-terra",
            "gpt-6-astra",
            "gpt-6-luna",
        ],
        "agy-cli" => &[
            "gemini-4-neon",
            "gemini-4-carbon",
            "gemini-4-hydrogen",
            "claude-sonnet-5-5",
            "claude-opus-5-5",
        ],
        _ => &[],
    }
}

/// Claude Code (`--effort`), Codex (`model_reasoning_effort`) e Agy CLI (`--effort`) aceitam esforço.
fn supports_effort(preset: &str) -> bool {
    matches!(preset, "claude-code" | "codex" | "agy-cli")
}

/// Chips de Modelo + pílulas de Esforço de um perfil CLI; cada clique salva na hora.
fn model_controls(
    ui: &Ui,
    index: usize,
    profile: &Profile,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let suggestions = suggested_models(&profile.preset);
    let current = profile.model.clone();
    let custom_active = !current.is_empty() && !suggestions.contains(&current.as_str());
    let edit_profile = profile.clone();

    let mut models = div().flex().flex_wrap().items_center().gap(px(6.));
    models = models.child(
        ui.micro(ui.l.t("ui.model_label"))
            .text_color(p.muted())
            .w(px(52.)),
    );
    let id_default = profile.id.clone();
    models = models.child(
        ui.pill(
            ("mchip", index * 16),
            ui.l.t("ui.model_default"),
            current.is_empty(),
        )
        .on_click(cx.listener(move |this, _, _window, cx| {
            let id = id_default.clone();
            this.st
                .update(cx, |s, cx| s.set_profile_model(&id, String::new(), cx));
        })),
    );
    for (j, model) in suggestions.iter().enumerate() {
        let id = profile.id.clone();
        let value = (*model).to_string();
        models = models.child(
            ui.pill(("mchip", index * 16 + j + 1), *model, current == *model)
                .on_click(cx.listener(move |this, _, _window, cx| {
                    let (id, value) = (id.clone(), value.clone());
                    this.st
                        .update(cx, |s, cx| s.set_profile_model(&id, value, cx));
                })),
        );
    }
    if custom_active {
        models = models.child(ui.pill(("mchip", index * 16 + 14), current.clone(), true));
    }
    models = models.child(
        ui.pill(("mchip", index * 16 + 15), ui.l.t("ui.model_custom"), false)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_provider_modal(Some(edit_profile.clone()), window, cx)
            })),
    );

    let mut col = div().flex().flex_col().gap(px(6.)).pt(px(6.)).child(models);
    if supports_effort(&profile.preset) {
        let mut efforts = div().flex().flex_wrap().items_center().gap(px(6.));
        efforts = efforts.child(
            ui.micro(ui.l.t("ui.effort_label"))
                .text_color(p.muted())
                .w(px(52.)),
        );
        let options: [(Option<&'static str>, &'static str); 4] = [
            (None, "ui.effort_auto"),
            (Some("low"), "ui.effort_low"),
            (Some("medium"), "ui.effort_medium"),
            (Some("high"), "ui.effort_high"),
        ];
        for (j, (value, key)) in options.into_iter().enumerate() {
            let id = profile.id.clone();
            let active = profile.effort.as_deref() == value;
            efforts = efforts.child(
                ui.pill(("eff", index * 8 + j), ui.l.t(key), active)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        let id = id.clone();
                        this.st.update(cx, |s, cx| {
                            s.set_profile_effort(&id, value.map(str::to_string), cx)
                        });
                    })),
            );
        }
        col = col.child(efforts);
    }
    col.into_any_element()
}

fn key_text(ui: &Ui, profile: &Profile, source: Option<KeySource>) -> String {
    match (profile.provider, source) {
        (ProviderKind::Cli, _) => ui.l.t("ui.subscription").to_string(),
        (_, Some(KeySource::Secret)) => ui.l.t("ui.key_ok").to_string(),
        (_, Some(KeySource::Env)) => ui.l.t("ui.key_env").to_string(),
        (_, Some(KeySource::NotNeeded)) => ui.l.t("ui.key_local").to_string(),
        _ => ui.l.t("ui.key_none").to_string(),
    }
}

fn chain_section(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let count = s.profiles.len();
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(ui.headline_md(ui.l.t("ui.chain_title")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(ui.label(ui.l.t("ui.auto_fallback")))
                        .child(
                            ui.toggle("toggle-fallback", s.settings.fallback_enabled)
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    let on = !this.st.read(cx).settings.fallback_enabled;
                                    this.st.update(cx, |s, cx| s.set_fallback_enabled(on, cx));
                                })),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ui.micro(ui.l.t("models.fallback_on")).text_color(p.muted()))
                .child(
                    ui.pill(
                        "fb-transient",
                        ui.l.t("models.fallback_transient"),
                        s.settings.fallback_on == FallbackOn::Transient,
                    )
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.st
                            .update(cx, |s, cx| s.set_fallback_on(FallbackOn::Transient, cx))
                    })),
                )
                .child(
                    ui.pill(
                        "fb-any",
                        ui.l.t("models.fallback_any"),
                        s.settings.fallback_on == FallbackOn::Any,
                    )
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.st
                            .update(cx, |s, cx| s.set_fallback_on(FallbackOn::Any, cx))
                    })),
                ),
        )
        .child(
            ui.card()
                .flex()
                .flex_col()
                .when(count == 0, |d| {
                    d.child(
                        div()
                            .p(px(16.))
                            .child(ui.body_sm(ui.l.t("ui.chain_empty_list"))),
                    )
                })
                .children(s.profiles.iter().enumerate().map(|(i, profile)| {
                    let id = profile.id.clone();
                    let id_toggle = id.clone();
                    let id_remove = id.clone();
                    let id_test = id.clone();
                    let edit_profile = profile.clone();
                    let test_profile = profile.clone();
                    let source = s.key_sources.get(&profile.id).copied();
                    let model = effective_model(profile);
                    let model_text = if model.is_empty() {
                        "—".to_string()
                    } else {
                        model
                    };
                    let url = effective_base_url(profile);
                    let detail = if profile.provider == ProviderKind::Cli {
                        key_text(ui, profile, source)
                    } else if url.is_empty() {
                        format!("{} · {}", model_text, key_text(ui, profile, source))
                    } else {
                        format!(
                            "{} · {} · {}",
                            model_text,
                            key_text(ui, profile, source),
                            url.trim_start_matches("https://")
                        )
                    };
                    let latency = s
                        .average_ms(&profile.id)
                        .map(|ms| ui.l.f("models.latency", &[("ms", &ms.to_string())]));
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .px(px(14.))
                        .py(px(10.))
                        .when(i > 0, |d| d.border_t_1().border_color(p.border()))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            ui.focusable(
                                                div()
                                                    .id(("up", i))
                                                    .cursor_pointer()
                                                    .px(px(4.))
                                                    .rounded(px(RADIUS_SM))
                                                    .text_size(px(TEXT_SMALL))
                                                    .text_color(if i > 0 {
                                                        p.text2()
                                                    } else {
                                                        p.border()
                                                    })
                                                    .hover(|d| d.text_color(p.primary()))
                                                    .child("▲")
                                                    .on_click(cx.listener(
                                                        move |this, _, _window, cx| {
                                                            this.st.update(cx, |s, cx| {
                                                                s.move_profile(i, -1, cx)
                                                            })
                                                        },
                                                    )),
                                            ),
                                        )
                                        .child(
                                            ui.focusable(
                                                div()
                                                    .id(("down", i))
                                                    .cursor_pointer()
                                                    .px(px(4.))
                                                    .rounded(px(RADIUS_SM))
                                                    .text_size(px(TEXT_SMALL))
                                                    .text_color(if i + 1 < count {
                                                        p.text2()
                                                    } else {
                                                        p.border()
                                                    })
                                                    .hover(|d| d.text_color(p.primary()))
                                                    .child("▼")
                                                    .on_click(cx.listener(
                                                        move |this, _, _window, cx| {
                                                            this.st.update(cx, |s, cx| {
                                                                s.move_profile(i, 1, cx)
                                                            })
                                                        },
                                                    )),
                                            ),
                                        ),
                                )
                                .child(
                                    ui.mono(format!("#{}", i + 1), TEXT_SMALL)
                                        .text_color(p.primary()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(ui.title_md(profile.label.clone()).text_color(
                                            if profile.enabled { p.text() } else { p.muted() },
                                        ))
                                        .child(
                                            ui.mono(detail, TEXT_MICRO)
                                                .text_color(p.muted())
                                                .truncate(),
                                        )
                                        .children(
                                            latency.map(|t| ui.micro(t).text_color(p.muted())),
                                        )
                                        .when(
                                            profile.provider == ProviderKind::Cli
                                                && !suggested_models(&profile.preset).is_empty(),
                                            |d| d.child(model_controls(ui, i, profile, cx)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .children(conn_label(ui, s.conn.get(&profile.id)))
                                .child(ui.btn_secondary(("test", i), ui.l.t("ui.test")).on_click(
                                    cx.listener(move |this, _, _window, cx| {
                                        let profile = test_profile.clone();
                                        let _ = &id_test;
                                        this.st.update(cx, |s, cx| {
                                            s.test_profile(profile, None, false, cx)
                                        });
                                    }),
                                ))
                                .child(ui.btn_ghost(("edit", i), ui.l.t("ui.edit")).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.open_provider_modal(
                                            Some(edit_profile.clone()),
                                            window,
                                            cx,
                                        )
                                    }),
                                ))
                                .child(
                                    ui.btn_confirm(
                                        ("remove", i),
                                        ui.l.t("ui.remove"),
                                        this.is_armed(&format!("remove:{id_remove}")),
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _window, cx| {
                                            let id = id_remove.clone();
                                            if this.confirm_click(&format!("remove:{id}"), cx) {
                                                this.st
                                                    .update(cx, |s, cx| s.remove_profile(&id, cx));
                                            }
                                        },
                                    )),
                                )
                                .child(ui.toggle(("enable", i), profile.enabled).on_click(
                                    cx.listener(move |this, _, _window, cx| {
                                        let id = id_toggle.clone();
                                        this.st.update(cx, |s, cx| s.toggle_profile(&id, cx));
                                    }),
                                )),
                        )
                }))
                .child(
                    ui.focusable(
                        div()
                            .id("add-provider")
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(14.))
                            .py(px(12.))
                            .when(count > 0, |d| d.border_t_1().border_color(p.border()))
                            .cursor_pointer()
                            .hover(|d| d.bg(p.hover()))
                            .child(ui.label("+").text_color(p.primary()))
                            .child(
                                ui.label(ui.l.t("ui.add_provider_row"))
                                    .text_color(p.text2()),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_provider_modal(None, window, cx)
                            })),
                    ),
                ),
        )
}

pub fn render(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    div()
        .id("models-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(20.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(ui.headline_lg(ui.l.t("ui.models_title")))
                .child(ui.body_sm(ui.l.t("ui.models_sub"))),
        )
        .child(cli_section(ui, s, cx))
        .child(chain_section(this, ui, s, cx))
        .into_any_element()
}

// ------------------------------------------------------------------------------------------
// Modal "Adicionar Provedor de IA" (T13)
// ------------------------------------------------------------------------------------------

fn show_base_url(_preset_id: &str, kind: ProviderKind) -> bool {
    kind != ProviderKind::Cli
}

fn show_api_key(preset_id: &str, kind: ProviderKind) -> bool {
    kind != ProviderKind::Cli && !matches!(preset_id, "ollama" | "lmstudio")
}

fn show_cli_command(kind: ProviderKind) -> bool {
    kind == ProviderKind::Cli
}

fn validate_provider_fields(
    preset_id: &str,
    kind: ProviderKind,
    url: &str,
    model: &str,
    cmd: &str,
) -> Vec<(&'static str, &'static str)> {
    let mut errors = Vec::new();
    if kind == ProviderKind::Cli {
        if preset_id == "custom-cli" && cmd.trim().is_empty() {
            errors.push(("prov_cmd", "ui.command_required"));
        }
    } else {
        if preset_id == "custom" && url.trim().is_empty() {
            errors.push(("prov_url", "ui.base_url_required"));
        }
        if model.trim().is_empty() {
            errors.push(("prov_model", "ui.model_required"));
        }
    }
    errors
}

impl PromptLens {
    /// Abre o modal (novo ou edição) e preenche os campos.
    pub fn open_provider_modal(
        &mut self,
        editing: Option<Profile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_form_errors(cx);
        let (preset_id, model, url, cmd) = match &editing {
            Some(p) => (
                p.preset.clone(),
                p.model.clone(),
                p.base_url.clone(),
                p.command.clone(),
            ),
            None => {
                let preset = preset_or_custom("anthropic");
                (
                    "anthropic".to_string(),
                    preset.model.to_string(),
                    String::new(),
                    String::new(),
                )
            }
        };
        let preset_meta = preset_or_custom(&preset_id);
        let kind = preset_meta.provider;
        self.st.update(cx, |s, cx| {
            s.draft = Some(ProviderDraft {
                editing: editing.as_ref().map(|p| p.id.clone()),
                preset: preset_id.clone(),
                conn: None,
                models: Vec::new(),
            });
            cx.notify();
        });
        self.inp.prov_key.update(cx, |i, cx| {
            i.set_value(String::new(), window, cx);
            i.set_masked(true, window, cx);
        });
        self.inp
            .prov_model
            .update(cx, |i, cx| i.set_value(model, window, cx));
        self.inp
            .prov_url
            .update(cx, |i, cx| i.set_value(url, window, cx));
        self.inp
            .prov_cmd
            .update(cx, |i, cx| i.set_value(cmd, window, cx));
        self.pop = None;
        if show_cli_command(kind) {
            self.inp.prov_cmd.update(cx, |i, cx| i.focus(window, cx));
        } else if show_api_key(&preset_id, kind) {
            self.inp.prov_key.update(cx, |i, cx| i.focus(window, cx));
        } else {
            self.inp.prov_url.update(cx, |i, cx| i.focus(window, cx));
        }
        cx.notify();
    }

    pub fn close_provider_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, cx| {
            s.draft = None;
            cx.notify();
        });
        self.clear_form_errors(cx);
        self.refocus(window, cx);
    }

    pub fn select_modal_preset(
        &mut self,
        preset_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let preset = preset_or_custom(preset_id);
        let id = preset_id.to_string();
        self.clear_form_errors(cx);
        self.st.update(cx, |s, cx| {
            if let Some(d) = &mut s.draft {
                d.preset = id;
                d.conn = None;
                d.models.clear();
            }
            cx.notify();
        });
        let model = preset.model.to_string();
        let default_url = if matches!(preset_id, "ollama" | "lmstudio") {
            preset.base_url.to_string()
        } else {
            String::new()
        };
        self.inp
            .prov_model
            .update(cx, |i, cx| i.set_value(model, window, cx));
        self.inp
            .prov_url
            .update(cx, |i, cx| i.set_value(default_url, window, cx));
    }

    /// Perfil descrito pelo modal (mantém o id ao editar).
    pub fn draft_profile(&self, cx: &gpui::App) -> Option<Profile> {
        let s = self.st.read(cx);
        let draft = s.draft.as_ref()?;
        let id = draft.editing.clone().unwrap_or_else(new_id);
        let mut profile = s
            .profiles
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .unwrap_or_else(|| Profile::from_preset(&id, &draft.preset));
        profile.preset = draft.preset.clone();
        profile.provider = preset_or_custom(&draft.preset).provider;
        profile.label = preset_or_custom(&draft.preset).label.to_string();
        profile.model = self.inp.prov_model.read(cx).value().trim().to_string();
        profile.base_url = self.inp.prov_url.read(cx).value().trim().to_string();
        profile.command = self.inp.prov_cmd.read(cx).value().trim().to_string();
        Some(profile)
    }
}

pub fn provider_modal(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let draft = s.draft.as_ref()?;
    let p = ui.p;
    let preset = preset_or_custom(&draft.preset);
    let has_base_url = show_base_url(preset.id, preset.provider);
    let has_api_key = show_api_key(preset.id, preset.provider);
    let has_cli_cmd = show_cli_command(preset.provider);
    let editing_key = draft
        .editing
        .as_ref()
        .is_some_and(|id| s.key_sources.get(id) == Some(&KeySource::Secret));
    let testing = matches!(draft.conn, Some(Conn::Testing));
    let title = if draft.editing.is_some() {
        ui.l.t("ui.modal_title_edit")
    } else {
        ui.l.t("ui.modal_title")
    };
    let url_err = this.field_error("prov_url");
    let model_err = this.field_error("prov_model");
    let cmd_err = this.field_error("prov_cmd");

    let chips =
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(MODAL_PRESETS.iter().enumerate().map(|(i, id)| {
                let id = *id;
                let label = preset_or_custom(id)
                    .label
                    .replace(" (local)", "")
                    .replace(" (OpenAI-compatible)", " API");
                ui.pill(("preset", i), label, draft.preset == id).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.select_modal_preset(id, window, cx)
                    }),
                )
            }));

    let suggestions: Vec<String> = if draft.models.is_empty() {
        vec![preset.model.to_string()]
            .into_iter()
            .filter(|m| !m.is_empty())
            .collect()
    } else {
        draft.models.iter().map(|m| m.id.clone()).collect()
    };

    let panel = div()
        .w(px(540.))
        .max_h(px(700.))
        .flex()
        .flex_col()
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.primary_ring())
        .bg(p.card())
        .shadow_lg()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(20.))
                .py(px(14.))
                .border_b_1()
                .border_color(p.border())
                .child(ui.headline_md(title))
                .child(
                    ui.focusable(
                        div()
                            .id("modal-x")
                            .cursor_pointer()
                            .px(px(6.))
                            .rounded(px(RADIUS_SM))
                            .text_color(p.text2())
                            .hover(|d| d.text_color(p.text()))
                            .child("✕")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_provider_modal(window, cx)
                            })),
                    ),
                ),
        )
        .child(
            div()
                .id("modal-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(20.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .when(!has_cli_cmd, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .child(ui.field_label(ui.l.t("ui.provider")))
                            .child(chips),
                    )
                })
                .when(has_cli_cmd, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .child(ui.field_label(ui.l.t("ui.custom_command")))
                            .child(
                                ui.field_frame_invalid(cmd_err.is_some()).child(
                                    Input::new(&this.inp.prov_cmd)
                                        .appearance(false)
                                        .bordered(false),
                                ),
                            )
                            .children(cmd_err.clone().map(|e| ui.field_error(e))),
                    )
                })
                .when(has_base_url, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .child(ui.field_label(ui.l.t("ui.base_url")))
                            .child(
                                ui.field_frame_invalid(url_err.is_some()).child(
                                    Input::new(&this.inp.prov_url)
                                        .appearance(false)
                                        .bordered(false),
                                ),
                            )
                            .children(url_err.clone().map(|e| ui.field_error(e))),
                    )
                })
                .when(has_api_key, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                ui.field_label(ui.l.f("ui.api_key_for", &[("name", preset.label)])),
                            )
                            .child(
                                ui.field_frame().child(
                                    Input::new(&this.inp.prov_key)
                                        .appearance(false)
                                        .bordered(false)
                                        .mask_toggle(),
                                ),
                            )
                            .when(editing_key, |d| {
                                d.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(ui.micro("🔒").text_color(p.success()))
                                        .child(ui.micro(ui.l.t("ui.key_ok")).text_color(p.text()))
                                        .child(
                                            ui.micro(ui.l.t("ui.key_saved_hint"))
                                                .text_color(p.success()),
                                        ),
                                )
                            })
                            .child(ui.micro(ui.l.t("ui.cred_note")).text_color(p.muted())),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(ui.field_label(ui.l.t("ui.default_model")))
                        .child(
                            ui.field_frame_invalid(model_err.is_some()).child(
                                Input::new(&this.inp.prov_model)
                                    .appearance(false)
                                    .bordered(false),
                            ),
                        )
                        .children(model_err.clone().map(|e| ui.field_error(e)))
                        .child(div().flex().flex_wrap().gap(px(6.)).pt(px(8.)).children(
                            suggestions.into_iter().enumerate().map(|(i, m)| {
                                let value = m.clone();
                                ui.focusable(
                                    div()
                                        .id(("suggest", i))
                                        .px(px(8.))
                                        .py(px(3.))
                                        .rounded(px(RADIUS_SM))
                                        .border_1()
                                        .border_color(p.border())
                                        .cursor_pointer()
                                        .hover(|d| d.bg(p.hover()))
                                        .child(ui.mono(m, TEXT_MICRO))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            let value = value.clone();
                                            this.inp
                                                .prov_model
                                                .update(cx, |i, cx| i.set_value(value, window, cx));
                                        })),
                                )
                            }),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            ui.btn_secondary("modal-test", ui.l.t("ui.test_conn"))
                                .when(testing, |d| {
                                    d.opacity(0.55).tab_stop(false).cursor_default()
                                })
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    if testing {
                                        return;
                                    }
                                    let Some(profile) = this.draft_profile(cx) else {
                                        return;
                                    };
                                    let key = this.inp.prov_key.read(cx).value().to_string();
                                    this.st.update(cx, |s, cx| {
                                        s.test_profile(profile, Some(key), true, cx)
                                    });
                                })),
                        )
                        .children(conn_label(ui, draft.conn.as_ref())),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(20.))
                .py(px(12.))
                .border_t_1()
                .border_color(p.border())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(ui.kbd("Esc"))
                        .child(ui.micro(ui.l.t("ui.cancel"))),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            ui.btn_secondary("modal-cancel", ui.l.t("ui.cancel"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_provider_modal(window, cx)
                                })),
                        )
                        .child(
                            ui.btn_primary("modal-save", ui.l.t("ui.save_provider"), None)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let Some(profile) = this.draft_profile(cx) else {
                                        return;
                                    };
                                    let errors = validate_provider_fields(
                                        &profile.preset,
                                        profile.provider,
                                        &profile.base_url,
                                        &profile.model,
                                        &profile.command,
                                    );
                                    if !errors.is_empty() {
                                        let l = this.st.read(cx).l();
                                        let first = errors[0].0;
                                        for (field, key) in errors {
                                            this.set_field_error(field, l.t(key), cx);
                                        }
                                        match first {
                                            "prov_cmd" => this
                                                .inp
                                                .prov_cmd
                                                .update(cx, |i, cx| i.focus(window, cx)),
                                            "prov_url" => this
                                                .inp
                                                .prov_url
                                                .update(cx, |i, cx| i.focus(window, cx)),
                                            _ => this
                                                .inp
                                                .prov_model
                                                .update(cx, |i, cx| i.focus(window, cx)),
                                        }
                                        return;
                                    }
                                    this.clear_form_errors(cx);
                                    let key = this.inp.prov_key.read(cx).value().to_string();
                                    this.st.update(cx, |s, cx| {
                                        s.save_provider(profile, Some(key), cx)
                                    });
                                    this.refocus(window, cx);
                                })),
                        ),
                ),
        );

    Some(
        div()
            .id("provider-modal")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.overlay())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_provider_modal(window, cx)),
            )
            .child(panel)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggested_models_per_cli() {
        assert_eq!(
            suggested_models("claude-code"),
            ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
        );
        assert_eq!(
            suggested_models("codex"),
            [
                "gpt-6.2-sol",
                "gpt-6.2-astra",
                "gpt-6.1-sol",
                "gpt-6.1-terra",
                "gpt-6-astra",
                "gpt-6-luna"
            ]
        );
        assert_eq!(
            suggested_models("agy-cli"),
            [
                "gemini-4-neon",
                "gemini-4-carbon",
                "gemini-4-hydrogen",
                "claude-sonnet-5-5",
                "claude-opus-5-5"
            ]
        );
        assert!(suggested_models("gemini-cli").is_empty());
        assert!(suggested_models("custom-cli").is_empty());
    }

    #[test]
    fn all_three_subscription_clis_offer_effort() {
        for preset in ["claude-code", "codex", "agy-cli"] {
            assert!(supports_effort(preset), "{preset}");
            assert!(!suggested_models(preset).is_empty(), "{preset}");
        }
        assert!(!supports_effort("custom-cli"));
    }

    #[test]
    fn cli_rows_list_agy_instead_of_gemini() {
        let rows = cli_rows();
        assert_eq!(rows[2].0, CliKind::AgyCli);
        assert_eq!(rows[2].1, "Agy CLI");
    }

    #[test]
    fn provider_modal_field_visibility_and_validation() {
        assert!(show_base_url("ollama", ProviderKind::OpenAi));
        assert!(show_base_url("lmstudio", ProviderKind::OpenAi));
        assert!(show_base_url("custom", ProviderKind::OpenAi));
        assert!(show_base_url("openai", ProviderKind::OpenAi));
        assert!(!show_base_url("claude-code", ProviderKind::Cli));

        assert!(!show_api_key("ollama", ProviderKind::OpenAi));
        assert!(!show_api_key("lmstudio", ProviderKind::OpenAi));
        assert!(!show_api_key("claude-code", ProviderKind::Cli));
        assert!(show_api_key("anthropic", ProviderKind::Anthropic));
        assert!(show_api_key("custom", ProviderKind::OpenAi));

        assert!(show_cli_command(ProviderKind::Cli));
        assert!(!show_cli_command(ProviderKind::OpenAi));

        assert_eq!(
            validate_provider_fields("custom", ProviderKind::OpenAi, "", "", ""),
            vec![
                ("prov_url", "ui.base_url_required"),
                ("prov_model", "ui.model_required")
            ]
        );
        assert_eq!(
            validate_provider_fields("custom-cli", ProviderKind::Cli, "", "", "   "),
            vec![("prov_cmd", "ui.command_required")]
        );
        assert!(
            validate_provider_fields("ollama", ProviderKind::OpenAi, "", "llama3", "").is_empty()
        );
    }
}
