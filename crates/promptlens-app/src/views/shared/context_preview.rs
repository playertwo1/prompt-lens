use super::*;

/// Resumo da cadeia (`Claude Code (Assinatura) · Fallback: Gemini`).
pub fn chain_summary(ui: &Ui, s: &AppState) -> String {
    let labels = s.chain_labels();
    match labels.as_slice() {
        [] if s.loaded => ui.l.t("ui.chain_empty").to_string(),
        [] => ui.l.t("ui.chain_auto").to_string(),
        [first] => ui.l.f("ui.chain_single", &[("first", first)]),
        [first, rest @ ..] => {
            ui.l.f("ui.chain_summary", &[("first", first), ("next", &rest[0])])
        }
    }
}

pub fn context_strip(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
    limit: usize,
) -> impl IntoElement {
    let p = ui.p;
    let used = s.context_tokens();
    let budget = s.effective_context_budget();
    let at_budget = used > 0 && used >= budget;
    let secrets = s.secrets_total();
    let has_payload = !s.context.is_empty() && !s.context_busy;
    let has_active_payload = !s.context_busy && s.active_context_count() > 0;
    let omitted_count = s.omitted_context.len();
    let expanded = this.context_strip_expanded;
    let pinned_count = s.context.iter().filter(|c| c.pinned).count();
    let visible_cap = if expanded {
        s.context.len()
    } else {
        limit.max(pinned_count)
    };
    let hidden_count = s.context.len().saturating_sub(visible_cap);
    let shown = s.context.iter().take(visible_cap);
    let secrets_chip: AnyElement = if secrets > 0 {
        let label = format!(
            "⚠ {} ({})",
            ui.l.f("ui.secrets_n", &[("count", &secrets.to_string())]),
            ui.l.t("ui.inspect")
        );
        div()
            .id("ctx-strip-secrets-btn")
            .px(px(8.))
            .py(px(3.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.warning())
            .bg(p.warning_tint())
            .cursor_pointer()
            .focusable_ring(this.focus.get("ctx-strip-secrets-btn", cx), p)
            .child(ui.mono(label, TEXT_MICRO).text_color(p.warning()))
            .on_activate(cx, |this, _window, cx| {
                this.inspect_pre_send_secrets = !this.inspect_pre_send_secrets;
                cx.notify();
            })
            .into_any_element()
    } else {
        div()
            .px(px(8.))
            .py(px(3.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.card())
            .child(
                ui.mono(
                    ui.l.f("ui.secrets_n", &[("count", &secrets.to_string())]),
                    TEXT_MICRO,
                )
                .text_color(p.text2()),
            )
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .children(shown.enumerate().map(|(i, c)| {
                    let id = c.id.clone();
                    let checked = !s.excluded.contains(&c.id);
                    let pinned = c.pinned;
                    ui.check_chip(
                        ("ctx", i),
                        c.label.clone(),
                        checked,
                        this.focus.get(format!("ctx:{}", c.id), cx),
                    )
                    .when(pinned && checked, |d| d.border_color(p.primary()))
                    .on_activate(cx, move |this, _window, cx| {
                        let id = id.clone();
                        let prompt = this.composer_text(cx);
                        this.st
                            .update(cx, |s, cx| s.toggle_context(&id, prompt, cx));
                    })
                }))
                .when(s.context.is_empty(), |d| {
                    let text = if s.context_busy {
                        ui.l.t("ui.ctx_gathering")
                    } else {
                        ui.l.t("ui.ctx_empty")
                    };
                    d.child(ui.micro(text).text_color(p.muted()))
                })
                .when(
                    hidden_count > 0 || (expanded && s.context.len() > limit.max(pinned_count)),
                    |d| {
                        let label = if expanded {
                            ui.l.t("ui.show_less").to_string()
                        } else {
                            ui.l.f("ui.n_items", &[("count", &hidden_count.to_string())])
                        };
                        d.child(
                            div()
                                .id("ctx-strip-toggle")
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(p.border_control())
                                .bg(p.card())
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.hover()))
                                .focusable_ring(this.focus.get("ctx-strip-toggle", cx), p)
                                .child(ui.micro(label).text_color(p.primary()))
                                .on_activate(cx, |this, _window, cx| {
                                    this.context_strip_expanded = !this.context_strip_expanded;
                                    cx.notify();
                                }),
                        )
                    },
                )
                .when(has_payload, |d| {
                    let active = this.preview_context_payload;
                    let label = if active {
                        ui.l.t("ui.hide_payload")
                    } else {
                        ui.l.t("ui.view_payload")
                    };
                    d.child(
                        div()
                            .id("ctx-strip-payload-btn")
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .cursor_pointer()
                            .when(active, |d| {
                                d.border_color(p.primary())
                                    .bg(p.primary_tint())
                                    .text_color(p.primary())
                            })
                            .when(!active, |d| {
                                d.border_color(p.border_control())
                                    .bg(p.card())
                                    .text_color(p.text2())
                                    .hover(move |s| s.bg(p.hover()))
                            })
                            .focusable_ring(this.focus.get("ctx-strip-payload-btn", cx), p)
                            .child(ui.micro(label).text_color(if active {
                                p.primary()
                            } else {
                                p.text2()
                            }))
                            .on_activate(cx, |this, _window, cx| {
                                this.preview_context_payload = !this.preview_context_payload;
                                if this.preview_context_payload {
                                    let prompt = this.composer_text(cx);
                                    this.st.update(cx, |s, _| {
                                        let _ = s.record_previewed_origins(&prompt);
                                    });
                                }
                                cx.notify();
                            }),
                    )
                })
                .when(has_active_payload, |d| {
                    d.child(
                        div()
                            .id("ctx-strip-copy-btn")
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(p.border_control())
                            .bg(p.surface())
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.hover()))
                            .focusable_ring(this.focus.get("ctx-strip-copy-btn", cx), p)
                            .child(
                                ui.micro(copy_context_button_label(ui.l, s.context_export_format))
                                    .text_color(p.text()),
                            )
                            .on_activate(cx, |this, _window, cx| {
                                this.copy_packed_context(cx);
                            }),
                    )
                })
                .when(omitted_count > 0, |d| {
                    let chevron = if this.show_omitted_context {
                        "▾"
                    } else {
                        "▸"
                    };
                    let label = format!(
                        "{chevron} {}",
                        ui.l.f("ui.omitted_chip", &[("count", &omitted_count.to_string())])
                    );
                    d.child(
                        div()
                            .id("ctx-strip-omitted-btn")
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(p.warning())
                            .bg(p.warning_tint())
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .focusable_ring(this.focus.get("ctx-strip-omitted-btn", cx), p)
                            .child(ui.mono(label, TEXT_MICRO).text_color(p.warning()))
                            .on_activate(cx, |this, _window, cx| {
                                this.show_omitted_context = !this.show_omitted_context;
                                cx.notify();
                            }),
                    )
                })
                .child(
                    div()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(if at_budget { p.warning() } else { p.border() })
                        .bg(if at_budget {
                            p.warning_tint()
                        } else {
                            p.card()
                        })
                        .child(
                            ui.mono(format_ctx_budget(ui.l, used, budget), TEXT_MICRO)
                                .text_color(if at_budget { p.warning() } else { p.text2() }),
                        ),
                )
                .child(origins_toggle_button(
                    this,
                    ui,
                    "ctx-strip-origins-btn",
                    s.origins_preview_open,
                    |this, _window, cx| {
                        let prompt = this.composer_text(cx);
                        this.st
                            .update(cx, |s, cx| s.toggle_origins_preview(&prompt, cx));
                    },
                    cx,
                ))
                .child(secrets_chip),
        )
        .child(token_controls_strip(
            this,
            ui,
            s,
            "floating-ctx",
            has_payload,
            cx,
        ))
        .when(this.show_budget_popover, |d| {
            d.child(token_budget_popover_panel(this, ui, s, "floating-ctx", cx))
        })
        .when(this.show_token_tree && has_payload, |d| {
            d.children(standalone_token_tree_panel(
                this,
                ui,
                s,
                "floating-token-tree",
                cx,
            ))
        })
        .when(s.origins_preview_open, |d| {
            let prompt = this.composer_text(cx);
            let resolved = s.resolve_editor_instructions(&prompt);
            d.child(origins_panel(
                ui,
                "floating-origins-preview",
                &resolved.origins,
                140.0,
            ))
        })
        .when(this.inspect_pre_send_secrets && secrets > 0, |d| {
            d.child(pre_send_redactions_panel(
                ui,
                s,
                "floating-presend-secrets",
                96.0,
            ))
        })
        .when(this.show_omitted_context && omitted_count > 0, |d| {
            d.child(omitted_context_panel(
                this,
                ui,
                s,
                "floating-omitted-context",
                96.0,
                cx,
            ))
        })
        .when(this.preview_context_payload && has_payload, |d| {
            d.child(packed_context_preview_panel(
                this,
                ui,
                s,
                "floating-payload-preview",
                140.0,
                cx,
            ))
        })
}

/// Indicador do rodapé (`● Claude Code · haiku · Auto`).
/// No Flutuante/Mini abre `Pop::Model` inline; no Workbench abre a aba Modelos.
pub fn model_indicator(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let line = s.primary_model_line(ui.l.lang());
    let configured = line.is_some();
    let inline_popover = matches!(s.mode, Mode::Floating | Mode::Mini);
    let model_open = this.pop == Some(Pop::Model);
    let tip = [
        line.clone().unwrap_or_default(),
        s.chain_labels().join(" → "),
    ]
    .join("\n");
    let text = match line {
        Some(line) if s.mode == Mode::Mini => line,
        Some(line) => match s.chain_labels().as_slice() {
            [_, next, ..] => format!("{line} · Fallback: {next}"),
            _ => line,
        },
        None => chain_summary(ui, s),
    };
    let dot = if configured || !s.loaded {
        p.success()
    } else {
        p.danger()
    };
    let trailing = if inline_popover {
        if model_open { "▾" } else { "▴" }
    } else {
        "⚙"
    };
    div()
        .id("model-indicator")
        .flex_1()
        .min_w_0()
        .max_w_full()
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(6.))
        .py(px(2.))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(|d| d.bg(p.hover()))
        .focusable_ring(this.focus.get("model-indicator", cx), p)
        .child(div().size(px(6.)).flex_none().rounded(px(9999.)).bg(dot))
        .child(ui.micro(text).min_w_0().truncate())
        .child(ui.micro(trailing).flex_none().text_color(p.muted()))
        .on_activate(cx, |this, window, cx| {
            let mode = this.st.read(cx).mode;
            if matches!(mode, Mode::Floating | Mode::Mini) {
                this.open_pop(Pop::Model, window, cx);
            } else {
                this.open_workbench_at(Tab::Models, window, cx);
            }
        })
}

pub fn shortcut_hint(ui: &Ui, key: &str, label: impl Into<SharedString>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(ui.kbd(key.to_string()))
        .child(ui.micro(label))
}

/// Linha de ações de editor/modal: Cancelar (com confirmação de 2 cliques quando armado) + Salvar.
#[expect(
    clippy::too_many_arguments,
    reason = "shared editor footer helper takes explicit IDs, focus handles, and callbacks"
)]
pub fn editor_action_buttons(
    this: &PromptLens,
    ui: &Ui,
    armed_key: &str,
    cancel_id: impl Into<ElementId>,
    save_id: impl Into<ElementId>,
    save_label: impl Into<SharedString>,
    cancel_focus: FocusHandle,
    save_focus: FocusHandle,
    on_cancel: impl Fn(&mut PromptLens, &mut Window, &mut Context<PromptLens>) + 'static,
    on_save: impl Fn(&mut PromptLens, &mut Window, &mut Context<PromptLens>) + 'static,
    cx: &Context<PromptLens>,
) -> Div {
    div()
        .flex()
        .gap(px(8.))
        .child(
            if this.is_armed(armed_key) {
                ui.btn_confirm(cancel_id, ui.l.t("ui.cancel"), true, cancel_focus)
            } else {
                ui.btn_secondary(cancel_id, ui.l.t("ui.cancel"), cancel_focus)
            }
            .on_activate(cx, on_cancel),
        )
        .child(
            ui.btn_primary(save_id, save_label, None, save_focus)
                .on_activate(cx, on_save),
        )
}

// ------------------------------------------------------------------------------------------
// Resultado, banners e entrega
// ------------------------------------------------------------------------------------------

pub(super) fn summarize_secret_labels(redactions: &[crate::engine::RedactionGroup]) -> String {
    let mut labels: Vec<&str> = Vec::new();
    for group in redactions {
        for entry in &group.entries {
            let label = entry.label.as_str();
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
    }
    labels.join(", ")
}

pub(super) fn format_redaction_entry(
    entry: &promptlens_core::context::secrets::RedactionEntry,
) -> String {
    if entry.count > 1 {
        format!("{} ×{} → {}", entry.label, entry.count, entry.placeholder)
    } else {
        format!("{} → {}", entry.label, entry.placeholder)
    }
}

pub(super) fn format_redaction_groups(
    groups: &[crate::engine::RedactionGroup],
    lang: crate::i18n::Lang,
) -> Vec<(String, String)> {
    groups
        .iter()
        .map(|group| {
            let source = group.source.label(lang);
            let items: Vec<String> = group.entries.iter().map(format_redaction_entry).collect();
            (source, items.join(" · "))
        })
        .collect()
}

/// Divide uma linha em segmentos `(trecho, eh_placeholder_redigido)` para destaque visual.
pub(super) fn split_redaction_markers(line: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut pos = 0usize;
    let mut plain_start = 0usize;
    while pos < bytes.len() {
        if bytes[pos] == b'[' {
            let rest = &line[pos..];
            if rest.starts_with(promptlens_core::context::secrets::REDACTED) {
                if plain_start < pos {
                    out.push((&line[plain_start..pos], false));
                }
                let end = pos + promptlens_core::context::secrets::REDACTED.len();
                out.push((&line[pos..end], true));
                pos = end;
                plain_start = pos;
                continue;
            }
            if let Some(after_prefix) = rest.strip_prefix("[REDACTED_")
                && let Some(close_rel) = after_prefix.find(']')
            {
                let kind = &after_prefix[..close_rel];
                if !kind.is_empty() && kind.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    if plain_start < pos {
                        out.push((&line[plain_start..pos], false));
                    }
                    let end = pos + "[REDACTED_".len() + close_rel + 1;
                    out.push((&line[pos..end], true));
                    pos = end;
                    plain_start = pos;
                    continue;
                }
            }
        }
        let ch_len = line[pos..].chars().next().map_or(1, char::len_utf8);
        pos += ch_len;
    }
    if plain_start < line.len() {
        out.push((&line[plain_start..], false));
    }
    if out.is_empty() {
        out.push(("", false));
    }
    out
}

pub(super) const PREVIEW_MAX_LINES: usize = 250;

/// Segmento pré-analisado de uma linha de código no preview (texto + destaque de redação).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewSegment {
    pub text: SharedString,
    pub redacted: bool,
}

/// Linha pré-analisada pronta para renderização sem novas alocações de strings por frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPreviewLine {
    pub line_no: SharedString,
    pub segments: Vec<PreviewSegment>,
}

/// Snapshot pré-analisado de um bloco de código (contagem total de linhas + até `PREVIEW_MAX_LINES` linhas).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCodePreview {
    pub total_lines: usize,
    pub lines: Vec<ParsedPreviewLine>,
}

/// Snapshot em cache do payload XML `<project_context>`, linhas pré-analisadas, tokens BPE e árvore de tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedPackedContextPreview {
    pub xml: String,
    pub preview: ParsedCodePreview,
    pub tokens: usize,
    pub token_tree: promptlens_core::context::TokenTreeNode,
}

/// Analisa `content` em uma única passagem sem coletar todas as linhas em `Vec<&str>`,
/// contando o total de linhas e pré-processando apenas as primeiras `PREVIEW_MAX_LINES`.
pub fn parse_code_preview(content: &str) -> ParsedCodePreview {
    let mut total_lines = 0usize;
    let mut lines = Vec::new();
    for line in content.lines() {
        if total_lines < PREVIEW_MAX_LINES {
            let segments = split_redaction_markers(line)
                .into_iter()
                .map(|(seg, redacted)| PreviewSegment {
                    text: SharedString::from(seg.to_string()),
                    redacted,
                })
                .collect();
            lines.push(ParsedPreviewLine {
                line_no: SharedString::from(format!("{:>3}", total_lines + 1)),
                segments,
            });
        }
        total_lines += 1;
    }
    ParsedCodePreview { total_lines, lines }
}

/// Painel âmbar pré-envio com os placeholders de segredos mascarados por item de contexto ativo.
pub fn pre_send_redactions_panel(
    ui: &Ui,
    s: &AppState,
    id: &'static str,
    max_h: f32,
) -> AnyElement {
    let p = ui.p;
    let groups = s.active_context_redactions();
    let formatted = format_redaction_groups(&groups, ui.l.lang());
    let mut panel = div()
        .id(id)
        .max_h(px(max_h))
        .overflow_y_scroll()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.warning())
        .bg(p.warning_tint())
        .flex()
        .flex_col()
        .gap(px(6.));
    if !formatted.is_empty() {
        for (idx, (source, entries)) in formatted.into_iter().enumerate() {
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                ui.mono(source, TEXT_MICRO)
                                    .text_color(p.warning())
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .when(idx == 0, |d| {
                                d.child(
                                    ui.micro(ui.l.t("ui.auto_masking_active"))
                                        .text_color(p.warning()),
                                )
                            }),
                    )
                    .child(ui.mono(entries, TEXT_MICRO).text_color(p.text2())),
            );
        }
    } else {
        let labels = s.active_context_masked_labels();
        let fallback = if labels.is_empty() {
            ui.l.t("ui.inspect_none").to_string()
        } else {
            labels.join(", ")
        };
        panel = panel.child(ui.mono(fallback, TEXT_MICRO).text_color(p.text2()));
    }
    panel.into_any_element()
}

/// Renderiza um bloco monospace pré-analisado com numeração de linhas e destaque `[REDACTED_*]`.
pub fn render_parsed_code_preview(
    ui: &Ui,
    id: impl Into<gpui::ElementId>,
    preview: &ParsedCodePreview,
    max_h: f32,
) -> AnyElement {
    let p = ui.p;
    let mut box_div = div()
        .id(id)
        .max_h(px(max_h))
        .overflow_y_scroll()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.surface())
        .flex()
        .flex_col()
        .gap(px(2.));
    for line in &preview.lines {
        let mut line_row = div().flex().flex_wrap().items_baseline().gap(px(2.)).child(
            ui.mono(line.line_no.clone(), TEXT_MICRO)
                .text_color(p.muted())
                .pr(px(8.))
                .flex_none(),
        );
        for seg in &line.segments {
            if seg.redacted {
                line_row = line_row.child(
                    div()
                        .px(px(4.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(p.warning())
                        .bg(p.warning_tint())
                        .child(
                            ui.mono(seg.text.clone(), TEXT_MICRO)
                                .text_color(p.warning()),
                        ),
                );
            } else {
                line_row =
                    line_row.child(ui.mono(seg.text.clone(), TEXT_MICRO).text_color(p.text()));
            }
        }
        box_div = box_div.child(line_row);
    }
    if preview.total_lines > PREVIEW_MAX_LINES {
        let remaining = (preview.total_lines - PREVIEW_MAX_LINES).to_string();
        box_div = box_div.child(
            ui.mono(
                ui.l.f("ui.preview_lines_more", &[("count", &remaining)]),
                TEXT_MICRO,
            )
            .text_color(p.muted()),
        );
    }
    box_div.into_any_element()
}

/// Bloco monospace escuro com numeração de linhas e destaque para placeholders `[REDACTED_*]`.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "streaming uncached helper retained alongside cached preview renderer"
    )
)]
pub fn redacted_code_preview(
    ui: &Ui,
    id: impl Into<gpui::ElementId>,
    content: &str,
    max_h: f32,
) -> AnyElement {
    let parsed = parse_code_preview(content);
    render_parsed_code_preview(ui, id, &parsed, max_h)
}

/// Formata contagens compactas para UI (`850` -> `"850"`, `4200` -> `"4.2k"`).
pub fn format_compact_count(count: usize) -> String {
    if count >= 1_000 {
        format!("{:.1}k", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

/// Rótulo localizado do formato de exportação do contexto (`XML` ou `Markdown`).
pub fn context_format_label(l: L, format: ContextFormat) -> SharedString {
    match format {
        ContextFormat::Xml => l.t("ui.payload_format_xml"),
        ContextFormat::Markdown => l.t("ui.payload_format_markdown"),
    }
}

/// Rótulo do botão de cópia na faixa de contexto refletindo o formato ativo.
pub fn copy_context_button_label(l: L, format: ContextFormat) -> String {
    format!(
        "{} ({})",
        l.t("ui.copy_context"),
        context_format_label(l, format)
    )
}

/// Toast localizado exibido após copiar o payload no formato ativo.
pub fn format_packed_context_copied_toast_for(
    l: L,
    format: ContextFormat,
    items: usize,
    tokens: usize,
    secrets: usize,
) -> String {
    let key = match format {
        ContextFormat::Xml => "ui.context_copied_toast",
        ContextFormat::Markdown => "ui.context_copied_toast_markdown",
    };
    l.f(
        key,
        &[
            ("items", &items.to_string()),
            ("tokens", &format_compact_count(tokens)),
            ("secrets", &secrets.to_string()),
        ],
    )
}

/// Toast localizado exibido após copiar o payload `<project_context>`.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "XML-default wrapper retained for backwards compatibility and i18n unit tests"
    )
)]
pub fn format_packed_context_copied_toast(
    l: L,
    items: usize,
    tokens: usize,
    secrets: usize,
) -> String {
    format_packed_context_copied_toast_for(l, ContextFormat::Xml, items, tokens, secrets)
}

/// Rótulo localizado do motivo de omissão retornado por `fit_budget_with_report`.
pub fn omission_reason_label(
    l: L,
    reason: promptlens_core::context::OmissionReason,
) -> SharedString {
    match reason {
        promptlens_core::context::OmissionReason::BudgetExhausted => {
            l.t("ui.omission_budget_exhausted")
        }
        promptlens_core::context::OmissionReason::InsufficientRemainingRoom => {
            l.t("ui.omission_insufficient_room")
        }
    }
}

/// Rótulo localizado do `kind` interno de `OmittedItem`.
pub fn omitted_kind_label(l: L, kind: &str) -> SharedString {
    match kind {
        "workspace" => l.t("ui.omitted_kind_workspace"),
        "agent" => l.t("ui.omitted_kind_agent"),
        "skill" => l.t("ui.omitted_kind_skill"),
        "rules" => l.t("ui.omitted_kind_rules"),
        "spec" => l.t("ui.omitted_kind_spec"),
        "stack" => l.t("ui.omitted_kind_stack"),
        "skills" => l.t("ui.omitted_kind_skills"),
        "file" => l.t("ui.omitted_kind_file"),
        "git" => l.t("ui.omitted_kind_git"),
        "tree" => l.t("ui.omitted_kind_tree"),
        "mention" => l.t("ui.omitted_kind_mention"),
        _ => l.t("ui.omitted_kind_other"),
    }
}

/// Próximo nível de orçamento acima do atual, ou `None` se já estiver em `Level::Max`.
pub fn next_budget_level(level: Level) -> Option<Level> {
    match level {
        Level::Off => Some(Level::Basic),
        Level::Basic => Some(Level::Standard),
        Level::Standard => Some(Level::Deep),
        Level::Deep => Some(Level::Max),
        Level::Max => None,
    }
}

/// Retorna o caminho normalizado a fixar se um item omitido puder ser fixado inline.
pub fn omitted_item_pin_path(
    item: &promptlens_core::context::OmittedItem,
    s: &AppState,
) -> Option<String> {
    if s.project.is_none() || item.kind != "file" || item.id.starts_with("extra:") {
        return None;
    }
    let normalized = item.label.trim().replace('\\', "/");
    let normalized = normalized.trim_start_matches("./").trim_start_matches('/');
    if normalized.is_empty() {
        return None;
    }
    let filters = s.active_project_filters();
    if filters.always_include.iter().any(|p| p == normalized) {
        return None;
    }
    Some(normalized.to_string())
}

/// Lista rolável dos itens omitidos por orçamento, com cabeçalho de nível/aumento,
/// rótulo localizado por tipo e ação inline para fixar arquivos omitidos.
pub fn omitted_context_panel(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    id: &'static str,
    max_h: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let step_up_control: AnyElement = if let Some(next_level) = next_budget_level(s.level) {
        let step_up_id = format!("{id}-step-up");
        let next_label = ui.l.t(level_label_key(next_level));
        let btn_label = ui.l.f(
            "ui.omitted_step_up_budget",
            &[("level", next_label.as_ref())],
        );
        div()
            .id(SharedString::from(step_up_id.clone()))
            .px(px(8.))
            .py(px(2.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border_control())
            .bg(p.surface())
            .cursor_pointer()
            .flex_none()
            .hover(move |s| s.bg(p.card()))
            .focusable_ring(this.focus.get(step_up_id, cx), p)
            .child(ui.micro(btn_label).text_color(p.text()))
            .on_activate(cx, move |this, _window, cx| {
                let prompt = this.composer_text(cx);
                this.st
                    .update(cx, |s, cx| s.set_level(next_level, prompt, cx));
            })
            .into_any_element()
    } else {
        ui.micro(ui.l.t("ui.omitted_budget_at_max"))
            .text_color(p.muted())
            .flex_none()
            .into_any_element()
    };

    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(10.))
        .py(px(4.))
        .border_b_1()
        .border_color(p.border())
        .bg(p.hover())
        .child(
            ui.mono(level_summary(ui, s.level), TEXT_MICRO)
                .text_color(p.text2()),
        )
        .child(step_up_control);

    let mut list = div()
        .id(id)
        .max_h(px(max_h))
        .overflow_y_scroll()
        .flex()
        .flex_col();
    for (idx, item) in s.omitted_context.iter().enumerate() {
        let chars_str = ui.l.f(
            "ui.omitted_chars",
            &[("chars", &format_compact_count(item.chars))],
        );
        let reason = omission_reason_label(ui.l, item.reason);
        let kind_label = omitted_kind_label(ui.l, &item.kind);
        let pin_path = omitted_item_pin_path(item, s);
        let pin_el_id = format!("{id}-pin:{idx}");
        let pin_focus_key = format!("{id}-pin:{}", item.id);
        list = list.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(10.))
                .py(px(4.))
                .when(idx > 0, |d| d.border_t_1().border_color(p.border()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .min_w_0()
                        .child(
                            div()
                                .px(px(5.))
                                .py(px(1.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.card())
                                .flex_none()
                                .child(ui.mono(kind_label, TEXT_MICRO).text_color(p.text2())),
                        )
                        .child(
                            ui.mono(item.label.clone(), TEXT_MICRO)
                                .text_color(p.text())
                                .truncate(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .flex_none()
                        .child(
                            ui.mono(format!("{chars_str} · {reason}"), TEXT_MICRO)
                                .text_color(p.warning()),
                        )
                        .when_some(pin_path, |d, path| {
                            d.child(
                                div()
                                    .id(SharedString::from(pin_el_id))
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .border_color(p.border_control())
                                    .bg(p.card())
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.hover()))
                                    .focusable_ring(this.focus.get(pin_focus_key, cx), p)
                                    .child(
                                        ui.micro(ui.l.t("ui.omitted_pin_action"))
                                            .text_color(p.text()),
                                    )
                                    .on_activate(cx, move |this, _window, cx| {
                                        let prompt = this.composer_text(cx);
                                        let path = path.clone();
                                        this.st.update(cx, |s, cx| {
                                            s.pin_context_pattern(path, prompt, cx)
                                        });
                                    }),
                            )
                        }),
                ),
        );
    }
    div()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.surface())
        .flex()
        .flex_col()
        .child(header)
        .child(list)
        .into_any_element()
}

/// Faixa recolhível de itens omitidos pelo orçamento no card de contexto do Workbench.
pub fn omitted_context_strip(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let count = s.omitted_context.len();
    let total_chars = format_compact_count(s.omitted_context_chars());
    let chevron = if this.show_omitted_context {
        "▾"
    } else {
        "▸"
    };
    div()
        .flex()
        .flex_col()
        .border_b_1()
        .border_color(p.border())
        .bg(p.card())
        .child(
            div()
                .id("workbench-omitted-toggle")
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(14.))
                .py(px(6.))
                .cursor_pointer()
                .hover(move |s| s.bg(p.hover()))
                .focusable_ring(this.focus.get("workbench-omitted-toggle", cx), p)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(ui.mono(chevron, TEXT_MICRO).text_color(p.warning()))
                        .child(
                            ui.label(
                                ui.l.f("ui.omitted_by_budget", &[("count", &count.to_string())]),
                            )
                            .text_color(p.text()),
                        ),
                )
                .child(
                    ui.mono(
                        ui.l.f("ui.omitted_chars_total", &[("chars", &total_chars)]),
                        TEXT_MICRO,
                    )
                    .text_color(p.warning()),
                )
                .on_activate(cx, |this, _window, cx| {
                    this.show_omitted_context = !this.show_omitted_context;
                    cx.notify();
                }),
        )
        .when(this.show_omitted_context, |d| {
            d.child(
                div()
                    .px(px(10.))
                    .pb(px(8.))
                    .pt(px(2.))
                    .child(omitted_context_panel(
                        this,
                        ui,
                        s,
                        "workbench-omitted-context",
                        120.0,
                        cx,
                    )),
            )
        })
        .into_any_element()
}

/// Pré-visualização do payload empacotado com os itens ativos em XML ou Markdown.
pub fn packed_context_preview_panel(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    id: &'static str,
    max_h: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let cached = this.cached_packed_context_preview(s);
    if cached.xml.is_empty() {
        return div()
            .id(id)
            .px(px(10.))
            .py(px(8.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.surface())
            .child(
                ui.body_sm(ui.l.t("ui.payload_empty_active"))
                    .text_color(p.muted()),
            )
            .into_any_element();
    }
    let format = s.context_export_format;
    let line_numbers = s.context_export_line_numbers;
    let compress_code = s.context_compress_code;
    let total_lines = cached.preview.total_lines;
    let token_est = format_compact_count(cached.tokens);
    let meta_key = match format {
        ContextFormat::Xml => "ui.payload_bar_meta",
        ContextFormat::Markdown => "ui.payload_bar_meta_markdown",
    };
    let meta = ui.l.f(
        meta_key,
        &[("lines", &total_lines.to_string()), ("tokens", &token_est)],
    );
    let copy_label = match format {
        ContextFormat::Xml => ui.l.t("ui.copy_full_xml"),
        ContextFormat::Markdown => ui.l.t("ui.copy_full_markdown"),
    };
    let xml_id = format!("{id}-fmt-xml");
    let md_id = format!("{id}-fmt-md");
    let lines_id = format!("{id}-line-numbers");
    let compress_id = format!("{id}-compress-code");
    let copy_id = format!("{id}-copy-xml");
    let is_xml = format == ContextFormat::Xml;
    let is_md = format == ContextFormat::Markdown;
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(10.))
                .py(px(5.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(p.border())
                .bg(p.hover())
                .child(ui.mono(meta, TEXT_MICRO).text_color(p.text2()))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .id(SharedString::from(xml_id.clone()))
                                        .px(px(7.))
                                        .py(px(2.))
                                        .rounded(px(RADIUS_SM))
                                        .border_1()
                                        .cursor_pointer()
                                        .when(is_xml, |d| {
                                            d.border_color(p.primary()).bg(p.primary_tint())
                                        })
                                        .when(!is_xml, |d| {
                                            d.border_color(p.border_control())
                                                .bg(p.surface())
                                                .hover(move |s| s.bg(p.card()))
                                        })
                                        .focusable_ring(this.focus.get(xml_id, cx), p)
                                        .child(
                                            ui.micro(ui.l.t("ui.payload_format_xml")).text_color(
                                                if is_xml { p.primary() } else { p.text2() },
                                            ),
                                        )
                                        .on_activate(cx, |this, _window, cx| {
                                            this.st.update(cx, |s, cx| {
                                                if s.context_export_format != ContextFormat::Xml {
                                                    s.context_export_format = ContextFormat::Xml;
                                                    cx.notify();
                                                }
                                            });
                                        }),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(md_id.clone()))
                                        .px(px(7.))
                                        .py(px(2.))
                                        .rounded(px(RADIUS_SM))
                                        .border_1()
                                        .cursor_pointer()
                                        .when(is_md, |d| {
                                            d.border_color(p.primary()).bg(p.primary_tint())
                                        })
                                        .when(!is_md, |d| {
                                            d.border_color(p.border_control())
                                                .bg(p.surface())
                                                .hover(move |s| s.bg(p.card()))
                                        })
                                        .focusable_ring(this.focus.get(md_id, cx), p)
                                        .child(
                                            ui.micro(ui.l.t("ui.payload_format_markdown"))
                                                .text_color(if is_md {
                                                    p.primary()
                                                } else {
                                                    p.text2()
                                                }),
                                        )
                                        .on_activate(cx, |this, _window, cx| {
                                            this.st.update(cx, |s, cx| {
                                                if s.context_export_format
                                                    != ContextFormat::Markdown
                                                {
                                                    s.context_export_format =
                                                        ContextFormat::Markdown;
                                                    cx.notify();
                                                }
                                            });
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(lines_id.clone()))
                                .px(px(7.))
                                .py(px(2.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .cursor_pointer()
                                .when(line_numbers, |d| {
                                    d.border_color(p.primary()).bg(p.primary_tint())
                                })
                                .when(!line_numbers, |d| {
                                    d.border_color(p.border_control())
                                        .bg(p.surface())
                                        .hover(move |s| s.bg(p.card()))
                                })
                                .focusable_ring(this.focus.get(lines_id, cx), p)
                                .child(
                                    ui.micro(ui.l.t("ui.payload_line_numbers")).text_color(
                                        if line_numbers { p.primary() } else { p.text2() },
                                    ),
                                )
                                .on_activate(cx, |this, _window, cx| {
                                    this.st.update(cx, |s, cx| {
                                        s.context_export_line_numbers =
                                            !s.context_export_line_numbers;
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(compress_id.clone()))
                                .px(px(7.))
                                .py(px(2.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .cursor_pointer()
                                .when(compress_code, |d| {
                                    d.border_color(p.primary()).bg(p.primary_tint())
                                })
                                .when(!compress_code, |d| {
                                    d.border_color(p.border_control())
                                        .bg(p.surface())
                                        .hover(move |s| s.bg(p.card()))
                                })
                                .focusable_ring(this.focus.get(compress_id, cx), p)
                                .child(ui.micro(ui.l.t("ui.payload_compress_code")).text_color(
                                    if compress_code {
                                        p.primary()
                                    } else {
                                        p.text2()
                                    },
                                ))
                                .on_activate(cx, |this, _window, cx| {
                                    let prompt = this.composer_text(cx);
                                    this.st.update(cx, |s, cx| {
                                        let next = !s.context_compress_code;
                                        s.set_context_compress_code(next, prompt, cx);
                                    });
                                }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(copy_id.clone()))
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(p.border_control())
                                .bg(p.surface())
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.card()))
                                .focusable_ring(this.focus.get(copy_id, cx), p)
                                .child(ui.micro(copy_label).text_color(p.text()))
                                .on_activate(cx, |this, _window, cx| {
                                    this.copy_packed_context(cx);
                                }),
                        ),
                ),
        )
        .child(render_parsed_code_preview(ui, id, &cached.preview, max_h))
        .into_any_element()
}

impl PromptLens {
    /// Aplica o limite personalizado de tokens digitado no popover de orçamento.
    pub fn apply_custom_token_budget_input(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self
            .inp
            .custom_token_budget
            .read(cx)
            .value()
            .trim()
            .to_string();
        let parsed = if raw.is_empty() {
            None
        } else {
            raw.parse::<usize>().ok().filter(|&n| n > 0)
        };
        let prompt = self.composer_text(cx);
        self.st.update(cx, |s, cx| {
            s.set_custom_token_budget(parsed, prompt, cx);
        });
        cx.notify();
    }
}

/// Barra de controles de tokenização, árvore de tokens e orçamento diretamente na faixa de contexto.
pub fn token_controls_strip(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    prefix: &'static str,
    has_payload: bool,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let encoding = s.token_encoding();
    let is_o200k = encoding == promptlens_core::tokens::TokenEncoding::O200kBase;
    let is_cl100k = encoding == promptlens_core::tokens::TokenEncoding::Cl100kBase;
    let show_tree = this.show_token_tree;
    let budget_open = this.show_budget_popover;
    let used = s.context_tokens();
    let budget = s.effective_context_budget();
    let at_budget = used > 0 && used >= budget;
    let has_custom_budget = s.custom_token_budget.is_some();

    let o200k_id = format!("{prefix}-enc-o200k");
    let cl100k_id = format!("{prefix}-enc-cl100k");
    let tree_id = format!("{prefix}-token-tree");
    let budget_id = format!("{prefix}-budget-pill");

    let o200k_tip = ui.l.t("ui.tokenizer_o200k_tip");
    let cl100k_tip = ui.l.t("ui.tokenizer_cl100k_tip");

    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .id(SharedString::from(o200k_id.clone()))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .when(is_o200k, |d| {
                            d.border_color(p.primary()).bg(p.primary_tint())
                        })
                        .when(!is_o200k, |d| {
                            d.border_color(p.border_control())
                                .bg(p.surface())
                                .hover(move |s| s.bg(p.hover()))
                        })
                        .focusable_ring(this.focus.get(o200k_id, cx), p)
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(o200k_tip.clone())
                                .build(window, cx)
                        })
                        .child(
                            ui.micro(ui.l.t("ui.tokenizer_o200k_label"))
                                .text_color(if is_o200k { p.primary() } else { p.text() }),
                        )
                        .child(ui.mono("o200k", TEXT_MICRO).text_color(if is_o200k {
                            p.primary()
                        } else {
                            p.muted()
                        }))
                        .on_activate(cx, |this, _window, cx| {
                            let prompt = this.composer_text(cx);
                            this.st.update(cx, |s, cx| {
                                s.set_token_encoding(
                                    promptlens_core::tokens::TokenEncoding::O200kBase,
                                    prompt,
                                    cx,
                                );
                            });
                        }),
                )
                .child(
                    div()
                        .id(SharedString::from(cl100k_id.clone()))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .when(is_cl100k, |d| {
                            d.border_color(p.primary()).bg(p.primary_tint())
                        })
                        .when(!is_cl100k, |d| {
                            d.border_color(p.border_control())
                                .bg(p.surface())
                                .hover(move |s| s.bg(p.hover()))
                        })
                        .focusable_ring(this.focus.get(cl100k_id, cx), p)
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(cl100k_tip.clone())
                                .build(window, cx)
                        })
                        .child(
                            ui.micro(ui.l.t("ui.tokenizer_cl100k_label"))
                                .text_color(if is_cl100k { p.primary() } else { p.text() }),
                        )
                        .child(ui.mono("cl100k", TEXT_MICRO).text_color(if is_cl100k {
                            p.primary()
                        } else {
                            p.muted()
                        }))
                        .on_activate(cx, |this, _window, cx| {
                            let prompt = this.composer_text(cx);
                            this.st.update(cx, |s, cx| {
                                s.set_token_encoding(
                                    promptlens_core::tokens::TokenEncoding::Cl100kBase,
                                    prompt,
                                    cx,
                                );
                            });
                        }),
                ),
        )
        .when(has_payload, |d| {
            d.child(
                div()
                    .id(SharedString::from(tree_id.clone()))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .cursor_pointer()
                    .when(show_tree, |d| {
                        d.border_color(p.primary()).bg(p.primary_tint())
                    })
                    .when(!show_tree, |d| {
                        d.border_color(p.border_control())
                            .bg(p.surface())
                            .hover(move |s| s.bg(p.hover()))
                    })
                    .focusable_ring(this.focus.get(tree_id, cx), p)
                    .child(
                        ui.micro(ui.l.t("ui.token_tree_toggle"))
                            .text_color(if show_tree { p.primary() } else { p.text() }),
                    )
                    .on_activate(cx, |this, _window, cx| {
                        this.show_token_tree = !this.show_token_tree;
                        cx.notify();
                    }),
            )
        })
        .child(
            div()
                .id(SharedString::from(budget_id.clone()))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(9999.))
                .border_1()
                .cursor_pointer()
                .when(budget_open || has_custom_budget, |d| {
                    d.border_color(p.primary()).bg(p.primary_tint())
                })
                .when(!budget_open && !has_custom_budget, |d| {
                    d.border_color(p.border_control())
                        .bg(if at_budget {
                            p.warning_tint()
                        } else {
                            p.surface()
                        })
                        .hover(move |s| s.bg(p.hover()))
                })
                .focusable_ring(this.focus.get(budget_id, cx), p)
                .child(
                    ui.mono(
                        format!("{} ▾", format_ctx_budget(ui.l, used, budget)),
                        TEXT_MICRO,
                    )
                    .text_color(if at_budget {
                        p.warning()
                    } else if budget_open || has_custom_budget {
                        p.primary()
                    } else {
                        p.text2()
                    }),
                )
                .on_activate(cx, |this, window, cx| {
                    this.show_budget_popover = !this.show_budget_popover;
                    if this.show_budget_popover {
                        let current = this
                            .st
                            .read(cx)
                            .custom_token_budget
                            .map(|n| n.to_string())
                            .unwrap_or_default();
                        this.inp
                            .custom_token_budget
                            .update(cx, |i, cx| i.set_value(current, window, cx));
                    }
                    cx.notify();
                }),
        )
        .into_any_element()
}

/// Painel inline de configuração do limite personalizado de tokens (presets + entrada numérica).
pub fn token_budget_popover_panel(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    prefix: &'static str,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let current = s.custom_token_budget;
    let reset_id = format!("{prefix}-budget-reset");
    let default_id = format!("{prefix}-budget-default");
    let apply_id = format!("{prefix}-budget-apply");
    let presets: [(&'static str, usize); 4] = [
        ("4k", 4_000),
        ("8k", 8_000),
        ("16k", 16_000),
        ("32k", 32_000),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(10.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.border_control())
        .bg(p.card())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.label(ui.l.t("ui.token_budget_title")))
                .child(
                    div()
                        .id(SharedString::from(reset_id.clone()))
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.hover()))
                        .focusable_ring(this.focus.get(reset_id, cx), p)
                        .child(
                            ui.micro(ui.l.t("ui.token_budget_reset"))
                                .text_color(p.muted()),
                        )
                        .on_activate(cx, |this, window, cx| {
                            let prompt = this.composer_text(cx);
                            this.inp
                                .custom_token_budget
                                .update(cx, |i, cx| i.set_value(String::new(), window, cx));
                            this.st
                                .update(cx, |s, cx| s.set_custom_token_budget(None, prompt, cx));
                            cx.notify();
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(
                    ui.pill(
                        SharedString::from(default_id.clone()),
                        ui.l.t("ui.token_budget_default"),
                        current.is_none(),
                        this.focus.get(default_id, cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        let prompt = this.composer_text(cx);
                        this.inp
                            .custom_token_budget
                            .update(cx, |i, cx| i.set_value(String::new(), window, cx));
                        this.st
                            .update(cx, |s, cx| s.set_custom_token_budget(None, prompt, cx));
                        cx.notify();
                    }),
                )
                .children(presets.into_iter().map(|(label, cap)| {
                    let chip_id = format!("{prefix}-budget-{label}");
                    ui.pill(
                        SharedString::from(chip_id.clone()),
                        label,
                        current == Some(cap),
                        this.focus.get(chip_id, cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        let prompt = this.composer_text(cx);
                        this.inp
                            .custom_token_budget
                            .update(cx, |i, cx| i.set_value(cap.to_string(), window, cx));
                        this.st
                            .update(cx, |s, cx| s.set_custom_token_budget(Some(cap), prompt, cx));
                        cx.notify();
                    })
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    ui.micro(ui.l.t("ui.token_budget_custom"))
                        .text_color(p.text2()),
                )
                .child(div().flex_1().font_family(ui.fonts.mono.clone()).child(
                    crate::app::framed_input_state(
                        ui,
                        ui.l.t("ui.token_budget_custom"),
                        &this.inp.custom_token_budget,
                        false,
                    ),
                ))
                .child(
                    ui.btn_secondary(
                        SharedString::from(apply_id.clone()),
                        ui.l.t("ui.apply"),
                        this.focus.get(apply_id, cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        this.apply_custom_token_budget_input(window, cx);
                    }),
                ),
        )
        .into_any_element()
}

/// Renderiza a árvore de tokens diretamente acima dos arquivos de contexto, sem depender da prévia
/// bruta do payload (`preview_context_payload`).
pub fn standalone_token_tree_panel(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    id: &'static str,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let cached = this.cached_packed_context_preview(s);
    if cached.xml.is_empty() {
        return None;
    }
    Some(render_token_tree_panel(
        this,
        ui,
        &cached.token_tree,
        id,
        cx,
    ))
}

fn filter_token_tree_node(
    node: &promptlens_core::context::TokenTreeNode,
    min_tokens: usize,
) -> Option<promptlens_core::context::TokenTreeNode> {
    if node.tokens < min_tokens {
        return None;
    }
    if !node.is_dir {
        return Some(node.clone());
    }
    let children = node
        .children
        .iter()
        .filter_map(|c| filter_token_tree_node(c, min_tokens))
        .collect();
    Some(promptlens_core::context::TokenTreeNode {
        name: node.name.clone(),
        path: node.path.clone(),
        is_dir: true,
        tokens: node.tokens,
        chars: node.chars,
        file_count: node.file_count,
        children,
    })
}

fn flatten_token_tree_rows<'a>(
    node: &'a promptlens_core::context::TokenTreeNode,
    depth: usize,
    collapsed: &std::collections::HashSet<String>,
    out: &mut Vec<(&'a promptlens_core::context::TokenTreeNode, usize)>,
) {
    for child in &node.children {
        out.push((child, depth));
        if child.is_dir && !collapsed.contains(&child.path) {
            flatten_token_tree_rows(child, depth + 1, collapsed, out);
        }
    }
}

fn render_token_tree_panel(
    this: &PromptLens,
    ui: &Ui,
    root: &promptlens_core::context::TokenTreeNode,
    id: &'static str,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let min_tokens = this.token_tree_min_tokens;
    let filtered = filter_token_tree_node(root, min_tokens);
    let mut rows = Vec::new();
    if let Some(ref tree) = filtered {
        flatten_token_tree_rows(tree, 0, &this.collapsed_token_dirs, &mut rows);
    }

    let thresholds: [(usize, String); 4] = [
        (0, ui.l.t("ui.token_tree_all").to_string()),
        (100, "≥100t".to_string()),
        (500, "≥500t".to_string()),
        (1000, "≥1kt".to_string()),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.surface())
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .child(
                    ui.mono(
                        format!(
                            "{} ({} tok)",
                            ui.l.t("ui.token_tree_toggle"),
                            format_compact_count(root.tokens)
                        ),
                        TEXT_MICRO,
                    )
                    .text_color(p.text2()),
                )
                .child(div().flex().items_center().gap(px(4.)).children(
                    thresholds.into_iter().map(|(val, label)| {
                        let active = min_tokens == val;
                        let chip_id = format!("{id}-tree-min-{val}");
                        div()
                            .id(SharedString::from(chip_id.clone()))
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .cursor_pointer()
                            .when(active, |d| d.border_color(p.primary()).bg(p.primary_tint()))
                            .when(!active, |d| {
                                d.border_color(p.border_control())
                                    .bg(p.card())
                                    .hover(move |s| s.bg(p.hover()))
                            })
                            .focusable_ring(this.focus.get(chip_id, cx), p)
                            .child(ui.micro(label).text_color(if active {
                                p.primary()
                            } else {
                                p.text2()
                            }))
                            .on_activate(cx, move |this, _window, cx| {
                                this.token_tree_min_tokens = val;
                                cx.notify();
                            })
                    }),
                )),
        )
        .when(rows.is_empty(), |d| {
            d.child(
                ui.body_sm(ui.l.t("ui.token_tree_empty"))
                    .text_color(p.muted()),
            )
        })
        .when(!rows.is_empty(), |d| {
            d.child(
                div()
                    .id(SharedString::from(format!("{id}-tree-list")))
                    .max_h(px(160.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(rows.into_iter().enumerate().map(|(idx, (node, depth))| {
                        let indent = (depth as f32) * 14.0;
                        let is_dir = node.is_dir;
                        let collapsed = is_dir && this.collapsed_token_dirs.contains(&node.path);
                        let glyph = if is_dir {
                            if collapsed { "▸ " } else { "▾ " }
                        } else {
                            "  "
                        };
                        let name = format!("{glyph}{}", node.name);
                        let tok = format!("{} tok", format_compact_count(node.tokens));
                        let path = node.path.clone();
                        let row_id = format!("{id}-tree-row-{idx}");
                        let row = div()
                            .id(SharedString::from(row_id))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .pl(px(indent))
                            .pr(px(4.))
                            .py(px(2.))
                            .rounded(px(RADIUS_SM))
                            .child(ui.mono(name, TEXT_MICRO).text_color(if is_dir {
                                p.text()
                            } else {
                                p.text2()
                            }))
                            .child(ui.mono(tok, TEXT_MICRO).text_color(p.muted()));
                        if is_dir {
                            let row_focus = this.focus.get(format!("{id}-tree-dir-{idx}"), cx);
                            row.cursor_pointer()
                                .hover(move |s| s.bg(p.hover()))
                                .focusable_ring(row_focus, p)
                                .on_activate(cx, move |this, _window, cx| {
                                    if !this.collapsed_token_dirs.remove(&path) {
                                        this.collapsed_token_dirs.insert(path.clone());
                                    }
                                    cx.notify();
                                })
                                .into_any_element()
                        } else {
                            row.into_any_element()
                        }
                    })),
            )
        })
        .into_any_element()
}
