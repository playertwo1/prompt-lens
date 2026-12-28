//! Aba **Modelos & Fallback** (T4) e modal **Adicionar Provedor de IA** (T13).

use crate::app::{ModalFocusTarget, PromptLens, framed_input, framed_input_state};
use crate::i18n::L;
use crate::state::{AppState, Conn, ProviderDraft, ProviderDraftSnapshot, next_models_revision};
use crate::theme::{RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::views::shared::{conn_label, editor_action_buttons};
use crate::widgets::{KeyboardControl as _, Ui, trap_modal_tab};
use gpui::{
    AnyElement, Context, FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Pixels, Point, Size, Styled, Window, div, prelude::*, px,
};
use gpui_component::input::Input;
use promptlens_core::cli_runner::{
    CliKind, CustomArgsError, DetectedCli, parse_custom_args_for_command,
};
use promptlens_core::fallback::FallbackOn;
use promptlens_core::presets::{
    DEFAULT_MAX_TOKENS, KeySource, MAX_MAX_TOKENS, MIN_MAX_TOKENS, Profile, ProviderKind,
    effective_base_url, effective_model, preset_or_custom,
};
use promptlens_core::providers::{ModelInfo, is_local_url};
use promptlens_core::storage::new_id;
use std::cell::RefCell;
use std::rc::Rc;

/// Provedores oferecidos no modal (ordem do Stitch + os que o núcleo já suporta).
pub const MODAL_PRESETS: [&str; 11] = [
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
    "custom-cli",
];

fn cli_rows() -> [(CliKind, &'static str, &'static str); 3] {
    [
        (CliKind::ClaudeCode, "Claude Code CLI", "ui.cli_desc_claude"),
        (CliKind::Codex, "Codex CLI", "ui.cli_desc_codex"),
        (CliKind::AgyCli, "Agy CLI", "ui.cli_desc_agy"),
    ]
}

fn detected(s: &AppState, kind: CliKind) -> Option<&DetectedCli> {
    s.clis.iter().find(|c| c.kind == kind)
}

fn cli_login_command(kind: CliKind) -> &'static str {
    match kind {
        CliKind::ClaudeCode => "claude login",
        CliKind::Codex => "codex login",
        CliKind::AgyCli => "agy login",
        CliKind::CustomCli => "",
    }
}

fn cli_profile(s: &AppState, kind: CliKind) -> Option<(usize, &Profile)> {
    s.profiles
        .iter()
        .enumerate()
        .find(|(_, p)| p.preset == kind.preset_id())
        .map(|(i, p)| (i + 1, p))
}

fn cli_verified(s: &AppState, profile: &Profile) -> bool {
    matches!(s.conn.get(&profile.id), Some(Conn::Ok(_)))
        || s.telemetry
            .stats(&profile.id)
            .is_some_and(|st| st.runs > st.failures)
}

fn cli_section(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let any_detected = !s.clis.is_empty();
    let mut cli_actions = vec![
        ui.btn_ghost(
            "detect-again",
            ui.l.t("ui.detect_again"),
            this.focus.get("detect-again", cx),
        )
        .on_activate(cx, |this, _window, cx| {
            this.st.update(cx, |s, cx| s.detect_clis(cx))
        })
        .into_any_element(),
    ];
    if any_detected {
        cli_actions.push(
            ui.btn_secondary(
                "add-all-clis",
                ui.l.t("ui.cli_add_all"),
                this.focus.get("add-all-clis", cx),
            )
            .on_activate(cx, |this, _window, cx| {
                this.st.update(cx, |s, cx| {
                    s.add_detected_clis(None, cx);
                })
            })
            .into_any_element(),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            ui.section_header(
                div()
                    .flex()
                    .flex_wrap()
                    .items_baseline()
                    .gap(px(10.))
                    .min_w_0()
                    .child(ui.headline_md(ui.l.t("ui.cli_section")))
                    .child(ui.micro(ui.l.t("ui.cli_detect_auto")).text_color(p.muted())),
                cli_actions,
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
                            let linked = cli_profile(s, kind);
                            let pos = linked.map(|(n, _)| n);
                            let conn = linked.and_then(|(_, prof)| s.conn.get(&prof.id));
                            let sign_in_needed = matches!(conn, Some(Conn::AuthRequired(_)));
                            let verified = linked.is_some_and(|(_, prof)| cli_verified(s, prof));
                            let status: AnyElement = match (found, pos, conn, verified) {
                                (None, _, _, _) => ui
                                    .status_badge(p.muted(), p.hover(), ui.l.t("ui.cli_missing"))
                                    .into_any_element(),
                                (Some(_), _, Some(Conn::AuthRequired(_)), _) => ui
                                    .status_badge(
                                        p.warning(),
                                        p.warning_tint(),
                                        ui.l.t("ui.cli_sign_in_required"),
                                    )
                                    .into_any_element(),
                                (Some(_), _, Some(Conn::Testing), _) => ui
                                    .status_badge(p.text2(), p.hover(), ui.l.t("ui.testing"))
                                    .into_any_element(),
                                (Some(_), Some(n), _, true) => ui
                                    .status_badge(
                                        p.success(),
                                        p.success_tint(),
                                        format!("{} · #{n}", ui.l.t("ui.cli_connected")),
                                    )
                                    .into_any_element(),
                                (Some(_), Some(n), _, false) => ui
                                    .status_badge(
                                        p.text2(),
                                        p.hover(),
                                        format!("{} · #{n}", ui.l.t("ui.cli_installed")),
                                    )
                                    .into_any_element(),
                                (Some(_), None, _, _) => ui
                                    .status_badge(p.text2(), p.hover(), ui.l.t("ui.cli_installed"))
                                    .into_any_element(),
                            };
                            let login_cmd = cli_login_command(kind);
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
                                        )
                                        .when(sign_in_needed && !login_cmd.is_empty(), |d| {
                                            d.child(
                                                ui.micro(ui.l.f(
                                                    "ui.cli_sign_in_cmd",
                                                    &[("cmd", login_cmd)],
                                                ))
                                                .text_color(p.warning()),
                                            )
                                        }),
                                )
                                .child(div().flex().items_center().gap(px(8.)).child(status).when(
                                    found.is_some() && pos.is_none(),
                                    |d| {
                                        d.child(
                                            ui.btn_secondary(
                                                ("add-cli", i),
                                                ui.l.t("ui.cli_add_chain"),
                                                this.focus.get(format!("add-cli:{i}"), cx),
                                            )
                                            .on_activate(cx, move |this, _window, cx| {
                                                this.st.update(cx, |s, cx| {
                                                    s.add_detected_clis(Some(kind), cx);
                                                })
                                            }),
                                        )
                                    },
                                ))
                        }),
                ),
        )
}

/// Limite de linhas renderizadas por frame no seletor inline de modelos.
pub const MODEL_PICKER_MAX_VISIBLE: usize = 50;

/// Próximo limite de linhas visíveis ao acionar "Mostrar mais" no catálogo da conta.
pub fn next_account_catalog_limit(current: usize) -> usize {
    current
        .max(MODEL_PICKER_MAX_VISIBLE)
        .saturating_add(MODEL_PICKER_MAX_VISIBLE)
}

/// Atualiza a conta selecionada em Modelos; quando a conta muda (ou é fechada),
/// reinicia o limite de paginação para `MODEL_PICKER_MAX_VISIBLE` e retorna `true`.
pub fn apply_models_account_selection(
    current: &mut Option<String>,
    visible_limit: &mut usize,
    next: Option<String>,
) -> bool {
    if *current == next {
        return false;
    }
    *current = next;
    *visible_limit = MODEL_PICKER_MAX_VISIBLE;
    true
}

/// Resultado filtrado e ranqueado do seletor inline de modelos.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedModels<'a> {
    pub visible: Vec<&'a ModelInfo>,
    pub matched_count: usize,
    pub total_count: usize,
    pub remaining_count: usize,
}

/// Snapshot owned e reutilizável do seletor inline de modelos entre frames do modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedRankedModels {
    pub visible: Vec<ModelInfo>,
    pub matched_count: usize,
    pub total_count: usize,
    pub remaining_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ModelPickerQueryKey {
    query: String,
    active_model: String,
    preset_default: String,
    max_visible: usize,
}

/// Entrada de cache de ranqueamento e strings pré-normalizadas para o seletor de modelos.
#[derive(Debug)]
pub struct ModelPickerCacheEntry {
    models_revision: u64,
    models_len: usize,
    lowered: Vec<(String, String)>,
    last_key: Option<ModelPickerQueryKey>,
    last_result: Option<Rc<CachedRankedModels>>,
}

/// Cache lazy por instância de `PromptLens` para o seletor de modelos do modal de provedor.
pub type ModelPickerCache = RefCell<Option<ModelPickerCacheEntry>>;

/// Filtra e ranqueia `models` reutilizando strings normalizadas por `models_revision` e o
/// snapshot `Rc<CachedRankedModels>` quando a chave de busca, contexto e limite não mudam.
pub fn cached_ranked_models_with_limit_in(
    cache: &ModelPickerCache,
    models_revision: u64,
    models: &[ModelInfo],
    query: &str,
    active_model: &str,
    preset_default: &str,
    max_visible: usize,
) -> Rc<CachedRankedModels> {
    let mut slot = cache.borrow_mut();
    let entry = match slot.as_mut() {
        Some(existing)
            if existing.models_revision == models_revision
                && existing.models_len == models.len() =>
        {
            existing
        }
        _ => {
            let lowered = models
                .iter()
                .map(|m| (m.id.to_lowercase(), m.name.to_lowercase()))
                .collect();
            *slot = Some(ModelPickerCacheEntry {
                models_revision,
                models_len: models.len(),
                lowered,
                last_key: None,
                last_result: None,
            });
            slot.as_mut().expect("model picker cache initialized")
        }
    };

    if let (Some(last_key), Some(last_result)) = (&entry.last_key, &entry.last_result)
        && last_key.query == query
        && last_key.active_model == active_model
        && last_key.preset_default == preset_default
        && last_key.max_visible == max_visible
    {
        return Rc::clone(last_result);
    }

    let total_count = models.len();
    let q = query.trim().to_lowercase();
    let active = active_model.trim();
    let default_id = preset_default.trim();

    let mut ranked: Vec<(u8, &str, &ModelInfo)> = models
        .iter()
        .zip(entry.lowered.iter())
        .filter_map(|(m, (id_lower, name_lower))| {
            if !q.is_empty() && !id_lower.contains(&q) && !name_lower.contains(&q) {
                return None;
            }
            let tier = if !active.is_empty() && m.id == active {
                0
            } else if !default_id.is_empty() && m.id == default_id {
                1
            } else if !q.is_empty() && (id_lower.starts_with(&q) || name_lower.starts_with(&q)) {
                2
            } else {
                3
            };
            Some((tier, id_lower.as_str(), m))
        })
        .collect();

    let matched_count = ranked.len();
    let cmp_key = |a: &(u8, &str, &ModelInfo), b: &(u8, &str, &ModelInfo)| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(b.1))
            .then_with(|| a.2.id.cmp(&b.2.id))
    };
    if max_visible == 0 {
        ranked.clear();
    } else if ranked.len() > max_visible {
        ranked.select_nth_unstable_by(max_visible, cmp_key);
        ranked.truncate(max_visible);
    }
    ranked.sort_by(cmp_key);

    let visible: Vec<ModelInfo> = ranked.into_iter().map(|(_, _, m)| m.clone()).collect();
    let remaining_count = matched_count.saturating_sub(visible.len());
    let result = Rc::new(CachedRankedModels {
        visible,
        matched_count,
        total_count,
        remaining_count,
    });
    entry.last_key = Some(ModelPickerQueryKey {
        query: query.to_string(),
        active_model: active_model.to_string(),
        preset_default: preset_default.to_string(),
        max_visible,
    });
    entry.last_result = Some(Rc::clone(&result));
    result
}

/// Filtra e ranqueia `models` reutilizando strings normalizadas por `models_revision` e o
/// snapshot `Rc<CachedRankedModels>` quando a chave de busca e contexto não muda.
pub fn cached_ranked_models_in(
    cache: &ModelPickerCache,
    models_revision: u64,
    models: &[ModelInfo],
    query: &str,
    active_model: &str,
    preset_default: &str,
) -> Rc<CachedRankedModels> {
    cached_ranked_models_with_limit_in(
        cache,
        models_revision,
        models,
        query,
        active_model,
        preset_default,
        MODEL_PICKER_MAX_VISIBLE,
    )
}

/// Filtra `models` por substring case-insensitive em `id` ou `name` e ranqueia colocando:
/// 1) modelo ativo (`active_model`),
/// 2) padrão do preset (`preset_default`),
/// 3) correspondências por prefixo (quando há busca),
/// 4) correspondências por substring em ordem alfabética.
///
/// Limita as linhas visíveis a `max_visible` para manter a UI leve e permitir paginação incremental.
#[cfg(test)]
pub fn filter_and_rank_models_with_limit<'a>(
    models: &'a [ModelInfo],
    query: &str,
    active_model: &str,
    preset_default: &str,
    max_visible: usize,
) -> RankedModels<'a> {
    let total_count = models.len();
    let q = query.trim().to_lowercase();
    let active = active_model.trim();
    let default_id = preset_default.trim();

    let mut ranked: Vec<(u8, String, &'a ModelInfo)> = models
        .iter()
        .filter_map(|m| {
            let id_lower = m.id.to_lowercase();
            let name_lower = m.name.to_lowercase();
            if !q.is_empty() && !id_lower.contains(&q) && !name_lower.contains(&q) {
                return None;
            }
            let tier = if !active.is_empty() && m.id == active {
                0
            } else if !default_id.is_empty() && m.id == default_id {
                1
            } else if !q.is_empty() && (id_lower.starts_with(&q) || name_lower.starts_with(&q)) {
                2
            } else {
                3
            };
            Some((tier, id_lower, m))
        })
        .collect();

    let matched_count = ranked.len();
    let cmp_key = |a: &(u8, String, &ModelInfo), b: &(u8, String, &ModelInfo)| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.id.cmp(&b.2.id))
    };
    if max_visible == 0 {
        ranked.clear();
    } else if ranked.len() > max_visible {
        ranked.select_nth_unstable_by(max_visible, cmp_key);
        ranked.truncate(max_visible);
    }
    ranked.sort_by(cmp_key);

    let visible: Vec<&'a ModelInfo> = ranked.into_iter().map(|(_, _, m)| m).collect();
    let remaining_count = matched_count.saturating_sub(visible.len());
    RankedModels {
        visible,
        matched_count,
        total_count,
        remaining_count,
    }
}

/// Filtra `models` e limita as linhas visíveis a `MODEL_PICKER_MAX_VISIBLE`.
#[cfg(test)]
pub fn filter_and_rank_models<'a>(
    models: &'a [ModelInfo],
    query: &str,
    active_model: &str,
    preset_default: &str,
) -> RankedModels<'a> {
    filter_and_rank_models_with_limit(
        models,
        query,
        active_model,
        preset_default,
        MODEL_PICKER_MAX_VISIBLE,
    )
}

/// Move o índice destacado no seletor inline de modelos com wrap-around.
pub fn step_model_highlight(current: usize, len: usize, down: bool) -> usize {
    if len == 0 {
        return 0;
    }
    let idx = current.min(len - 1);
    if down {
        (idx + 1) % len
    } else {
        (idx + len - 1) % len
    }
}

/// Nomes que a CLI aceita (chips): os apelidos e os IDs confirmados pela própria CLI para as
/// versões atuais. Não confirmam acesso: isso depende da conta conectada.
/// O Codex não tem apelidos conhecidos; o ID vai em "Outro…" (Editar).
fn suggested_models(preset: &str) -> &'static [&'static str] {
    match preset {
        "claude-code" => &[
            "haiku",
            "sonnet",
            "opus",
            "claude-sonnet-5-6",
            "claude-opus-5-6",
        ],
        "agy-cli" | "gemini-cli" => &[
            "gemini-4-neon",
            "gemini-4-carbon",
            "gemini-helium",
            "gemini-4-hydrogen",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
        ],
        _ => &[],
    }
}

/// O que a tela pode afirmar sobre um modelo escrito em um perfil de API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelStatus<'a> {
    /// Veio no catálogo da conta; traz a data e hora da consulta.
    Confirmed(&'a str),
    /// Sem catálogo consultado.
    Suggested,
    /// Estava escolhido e não veio no catálogo consultado nessa data e hora.
    Unavailable(&'a str),
}

/// Verifica sem alocações se `listed_id` corresponde ao modelo escolhido (`wanted_model`),
/// removendo prefixo opcional `models/` e aceitando sufixo `:latest` (Ollama).
pub fn model_matches_id(wanted_model: &str, listed_id: &str) -> bool {
    let wanted = wanted_model.trim();
    let wanted = wanted.strip_prefix("models/").unwrap_or(wanted);
    listed_id == wanted || listed_id.strip_suffix(":latest") == Some(wanted)
}

/// Classifica `model` sem nunca trocá-lo.
pub fn model_status<'a>(
    model: &str,
    catalog: Option<&'a (Vec<ModelInfo>, String)>,
) -> ModelStatus<'a> {
    let Some((models, at)) = catalog else {
        return ModelStatus::Suggested;
    };
    if models.iter().any(|m| model_matches_id(model, &m.id)) {
        ModelStatus::Confirmed(at)
    } else {
        ModelStatus::Unavailable(at)
    }
}

fn model_status_text(l: L, status: ModelStatus<'_>) -> String {
    match status {
        ModelStatus::Confirmed(at) => l.f("ui.model_confirmed", &[("at", at)]),
        ModelStatus::Suggested => l.t("ui.model_suggested").to_string(),
        ModelStatus::Unavailable(at) => l.f("ui.model_unavailable", &[("at", at)]),
    }
}

fn model_status_line(ui: &Ui, status: ModelStatus<'_>) -> gpui::Div {
    let color = match status {
        ModelStatus::Confirmed(_) => ui.p.success(),
        ModelStatus::Suggested => ui.p.muted(),
        ModelStatus::Unavailable(_) => ui.p.warning(),
    };
    ui.micro(model_status_text(ui.l, status)).text_color(color)
}

/// Claude Code (`--effort`), Codex (`model_reasoning_effort`) e Agy CLI (`--effort`) aceitam esforço.
fn supports_effort(preset: &str) -> bool {
    matches!(preset, "claude-code" | "codex" | "agy-cli")
}

/// Chips de Modelo + pílulas de Esforço de um perfil CLI; cada clique salva na hora.
fn model_controls(
    this: &PromptLens,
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
            this.focus.get(format!("mchip:{}:default", profile.id), cx),
        )
        .on_activate(cx, move |this, _window, cx| {
            let id = id_default.clone();
            this.st
                .update(cx, |s, cx| s.set_profile_model(&id, String::new(), cx));
        }),
    );
    for (j, model) in suggestions.iter().enumerate() {
        let id = profile.id.clone();
        let value = (*model).to_string();
        models = models.child(
            ui.pill(
                ("mchip", index * 16 + j + 1),
                *model,
                current == *model,
                this.focus.get(format!("mchip:{}:{j}", profile.id), cx),
            )
            .on_activate(cx, move |this, _window, cx| {
                let (id, value) = (id.clone(), value.clone());
                this.st
                    .update(cx, |s, cx| s.set_profile_model(&id, value, cx));
            }),
        );
    }
    if custom_active {
        let edit_active = edit_profile.clone();
        models = models.child(
            ui.pill(
                ("mchip", index * 16 + 14),
                current.clone(),
                true,
                this.focus.get(format!("mchip:{}:active", profile.id), cx),
            )
            .on_activate(cx, move |this, window, cx| {
                this.open_provider_modal(Some(edit_active.clone()), window, cx)
            }),
        );
    }
    models = models.child(
        ui.pill(
            ("mchip", index * 16 + 15),
            ui.l.t("ui.model_custom"),
            false,
            this.focus.get(format!("mchip:{}:custom", profile.id), cx),
        )
        .on_activate(cx, move |this, window, cx| {
            this.open_provider_modal(Some(edit_profile.clone()), window, cx)
        }),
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
                ui.pill(
                    ("eff", index * 8 + j),
                    ui.l.t(key),
                    active,
                    this.focus.get(format!("eff:{}:{j}", profile.id), cx),
                )
                .on_activate(cx, move |this, _window, cx| {
                    let id = id.clone();
                    this.st.update(cx, |s, cx| {
                        s.set_profile_effort(&id, value.map(str::to_string), cx)
                    });
                }),
            );
        }
        col = col.child(efforts);
        col = col.child(ui.micro(ui.l.t("ui.cli_model_note")).text_color(p.muted()));
    }
    col.into_any_element()
}

fn key_text(l: L, profile: &Profile, source: Option<KeySource>) -> String {
    match (profile.provider, source) {
        (ProviderKind::Cli, _) if profile.preset == "custom-cli" => {
            l.t("ui.custom_cli").to_string()
        }
        (ProviderKind::Cli, _) => l.t("ui.subscription").to_string(),
        (_, Some(KeySource::Secret)) => l.t("ui.key_ok").to_string(),
        (_, Some(KeySource::Env)) => l.t("ui.key_env").to_string(),
        (_, Some(KeySource::NotNeeded)) => l.t("ui.key_local").to_string(),
        _ => l.t("ui.key_none").to_string(),
    }
}

fn chain_row_detail(l: L, profile: &Profile, source: Option<KeySource>) -> String {
    let key = key_text(l, profile, source);
    if profile.provider == ProviderKind::Cli {
        if profile.preset == "custom-cli" {
            let cmd = profile.command.trim();
            if cmd.is_empty() {
                key
            } else {
                format!("{key} · {cmd}")
            }
        } else {
            key
        }
    } else {
        let model = effective_model(profile);
        let model_text = if model.is_empty() {
            "—".to_string()
        } else {
            model
        };
        let url = effective_base_url(profile);
        if url.is_empty() {
            format!("{model_text} · {key}")
        } else {
            format!(
                "{model_text} · {key} · {}",
                url.trim_start_matches("https://")
            )
        }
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
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.headline_md(ui.l.t("ui.chain_title")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(ui.label(ui.l.t("ui.auto_fallback")))
                        .child(
                            ui.toggle(
                                "toggle-fallback",
                                ui.l.t("ui.auto_fallback"),
                                s.settings.fallback_enabled,
                                this.focus.get("toggle-fallback", cx),
                            )
                            .on_activate(cx, |this, _window, cx| {
                                let on = !this.st.read(cx).settings.fallback_enabled;
                                this.st.update(cx, |s, cx| s.set_fallback_enabled(on, cx));
                            }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(ui.micro(ui.l.t("models.fallback_on")).text_color(p.muted()))
                .child(
                    ui.pill(
                        "fb-transient",
                        ui.l.t("models.fallback_transient"),
                        s.settings.fallback_on == FallbackOn::Transient,
                        this.focus.get("fb-transient", cx),
                    )
                    .on_activate(cx, |this, _window, cx| {
                        this.st
                            .update(cx, |s, cx| s.set_fallback_on(FallbackOn::Transient, cx))
                    }),
                )
                .child(
                    ui.pill(
                        "fb-any",
                        ui.l.t("models.fallback_any"),
                        s.settings.fallback_on == FallbackOn::Any,
                        this.focus.get("fb-any", cx),
                    )
                    .on_activate(cx, |this, _window, cx| {
                        this.st
                            .update(cx, |s, cx| s.set_fallback_on(FallbackOn::Any, cx))
                    }),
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
                    let detail = chain_row_detail(ui.l, profile, source);
                    let api_model = (profile.provider != ProviderKind::Cli)
                        .then(|| effective_model(profile))
                        .filter(|m| !m.is_empty());
                    let status = api_model.map(|model| {
                        model_status(
                            &model,
                            s.catalog(&profile.id, &profile.preset, &profile.base_url),
                        )
                    });
                    let latency = s
                        .average_ms(&profile.id)
                        .map(|ms| ui.l.f("models.latency", &[("ms", &ms.to_string())]));
                    let can_up = i > 0;
                    let can_down = i + 1 < count;
                    let conn = s.conn.get(&profile.id);
                    let testing = matches!(conn, Some(Conn::Testing));
                    let long_conn_error =
                        matches!(conn, Some(Conn::Failed(_) | Conn::AuthRequired(_)));
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .px(px(14.))
                        .py(px(10.))
                        .when(i > 0, |d| d.border_t_1().border_color(p.border()))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_1()
                                        .min_w(px(180.))
                                        .items_center()
                                        .gap(px(10.))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_none()
                                                .flex_col()
                                                .gap(px(2.))
                                                .child(
                                                    ui.icon_btn(
                                                        ("up", i),
                                                        "▲",
                                                        ui.l.t("ui.move_up"),
                                                        can_up,
                                                        this.focus.get(format!("prof-up:{id}"), cx),
                                                    )
                                                    .when(can_up, |d| {
                                                        d.on_activate(
                                                            cx,
                                                            move |this, _window, cx| {
                                                                this.st.update(cx, |s, cx| {
                                                                    s.move_profile(i, -1, cx)
                                                                })
                                                            },
                                                        )
                                                    }),
                                                )
                                                .child(
                                                    ui.icon_btn(
                                                        ("down", i),
                                                        "▼",
                                                        ui.l.t("ui.move_down"),
                                                        can_down,
                                                        this.focus
                                                            .get(format!("prof-down:{id}"), cx),
                                                    )
                                                    .when(can_down, |d| {
                                                        d.on_activate(
                                                            cx,
                                                            move |this, _window, cx| {
                                                                this.st.update(cx, |s, cx| {
                                                                    s.move_profile(i, 1, cx)
                                                                })
                                                            },
                                                        )
                                                    }),
                                                ),
                                        )
                                        .child(
                                            ui.mono(format!("#{}", i + 1), TEXT_SMALL)
                                                .flex_none()
                                                .text_color(p.primary()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    ui.title_md(profile.label.clone())
                                                        .text_color(if profile.enabled {
                                                            p.text()
                                                        } else {
                                                            p.muted()
                                                        })
                                                        .min_w_0()
                                                        .truncate(),
                                                )
                                                .child(
                                                    ui.mono(detail, TEXT_MICRO)
                                                        .text_color(p.muted())
                                                        .min_w_0()
                                                        .truncate(),
                                                )
                                                .children(
                                                    status.map(|st| model_status_line(ui, st)),
                                                )
                                                .children(
                                                    latency
                                                        .map(|t| ui.micro(t).text_color(p.muted())),
                                                )
                                                .when(
                                                    profile.provider == ProviderKind::Cli
                                                        && supports_effort(&profile.preset),
                                                    |d| {
                                                        d.child(model_controls(
                                                            this, ui, i, profile, cx,
                                                        ))
                                                    },
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .flex_none()
                                        .items_center()
                                        .justify_end()
                                        .gap(px(8.))
                                        .when(!long_conn_error, |d| {
                                            d.children(conn_label(("conn-status", i), ui, conn))
                                        })
                                        .child(
                                            ui.btn_secondary_state(
                                                ("test", i),
                                                ui.l.t("ui.test"),
                                                !testing,
                                                this.focus.get(format!("prof-test:{id}"), cx),
                                            )
                                            .flex_none()
                                            .when(
                                                !testing,
                                                |d| {
                                                    d.on_activate(cx, move |this, _window, cx| {
                                                        let profile = test_profile.clone();
                                                        let _ = &id_test;
                                                        this.st.update(cx, |s, cx| {
                                                            s.test_profile(
                                                                profile, None, false, true, cx,
                                                            )
                                                        });
                                                    })
                                                },
                                            ),
                                        )
                                        .child(
                                            ui.btn_ghost(
                                                ("edit", i),
                                                ui.l.t("ui.edit"),
                                                this.focus.get(format!("prof-edit:{id}"), cx),
                                            )
                                            .flex_none()
                                            .on_activate(cx, move |this, window, cx| {
                                                this.open_provider_modal(
                                                    Some(edit_profile.clone()),
                                                    window,
                                                    cx,
                                                )
                                            }),
                                        )
                                        .child(
                                            ui.btn_confirm(
                                                ("remove", i),
                                                ui.l.t("ui.remove"),
                                                this.is_armed(&format!("remove:{id_remove}")),
                                                this.focus.get(format!("prof-remove:{id}"), cx),
                                            )
                                            .flex_none()
                                            .on_activate(cx, move |this, _window, cx| {
                                                let id = id_remove.clone();
                                                if this.confirm_click(&format!("remove:{id}"), cx) {
                                                    this.st.update(cx, |s, cx| {
                                                        s.remove_profile(&id, cx)
                                                    });
                                                }
                                            }),
                                        )
                                        .child(
                                            ui.toggle(
                                                ("enable", i),
                                                profile.label.clone(),
                                                profile.enabled,
                                                this.focus.get(format!("prof-enable:{id}"), cx),
                                            )
                                            .flex_none()
                                            .on_activate(cx, move |this, _window, cx| {
                                                let id = id_toggle.clone();
                                                this.st
                                                    .update(cx, |s, cx| s.toggle_profile(&id, cx));
                                            }),
                                        ),
                                ),
                        )
                        .when(long_conn_error, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .w_full()
                                    .min_w_0()
                                    .pl(px(34.))
                                    .children(conn_label(("conn-status", i), ui, conn)),
                            )
                        })
                }))
                .child(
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
                        .focusable_ring(this.focus.get("add-provider", cx), p)
                        .child(ui.label("+").text_color(p.primary()))
                        .child(
                            ui.label(ui.l.t("ui.add_provider_row"))
                                .text_color(p.text2()),
                        )
                        .on_activate(cx, |this, window, cx| {
                            this.open_provider_modal(None, window, cx)
                        }),
                ),
        )
}

mod account;

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    account::render(this, ui, s, width, cx)
}

// ------------------------------------------------------------------------------------------
// Modal "Adicionar Provedor de IA" (T13)
// ------------------------------------------------------------------------------------------

fn show_base_url(kind: ProviderKind) -> bool {
    kind != ProviderKind::Cli
}

fn show_api_key(preset_id: &str, kind: ProviderKind) -> bool {
    kind != ProviderKind::Cli && !matches!(preset_id, "ollama" | "lmstudio")
}

fn show_model_field(preset_id: &str) -> bool {
    preset_id != "custom-cli"
}

fn is_subscription_cli(preset_id: &str) -> bool {
    matches!(preset_id, "claude-code" | "codex" | "agy-cli")
}

fn show_preset_chips(editing: Option<&str>, preset_id: &str) -> bool {
    editing.is_none() || !is_subscription_cli(preset_id)
}

fn resolved_profile_label(input: &str, preset_id: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        preset_or_custom(preset_id).label.to_string()
    } else {
        trimmed.to_string()
    }
}

fn label_for_preset_switch(
    current_label: &str,
    previous_preset: &str,
    next_preset: &str,
) -> Option<String> {
    let trimmed = current_label.trim();
    let prev_default = preset_or_custom(previous_preset).label;
    if trimmed.is_empty() || trimmed == prev_default {
        Some(preset_or_custom(next_preset).label.to_string())
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PresetSwitchReset {
    label: Option<String>,
    model: String,
    url: String,
    key: String,
    key_masked: bool,
    command: String,
    custom_args: String,
}

fn preset_switch_reset(
    previous_preset: &str,
    next_preset: &str,
    current_label: &str,
) -> Option<PresetSwitchReset> {
    if previous_preset == next_preset {
        return None;
    }
    let preset = preset_or_custom(next_preset);
    // Servidores locais já vêm com a URL padrão visível e editável.
    let url = if matches!(next_preset, "ollama" | "lmstudio") {
        preset.base_url.to_string()
    } else {
        String::new()
    };
    Some(PresetSwitchReset {
        label: label_for_preset_switch(current_label, previous_preset, next_preset),
        model: preset.model.to_string(),
        url,
        key: String::new(),
        key_masked: true,
        command: String::new(),
        custom_args: String::new(),
    })
}

fn draft_uses_saved_secret(draft: &ProviderDraft, source: Option<KeySource>) -> bool {
    draft.keeps_original_preset() && source == Some(KeySource::Secret)
}

/// Mapeia erro de parsing de argumentos extras para a chave i18n da UI.
fn custom_args_error_key(err: &CustomArgsError) -> &'static str {
    match err {
        CustomArgsError::UnclosedQuote => "ui.custom_args_unclosed_quote",
        CustomArgsError::ControlChar => "ui.custom_args_control_char",
        CustomArgsError::UnsafeCmdShimArg(_) => "ui.custom_args_unsafe_cmd_shim",
    }
}

/// Erros de validação por campo do modal de provedor como chaves i18n:
/// `(URL base, chave de API, modelo, comando, argumentos extras)`.
type ProviderFieldErrors = (
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
);

/// Campos obrigatórios/inválidos como chaves i18n:
/// `(URL base, chave de API, modelo, comando, argumentos extras)`.
#[expect(
    clippy::too_many_arguments,
    reason = "pure validation helper keeps all provider modal checks in one place"
)]
fn validate_provider_fields(
    preset_id: &str,
    kind: ProviderKind,
    url: &str,
    api_key: &str,
    has_saved_secret: bool,
    has_active_env_key: bool,
    model: &str,
    cmd: &str,
    custom_args: &str,
) -> ProviderFieldErrors {
    let api = kind != ProviderKind::Cli;
    let trimmed_url = url.trim();
    let effective_url = if trimmed_url.is_empty() {
        preset_or_custom(preset_id).base_url
    } else {
        trimmed_url
    };
    let local_openai = kind == ProviderKind::OpenAi && is_local_url(effective_url);
    let key_missing = show_api_key(preset_id, kind)
        && !local_openai
        && api_key.trim().is_empty()
        && !has_saved_secret
        && !has_active_env_key;
    let args_error = (preset_id == "custom-cli")
        .then(|| {
            parse_custom_args_for_command(cmd, custom_args)
                .err()
                .map(|e| custom_args_error_key(&e))
        })
        .flatten();
    (
        (preset_id == "custom" && trimmed_url.is_empty()).then_some("ui.base_url_required"),
        key_missing.then_some("ui.api_key_required"),
        (api && model.trim().is_empty()).then_some("ui.model_required"),
        (preset_id == "custom-cli" && cmd.trim().is_empty()).then_some("ui.command_required"),
        args_error,
    )
}

const MAX_TOKENS_PRESETS: [u32; 4] = [2048, 8000, 16000, 32000];

fn show_max_tokens(kind: ProviderKind) -> bool {
    kind != ProviderKind::Cli
}

pub(crate) fn parse_max_tokens(raw: &str) -> Result<u32, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_MAX_TOKENS);
    }
    trimmed
        .parse::<u64>()
        .map(|v| v.clamp(MIN_MAX_TOKENS as u64, MAX_MAX_TOKENS as u64) as u32)
        .map_err(|_| "ui.max_tokens_invalid")
}

fn validate_max_tokens(kind: ProviderKind, raw: &str) -> Result<Option<u32>, &'static str> {
    if !show_max_tokens(kind) {
        return Ok(None);
    }
    parse_max_tokens(raw).map(Some)
}

fn resolve_profile_max_tokens(kind: ProviderKind, raw: &str, existing: u32) -> u32 {
    if !show_max_tokens(kind) {
        return existing;
    }
    parse_max_tokens(raw)
        .unwrap_or(existing)
        .clamp(MIN_MAX_TOKENS, MAX_MAX_TOKENS)
}

impl PromptLens {
    /// Abre o modal (novo ou edição) e preenche os campos.
    pub fn open_provider_modal(
        &mut self,
        editing: Option<Profile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_provider_modal_focused(editing, ModalFocusTarget::Default, window, cx);
    }

    /// Abre o modal (novo ou edição) focando o campo solicitado (`ApiKey`, `MaxTokens` ou padrão).
    pub fn open_provider_modal_focused(
        &mut self,
        editing: Option<Profile>,
        focus: ModalFocusTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (preset, label, model, url, cmd, custom_args, max_tokens, effort) = match &editing {
            Some(p) => (
                p.preset.clone(),
                p.label.clone(),
                p.model.clone(),
                p.base_url.clone(),
                p.command.clone(),
                p.custom_args.clone(),
                p.max_tokens
                    .clamp(MIN_MAX_TOKENS, MAX_MAX_TOKENS)
                    .to_string(),
                p.effort.clone(),
            ),
            None => {
                let preset = preset_or_custom("anthropic");
                (
                    "anthropic".to_string(),
                    preset.label.to_string(),
                    preset.model.to_string(),
                    String::new(),
                    String::new(),
                    String::new(),
                    DEFAULT_MAX_TOKENS.to_string(),
                    None,
                )
            }
        };
        let initial = ProviderDraftSnapshot {
            preset: preset.clone(),
            label: label.clone(),
            model: model.clone(),
            base_url: url.clone(),
            command: cmd.clone(),
            custom_args: custom_args.clone(),
            max_tokens: max_tokens.clone(),
            effort: effort.clone(),
        };
        let kind = preset_or_custom(&preset).provider;
        let preset_id = preset.clone();
        let effective_url = if url.trim().is_empty() {
            preset_or_custom(&preset).base_url.to_string()
        } else {
            url.clone()
        };
        let target_is_local = is_local_url(&effective_url);
        self.st.update(cx, |s, cx| {
            s.cancel_draft_test();
            let cached = if kind != ProviderKind::Cli && (s.prefs.online_models || target_is_local)
            {
                let editing_id = editing.as_ref().map(|p| p.id.as_str());
                s.open_draft_catalog(editing_id, &preset, &url)
            } else {
                Vec::new()
            };
            s.draft = Some(ProviderDraft {
                editing: editing.as_ref().map(|p| p.id.clone()),
                original_preset: editing.as_ref().map(|p| p.preset.clone()),
                preset,
                effort,
                conn: None,
                models: cached,
                models_revision: next_models_revision(),
                model_highlight: 0,
                url_error: None,
                key_error: None,
                model_error: None,
                command_error: None,
                args_error: None,
                max_tokens_error: None,
                initial,
            });
            cx.notify();
        });
        self.inp
            .prov_label
            .update(cx, |i, cx| i.set_value(label, window, cx));
        self.inp.prov_key.update(cx, |i, cx| {
            i.set_value(String::new(), window, cx);
            i.set_masked(true, window, cx);
        });
        self.inp
            .prov_model
            .update(cx, |i, cx| i.set_value(model, window, cx));
        self.inp
            .prov_model_search
            .update(cx, |i, cx| i.set_value(String::new(), window, cx));
        self.inp
            .prov_url
            .update(cx, |i, cx| i.set_value(url, window, cx));
        self.inp
            .prov_cmd
            .update(cx, |i, cx| i.set_value(cmd, window, cx));
        self.inp
            .prov_args
            .update(cx, |i, cx| i.set_value(custom_args, window, cx));
        self.inp
            .prov_max_tokens
            .update(cx, |i, cx| i.set_value(max_tokens, window, cx));
        self.pop = None;
        self.modal_model_scroll.set_offset(Point::default());
        self.modal_model_scroll.scroll_to_item(0);
        match focus {
            ModalFocusTarget::MaxTokens if show_max_tokens(kind) => {
                self.inp
                    .prov_max_tokens
                    .update(cx, |i, cx| i.focus(window, cx));
            }
            ModalFocusTarget::ApiKey
                if kind != ProviderKind::Cli && show_api_key(&preset_id, kind) =>
            {
                self.inp.prov_key.update(cx, |i, cx| i.focus(window, cx));
            }
            _ if preset_id == "custom-cli" => {
                self.inp.prov_cmd.update(cx, |i, cx| i.focus(window, cx));
            }
            _ if kind == ProviderKind::Cli => {
                self.inp.prov_model.update(cx, |i, cx| i.focus(window, cx));
            }
            _ if show_api_key(&preset_id, kind) => {
                self.inp.prov_key.update(cx, |i, cx| i.focus(window, cx));
            }
            _ => {
                self.inp.prov_url.update(cx, |i, cx| i.focus(window, cx));
            }
        }
        cx.notify();
    }

    pub fn close_provider_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.confirm_discard_if_dirty(
            self.is_provider_draft_dirty(cx),
            "discard-provider-modal",
            "ui.confirm_discard_provider",
            cx,
        ) {
            return;
        }
        self.st.update(cx, |s, cx| {
            s.cancel_draft_test();
            s.draft = None;
            cx.notify();
        });
        self.clear_model_picker_cache();
        self.refocus(window, cx);
    }

    pub fn select_modal_preset(
        &mut self,
        preset_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(previous_preset) = self.st.read(cx).draft.as_ref().map(|d| d.preset.clone())
        else {
            return;
        };
        let current_label = self.inp.prov_label.read(cx).value().to_string();
        let Some(reset) = preset_switch_reset(&previous_preset, preset_id, &current_label) else {
            return;
        };
        let id = preset_id.to_string();
        let next_preset = preset_or_custom(&id);
        let next_effective_url = if reset.url.trim().is_empty() {
            next_preset.base_url
        } else {
            reset.url.as_str()
        };
        let next_is_local = is_local_url(next_effective_url);
        let next_is_cli = next_preset.provider == ProviderKind::Cli;
        self.st.update(cx, |s, cx| {
            s.cancel_draft_test();
            let cached = if !next_is_cli && (s.prefs.online_models || next_is_local) {
                let editing_id = s.draft.as_ref().and_then(|d| d.editing.clone());
                s.open_draft_catalog(editing_id.as_deref(), &id, &reset.url)
            } else {
                Vec::new()
            };
            if let Some(d) = &mut s.draft {
                d.preset = id;
                d.effort = None;
                d.conn = None;
                d.set_models(cached);
                d.model_highlight = 0;
                d.url_error = None;
                d.key_error = None;
                d.model_error = None;
                d.command_error = None;
                d.args_error = None;
                d.max_tokens_error = None;
            }
            cx.notify();
        });
        self.modal_model_scroll.set_offset(Point::default());
        self.modal_model_scroll.scroll_to_item(0);
        if let Some(label) = reset.label {
            self.inp
                .prov_label
                .update(cx, |i, cx| i.set_value(label, window, cx));
        }
        self.inp.prov_key.update(cx, |i, cx| {
            i.set_value(reset.key, window, cx);
            i.set_masked(reset.key_masked, window, cx);
        });
        self.inp
            .prov_cmd
            .update(cx, |i, cx| i.set_value(reset.command, window, cx));
        self.inp
            .prov_args
            .update(cx, |i, cx| i.set_value(reset.custom_args, window, cx));
        self.inp
            .prov_model
            .update(cx, |i, cx| i.set_value(reset.model, window, cx));
        self.inp
            .prov_model_search
            .update(cx, |i, cx| i.set_value(String::new(), window, cx));
        self.inp
            .prov_url
            .update(cx, |i, cx| i.set_value(reset.url, window, cx));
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
        profile.label =
            resolved_profile_label(&self.inp.prov_label.read(cx).value(), &draft.preset);
        profile.model = if show_model_field(&draft.preset) {
            self.inp.prov_model.read(cx).value().trim().to_string()
        } else {
            String::new()
        };
        profile.base_url = self.inp.prov_url.read(cx).value().trim().to_string();
        profile.command = self.inp.prov_cmd.read(cx).value().trim().to_string();
        profile.custom_args = self.inp.prov_args.read(cx).value().trim().to_string();
        profile.max_tokens = resolve_profile_max_tokens(
            profile.provider,
            &self.inp.prov_max_tokens.read(cx).value(),
            profile.max_tokens,
        );
        profile.effort = draft.effort.clone();
        Some(profile)
    }
    fn validate_provider_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Profile, String, bool)> {
        let profile = self.draft_profile(cx)?;
        let api_key = self.inp.prov_key.read(cx).value().to_string();
        let (has_saved_secret, has_active_env_key, clear_saved_secret) = {
            let s = self.st.read(cx);
            let draft = s.draft.as_ref();
            let editing_id = draft.and_then(|d| d.editing.as_ref());
            let same_preset = draft.is_some_and(ProviderDraft::keeps_original_preset);
            let had_saved_secret =
                editing_id.is_some_and(|id| s.key_sources.get(id) == Some(&KeySource::Secret));
            let saved = draft.is_some_and(|d| {
                draft_uses_saved_secret(d, editing_id.and_then(|id| s.key_sources.get(id).copied()))
            });
            let env_var = preset_or_custom(&profile.preset).env;
            let editing_env = same_preset
                && editing_id.is_some_and(|id| s.key_sources.get(id) == Some(&KeySource::Env));
            let active_env = s.settings.allow_env_keys
                && !env_var.is_empty()
                && (s.detected_env_vars.contains(&env_var) || editing_env);
            (saved, active_env, !same_preset && had_saved_secret)
        };
        let (url_error, key_error, model_error, command_error, args_error) =
            validate_provider_fields(
                &profile.preset,
                profile.provider,
                &profile.base_url,
                &api_key,
                has_saved_secret,
                has_active_env_key,
                &profile.model,
                &profile.command,
                &profile.custom_args,
            );
        let max_tokens_error =
            validate_max_tokens(profile.provider, &self.inp.prov_max_tokens.read(cx).value()).err();
        if url_error
            .or(key_error)
            .or(model_error)
            .or(command_error)
            .or(args_error)
            .or(max_tokens_error)
            .is_some()
        {
            self.st.update(cx, |s, cx| {
                if let Some(d) = &mut s.draft {
                    d.url_error = url_error;
                    d.key_error = key_error;
                    d.model_error = model_error;
                    d.command_error = command_error;
                    d.args_error = args_error;
                    d.max_tokens_error = max_tokens_error;
                }
                cx.notify();
            });
            let first = if command_error.is_some() {
                &self.inp.prov_cmd
            } else if args_error.is_some() {
                &self.inp.prov_args
            } else if url_error.is_some() {
                &self.inp.prov_url
            } else if key_error.is_some() {
                &self.inp.prov_key
            } else if model_error.is_some() {
                &self.inp.prov_model
            } else {
                &self.inp.prov_max_tokens
            };
            first.update(cx, |i, cx| i.focus(window, cx));
            return None;
        }
        self.st.update(cx, |s, cx| {
            if let Some(d) = &mut s.draft {
                clear_draft_errors(d);
            }
            cx.notify();
        });
        Some((profile, api_key, clear_saved_secret))
    }

    pub fn test_provider_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((profile, api_key, _)) = self.validate_provider_modal(window, cx) else {
            return;
        };
        let allow_saved_secret = self
            .st
            .read(cx)
            .draft
            .as_ref()
            .is_some_and(ProviderDraft::keeps_original_preset);
        let key = show_api_key(&profile.preset, profile.provider).then_some(api_key);
        self.st.update(cx, |s, cx| {
            s.test_profile(profile, key, true, allow_saved_secret, cx)
        });
    }

    pub fn save_provider_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((profile, api_key, clear_saved_secret)) = self.validate_provider_modal(window, cx)
        else {
            return;
        };
        // Campo de chave oculto não pode salvar o que foi digitado para outro provedor.
        let key = show_api_key(&profile.preset, profile.provider).then_some(api_key);
        self.st.update(cx, |s, cx| {
            s.save_provider(profile, key, clear_saved_secret, cx)
        });
        self.refocus(window, cx);
    }
}

pub(crate) fn clear_draft_errors(draft: &mut ProviderDraft) {
    draft.url_error = None;
    draft.key_error = None;
    draft.model_error = None;
    draft.command_error = None;
    draft.args_error = None;
    draft.max_tokens_error = None;
}

/// Limpa o erro do campo editado. Devolve algo quando a tela precisa redesenhar, inclusive quando
/// uma chave ou URL nova invalida o catálogo consultado no modal.
pub(crate) fn clear_provider_field_error(
    draft: &mut ProviderDraft,
    field: &str,
) -> Option<&'static str> {
    let invalidated = matches!(field, "prov_url" | "prov_key")
        && (!draft.models.is_empty() || draft.conn.is_some());
    if invalidated {
        draft.clear_models();
        draft.conn = None;
    }
    let invalidated = invalidated.then_some("ui.model_suggested");
    match field {
        "prov_url" => draft.url_error.take().or(invalidated),
        "prov_key" => draft.key_error.take().or(invalidated),
        "prov_model" => draft.model_error.take(),
        "prov_cmd" => {
            let cmd_err = draft.command_error.take();
            let args_err = draft.args_error.take();
            cmd_err.or(args_err)
        }
        "prov_args" => draft.args_error.take(),
        "prov_max_tokens" => draft.max_tokens_error.take(),
        _ => None,
    }
}

pub(crate) fn should_notify_on_field_change(field: &str) -> bool {
    matches!(field, "prov_max_tokens" | "prov_model")
}

pub fn provider_modal(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    viewport: Size<Pixels>,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let draft = s.draft.as_ref()?;
    let p = ui.p;
    let preset = preset_or_custom(&draft.preset);
    let is_cli = preset.provider == ProviderKind::Cli;
    let is_custom_cli = preset.id == "custom-cli";
    let show_model = show_model_field(preset.id);
    let show_chips = show_preset_chips(draft.editing.as_deref(), preset.id);
    let show_url = show_base_url(preset.provider);
    let has_api_key = show_api_key(preset.id, preset.provider);
    let editing_key = draft_uses_saved_secret(
        draft,
        draft
            .editing
            .as_ref()
            .and_then(|id| s.key_sources.get(id).copied()),
    );
    let title = if is_subscription_cli(preset.id) {
        ui.l.f("ui.modal_title_cli", &[("name", preset.label)])
    } else if draft.editing.is_some() {
        ui.l.t("ui.modal_title_edit").to_string()
    } else {
        ui.l.t("ui.modal_title").to_string()
    };

    let modal_focus = this.focus.get_non_tab("provider-modal", cx);
    let close_focus = this.focus.get("modal-x", cx);
    let preset_handles: Vec<FocusHandle> = (0..MODAL_PRESETS.len())
        .map(|i| this.focus.get(format!("modal-preset:{i}"), cx))
        .collect();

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
                    .replace(" (OpenAI-compatible)", " API")
                    .replace(" (prompt on stdin)", "");
                ui.pill(
                    ("preset", i),
                    label,
                    draft.preset == id,
                    preset_handles[i].clone(),
                )
                .on_activate(cx, move |this, window, cx| {
                    this.select_modal_preset(id, window, cx)
                })
            }));

    let current_model = this.inp.prov_model.read(cx).value().trim().to_string();
    let current_url = this.inp.prov_url.read(cx).value().trim().to_string();
    let draft_catalog = (!is_cli && !draft.models.is_empty())
        .then(|| s.draft_catalog(preset.id, &current_url))
        .flatten();
    let effective_url = if current_url.is_empty() {
        preset.base_url.to_string()
    } else {
        current_url
    };
    let target_is_local = is_local_url(&effective_url);
    let online_models_disabled_for_target = !is_cli && !s.prefs.online_models && !target_is_local;
    let has_live_models = !is_cli && !draft.models.is_empty();
    let model_search_query = this.inp.prov_model_search.read(cx).value().to_string();
    let ranked_models = if has_live_models {
        Some(this.cached_ranked_models(
            draft.models_revision,
            &draft.models,
            &model_search_query,
            &current_model,
            preset.model,
        ))
    } else {
        this.clear_model_picker_cache();
        None
    };
    let visible_len = ranked_models.as_ref().map_or(0, |r| r.visible.len());
    let highlighted_idx = if visible_len == 0 {
        0
    } else {
        draft.model_highlight.min(visible_len - 1)
    };
    let keydown_ranked = ranked_models.clone();

    let suggestions: Vec<String> = if is_cli {
        suggested_models(preset.id)
            .iter()
            .map(|m| (*m).to_string())
            .collect()
    } else if !has_live_models {
        vec![preset.model.to_string()]
            .into_iter()
            .filter(|m| !m.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    let suggest_handles: Vec<FocusHandle> = (0..suggestions.len())
        .map(|i| this.focus.get(format!("modal-suggest:{i}"), cx))
        .collect();
    let model_search_focus = this.inp.prov_model_search.read(cx).focus_handle(cx);
    let picker_list_focus = this.focus.get_non_tab("modal-model-picker-list", cx);
    let testing = matches!(draft.conn, Some(Conn::Testing));
    let test_focus = this.focus.get("modal-test", cx);
    let cancel_focus = this.focus.get("modal-cancel", cx);
    let save_focus = this.focus.get("modal-save", cx);

    let label_focus = this.inp.prov_label.read(cx).focus_handle(cx);
    let url_focus = this.inp.prov_url.read(cx).focus_handle(cx);
    let key_focus = this.inp.prov_key.read(cx).focus_handle(cx);
    let cmd_focus = this.inp.prov_cmd.read(cx).focus_handle(cx);
    let args_focus = this.inp.prov_args.read(cx).focus_handle(cx);
    let model_focus = this.inp.prov_model.read(cx).focus_handle(cx);
    let has_max_tokens = show_max_tokens(preset.provider);
    let max_tokens_focus = this.inp.prov_max_tokens.read(cx).focus_handle(cx);
    let max_tokens_preset_handles: Vec<FocusHandle> = (0..if has_max_tokens {
        MAX_TOKENS_PRESETS.len()
    } else {
        0
    })
        .map(|j| this.focus.get(format!("modal-max-tokens:{j}"), cx))
        .collect();
    let current_max_tokens = this.inp.prov_max_tokens.read(cx).value().trim().to_string();
    let has_effort = is_cli && supports_effort(preset.id);
    let effort_handles: Vec<FocusHandle> = (0..if has_effort { 4 } else { 0 })
        .map(|j| this.focus.get(format!("modal-eff:{j}"), cx))
        .collect();

    let mut input_handles = Vec::new();
    let mut tab_order = Vec::new();
    tab_order.push(close_focus.clone());
    if show_chips {
        tab_order.extend(preset_handles.iter().cloned());
    }
    input_handles.push(label_focus.clone());
    tab_order.push(label_focus);
    if !is_cli {
        if show_url {
            input_handles.push(url_focus.clone());
            tab_order.push(url_focus);
        }
        if has_api_key {
            input_handles.push(key_focus.clone());
            tab_order.push(key_focus);
        }
    } else if is_custom_cli {
        for focus in [cmd_focus, args_focus] {
            input_handles.push(focus.clone());
            tab_order.push(focus);
        }
    }
    if show_model {
        input_handles.push(model_focus.clone());
        tab_order.push(model_focus);
        if has_live_models {
            tab_order.push(model_search_focus.clone());
        } else {
            tab_order.extend(suggest_handles.iter().cloned());
        }
    }
    if has_max_tokens {
        input_handles.push(max_tokens_focus.clone());
        tab_order.push(max_tokens_focus);
        tab_order.extend(max_tokens_preset_handles.iter().cloned());
    }
    tab_order.extend(effort_handles.iter().cloned());
    if !testing {
        tab_order.push(test_focus.clone());
    }
    tab_order.push(cancel_focus.clone());
    tab_order.push(save_focus.clone());

    let effort_row = if has_effort {
        let options: [(Option<&'static str>, &'static str); 4] = [
            (None, "ui.effort_auto"),
            (Some("low"), "ui.effort_low"),
            (Some("medium"), "ui.effort_medium"),
            (Some("high"), "ui.effort_high"),
        ];
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(ui.field_label(ui.l.t("ui.effort_label")))
                .child(div().flex().flex_wrap().gap(px(6.)).children(
                    options.into_iter().enumerate().map(|(j, (value, key))| {
                        let active = draft.effort.as_deref() == value;
                        ui.pill(
                            ("modal-eff", j),
                            ui.l.t(key),
                            active,
                            effort_handles[j].clone(),
                        )
                        .on_activate(cx, move |this, _window, cx| {
                            this.st.update(cx, |s, cx| {
                                if let Some(d) = &mut s.draft {
                                    d.effort = value.map(str::to_string);
                                }
                                cx.notify();
                            });
                        })
                    }),
                )),
        )
    } else {
        None
    };

    let modal_header = div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(20.))
        .py(px(14.))
        .border_b_1()
        .border_color(p.border())
        .child(ui.headline_md(title))
        .child(
            ui.icon_btn("modal-x", "✕", ui.l.t("ui.close"), true, close_focus)
                .on_activate(cx, |this, window, cx| this.close_provider_modal(window, cx)),
        );

    let modal_body = div()
        .p(px(20.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .when(show_chips, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .child(ui.field_label(ui.l.t("ui.provider")))
                    .child(chips),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .child(ui.field_label(ui.l.t("ui.display_name")))
                .child(framed_input(ui, &this.inp.prov_label)),
        )
        .when(!is_cli, |d| {
            d.when(show_url, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .child(ui.field_label(ui.l.t("ui.base_url")))
                        .child(framed_input_state(
                            ui,
                            ui.l.t("ui.base_url"),
                            &this.inp.prov_url,
                            draft.url_error.is_some(),
                        ))
                        .when_some(draft.url_error, |d, key| {
                            d.child(ui.field_error(ui.l.t(key)))
                        }),
                )
            })
            .when(has_api_key, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(ui.field_label(ui.l.f("ui.api_key_for", &[("name", preset.label)])))
                        .child(
                            ui.field_frame_state(draft.key_error.is_some()).child(
                                Input::new(&this.inp.prov_key)
                                    .aria_label(ui.l.f("ui.api_key_for", &[("name", preset.label)]))
                                    .appearance(false)
                                    .bordered(false)
                                    .mask_toggle(),
                            ),
                        )
                        .when_some(draft.key_error, |d, key| {
                            d.child(ui.field_error(ui.l.t(key)))
                        })
                        // O cadeado só aparece quando já existe chave guardada.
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
        })
        .when(is_cli && is_custom_cli, |d| {
            let cmd_raw = this.inp.prov_cmd.read(cx).value().to_string();
            let args_raw = this.inp.prov_args.read(cx).value().to_string();
            let parsed_args = parse_custom_args_for_command(&cmd_raw, &args_raw);
            let live_args_error = parsed_args.as_ref().err().map(custom_args_error_key);
            let active_args_error = draft.args_error.or(live_args_error);
            let preview_cmd = cmd_raw.trim().to_string();
            let preview_box = div()
                .p(px(10.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(if parsed_args.is_err() {
                    p.danger()
                } else {
                    p.border()
                })
                .bg(p.surface())
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.));
            let preview_content = match parsed_args {
                Ok(tokens) => {
                    let cmd_chip = div()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(p.border())
                        .bg(p.hover())
                        .child(if preview_cmd.is_empty() {
                            ui.mono(ui.l.t("ui.command_preview_empty_cmd"), TEXT_MICRO)
                                .text_color(p.muted())
                        } else {
                            ui.mono(preview_cmd, TEXT_MICRO).text_color(p.text())
                        });
                    preview_box
                        .child(cmd_chip)
                        .children(tokens.into_iter().map(|tok| {
                            let is_flag = tok.starts_with('-');
                            let display = if tok.is_empty() {
                                "\"\"".to_string()
                            } else {
                                tok
                            };
                            div()
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.hover())
                                .child(ui.mono(display, TEXT_MICRO).text_color(if is_flag {
                                    p.primary()
                                } else {
                                    p.text()
                                }))
                        }))
                        .child(
                            ui.mono(ui.l.t("ui.command_preview_stdin"), TEXT_MICRO)
                                .text_color(p.muted())
                                .ml(px(2.)),
                        )
                }
                Err(err) => preview_box.child(
                    ui.mono(ui.l.t(custom_args_error_key(&err)), TEXT_MICRO)
                        .text_color(p.danger()),
                ),
            };
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .child(ui.field_label(ui.l.t("ui.custom_command")))
                    .child(framed_input_state(
                        ui,
                        ui.l.t("ui.custom_command"),
                        &this.inp.prov_cmd,
                        draft.command_error.is_some(),
                    ))
                    .when_some(draft.command_error, |d, key| {
                        d.child(ui.field_error(ui.l.t(key)))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(ui.field_label(ui.l.t("ui.custom_args")))
                    .child(framed_input_state(
                        ui,
                        ui.l.t("ui.custom_args"),
                        &this.inp.prov_args,
                        active_args_error.is_some(),
                    ))
                    .when_some(active_args_error, |d, key| {
                        d.child(ui.field_error(ui.l.t(key)))
                    })
                    .when(active_args_error.is_none(), |d| {
                        d.child(
                            ui.micro(ui.l.t("ui.custom_args_hint"))
                                .text_color(p.muted()),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(ui.field_label(ui.l.t("ui.command_preview")))
                    .child(preview_content),
            )
        })
        .when(show_model, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .child(ui.field_label(ui.l.t(if is_cli {
                        "ui.cli_model_id"
                    } else {
                        "ui.default_model"
                    })))
                    .child(framed_input_state(
                        ui,
                        ui.l.t(if is_cli {
                            "ui.cli_model_id"
                        } else {
                            "ui.default_model"
                        }),
                        &this.inp.prov_model,
                        draft.model_error.is_some(),
                    ))
                    .when_some(draft.model_error, |d, key| {
                        d.child(ui.field_error(ui.l.t(key)))
                    })
                    .when(!is_cli && !current_model.is_empty(), |d| {
                        let status = model_status(&current_model, draft_catalog);
                        d.child(model_status_line(ui, status).pt(px(4.)))
                    })
                    .when(is_cli, |d| {
                        d.child(
                            ui.micro(ui.l.t("ui.cli_model_note"))
                                .text_color(p.muted())
                                .pt(px(4.)),
                        )
                    })
                    .when_some(ranked_models, |d, ranked| {
                        let count_label = ui.l.f(
                            "ui.model_picker_count",
                            &[
                                ("shown", &ranked.matched_count.to_string()),
                                ("total", &ranked.total_count.to_string()),
                            ],
                        );
                        let caption_key = if target_is_local {
                            "ui.live_models_local"
                        } else {
                            "ui.live_models_from_provider"
                        };
                        let caption = match draft_catalog {
                            Some((_, at)) => format!(
                                "{} · {}",
                                ui.l.t(caption_key),
                                ui.l.f("ui.model_confirmed", &[("at", at)])
                            ),
                            None => ui.l.t(caption_key).to_string(),
                        };
                        let default_badge = ui.l.t("ui.model_badge_default");
                        let rows: Vec<AnyElement> = if ranked.visible.is_empty() {
                            vec![
                                div()
                                    .px(px(10.))
                                    .py(px(12.))
                                    .child(
                                        ui.micro(ui.l.t("ui.model_picker_no_matches"))
                                            .text_color(p.muted()),
                                    )
                                    .into_any_element(),
                            ]
                        } else {
                            let mut items: Vec<AnyElement> = ranked
                                .visible
                                .iter()
                                .enumerate()
                                .map(|(idx, m)| {
                                    let value = m.id.clone();
                                    let active = !current_model.is_empty() && current_model == m.id;
                                    let highlighted = idx == highlighted_idx;
                                    let is_default =
                                        !preset.model.is_empty() && m.id == preset.model;
                                    let show_name = !m.name.is_empty() && m.name != m.id;
                                    div()
                                        .id(("modal-model-row", idx))
                                        .w_full()
                                        .min_h(px(30.))
                                        .px(px(10.))
                                        .py(px(5.))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.))
                                        .cursor_pointer()
                                        .when(idx > 0, |r| r.border_t_1().border_color(p.border()))
                                        .when(active, |r| {
                                            r.bg(p.primary_tint())
                                                .border_l_2()
                                                .border_color(p.primary())
                                        })
                                        .when(!active && highlighted, |r| {
                                            r.bg(p.hover())
                                                .border_l_2()
                                                .border_color(p.border_control())
                                        })
                                        .when(!active && !highlighted, |r| {
                                            r.hover(|r| r.bg(p.hover()))
                                        })
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .min_w_0()
                                                .flex_1()
                                                .child(
                                                    ui.mono(m.id.clone(), TEXT_SMALL)
                                                        .text_color(if active {
                                                            p.primary()
                                                        } else {
                                                            p.text()
                                                        })
                                                        .truncate(),
                                                )
                                                .when(show_name, |r| {
                                                    r.child(
                                                        ui.micro(m.name.clone())
                                                            .text_color(p.muted())
                                                            .truncate(),
                                                    )
                                                }),
                                        )
                                        .when(is_default, |r| {
                                            r.child(
                                                div()
                                                    .flex_none()
                                                    .px(px(6.))
                                                    .py(px(1.))
                                                    .rounded(px(RADIUS_SM))
                                                    .bg(p.primary_tint())
                                                    .border_1()
                                                    .border_color(p.primary())
                                                    .child(
                                                        ui.micro(default_badge.clone())
                                                            .text_color(p.primary()),
                                                    ),
                                            )
                                        })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                let value = value.clone();
                                                this.inp.prov_model.update(cx, |i, cx| {
                                                    i.set_value(value, window, cx)
                                                });
                                                this.st.update(cx, |s, cx| {
                                                    if let Some(d) = &mut s.draft {
                                                        d.model_highlight = idx;
                                                        d.model_error = None;
                                                    }
                                                    cx.notify();
                                                });
                                            }),
                                        )
                                        .into_any_element()
                                })
                                .collect();
                            if ranked.remaining_count > 0 {
                                items.push(
                                    div()
                                        .px(px(10.))
                                        .py(px(6.))
                                        .border_t_1()
                                        .border_color(p.border())
                                        .child(
                                            ui.micro(ui.l.f(
                                                "ui.model_picker_more",
                                                &[("count", &ranked.remaining_count.to_string())],
                                            ))
                                            .text_color(p.muted()),
                                        )
                                        .into_any_element(),
                                );
                            }
                            items
                        };
                        d.child(
                            div()
                                .mt(px(8.))
                                .h(px(180.))
                                .flex()
                                .flex_col()
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.surface())
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h(px(32.))
                                        .flex_none()
                                        .px(px(8.))
                                        .border_b_1()
                                        .border_color(p.border())
                                        .bg(p.card())
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .flex_1()
                                                .min_w_0()
                                                .child(ui.micro("⌕").text_color(p.muted()))
                                                .child(
                                                    div().flex_1().min_w_0().child(
                                                        Input::new(&this.inp.prov_model_search)
                                                            .appearance(false)
                                                            .bordered(false),
                                                    ),
                                                ),
                                        )
                                        .child(
                                            ui.mono(count_label, TEXT_MICRO)
                                                .text_color(p.muted())
                                                .flex_none(),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("modal-model-picker-list")
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .track_scroll(&this.modal_model_scroll)
                                        .track_focus(&picker_list_focus)
                                        .flex()
                                        .flex_col()
                                        .children(rows),
                                )
                                .child(
                                    div()
                                        .h(px(24.))
                                        .flex_none()
                                        .px(px(8.))
                                        .border_t_1()
                                        .border_color(p.border())
                                        .bg(p.card())
                                        .flex()
                                        .items_center()
                                        .child(ui.micro(caption).text_color(p.muted()).truncate()),
                                ),
                        )
                    })
                    .when(!has_live_models && !suggestions.is_empty(), |d| {
                        d.child(div().flex().flex_wrap().gap(px(6.)).pt(px(8.)).children(
                            suggestions.into_iter().enumerate().map(|(i, m)| {
                                let value = m.clone();
                                let active = !current_model.is_empty() && current_model == m;
                                div()
                                    .id(("suggest", i))
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .when(active, |d| {
                                        d.border_color(p.primary()).bg(p.primary_tint())
                                    })
                                    .when(!active, |d| {
                                        d.border_color(p.border()).hover(|d| d.bg(p.hover()))
                                    })
                                    .cursor_pointer()
                                    .focusable_ring(suggest_handles[i].clone(), p)
                                    .child(ui.mono(m, TEXT_MICRO).text_color(if active {
                                        p.primary()
                                    } else {
                                        p.text2()
                                    }))
                                    .on_activate(cx, move |this, window, cx| {
                                        let value = value.clone();
                                        this.inp
                                            .prov_model
                                            .update(cx, |i, cx| i.set_value(value, window, cx));
                                    })
                            }),
                        ))
                    })
                    .when(online_models_disabled_for_target, |d| {
                        d.child(
                            ui.micro(ui.l.t("ui.online_models_disabled_notice"))
                                .text_color(p.muted())
                                .pt(px(6.)),
                        )
                    }),
            )
        })
        .when(has_max_tokens, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(ui.field_label(ui.l.t("ui.max_tokens_label")))
                    .child(framed_input_state(
                        ui,
                        ui.l.t("ui.max_tokens_label"),
                        &this.inp.prov_max_tokens,
                        draft.max_tokens_error.is_some(),
                    ))
                    .child(
                        div().flex().flex_wrap().gap(px(6.)).children(
                            MAX_TOKENS_PRESETS
                                .into_iter()
                                .enumerate()
                                .map(|(j, value)| {
                                    let text = value.to_string();
                                    let active = current_max_tokens == text;
                                    ui.pill(
                                        ("modal-max-tokens", j),
                                        text.clone(),
                                        active,
                                        max_tokens_preset_handles[j].clone(),
                                    )
                                    .on_activate(
                                        cx,
                                        move |this, window, cx| {
                                            let v = text.clone();
                                            this.inp
                                                .prov_max_tokens
                                                .update(cx, |i, cx| i.set_value(v, window, cx));
                                            this.st.update(cx, |s, cx| {
                                                if let Some(d) = &mut s.draft {
                                                    d.max_tokens_error = None;
                                                }
                                                cx.notify();
                                            });
                                        },
                                    )
                                }),
                        ),
                    )
                    .when_some(draft.max_tokens_error, |d, key| {
                        d.child(ui.field_error(ui.l.t(key)))
                    })
                    .child(ui.micro(ui.l.t("ui.max_tokens_hint")).text_color(p.muted())),
            )
        })
        .children(effort_row)
        .child({
            let live_count = draft.models.len();
            let modal_conn = match (&draft.conn, live_count) {
                (Some(Conn::Ok(ms)), count) if !is_cli && count > 0 => Some(
                    div()
                        .id("modal-conn-status")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .flex_none()
                        .child(div().size(px(6.)).rounded(px(9999.)).bg(p.success()))
                        .child(
                            ui.micro(ui.l.f(
                                "ui.conn_ok_models",
                                &[("ms", &ms.to_string()), ("count", &count.to_string())],
                            ))
                            .text_color(p.success()),
                        )
                        .into_any_element(),
                ),
                (Some(Conn::OnlineModelsDisabled), _) => Some(
                    div()
                        .id("modal-conn-status")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .flex_none()
                        .child(div().size(px(6.)).rounded(px(9999.)).bg(p.warning()))
                        .child(
                            ui.micro(ui.l.t("ui.conn_online_models_disabled"))
                                .text_color(p.warning()),
                        )
                        .into_any_element(),
                ),
                _ => conn_label("modal-conn-status", ui, draft.conn.as_ref()),
            };
            div()
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(12.))
                .child(
                    ui.btn_secondary_state(
                        "modal-test",
                        ui.l.t("ui.test_conn"),
                        !testing,
                        test_focus,
                    )
                    .flex_none()
                    .when(!testing, |d| {
                        d.on_activate(cx, |this, window, cx| this.test_provider_modal(window, cx))
                    }),
                )
                .children(modal_conn)
        });

    let modal_footer = div()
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
        .child(editor_action_buttons(
            this,
            ui,
            "discard-provider-modal",
            "modal-cancel",
            "modal-save",
            ui.l.t("ui.save_provider"),
            cancel_focus,
            save_focus,
            |this, window, cx| this.close_provider_modal(window, cx),
            |this, window, cx| this.save_provider_modal(window, cx),
            cx,
        ));

    let panel = ui.modal_shell(
        "modal-scroll",
        viewport,
        (540.0, 700.0),
        modal_header,
        modal_body,
        modal_footer,
    );

    Some(
        div()
            .id("provider-modal")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.overlay())
            .track_focus(&modal_focus)
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let no_mods = !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt
                    && !event.keystroke.modifiers.platform;
                let picker_focused = has_live_models
                    && (model_search_focus.is_focused(window)
                        || picker_list_focus.is_focused(window));
                match event.keystroke.key.as_str() {
                    "tab" if no_mods => {
                        cx.stop_propagation();
                        trap_modal_tab(&tab_order, event.keystroke.modifiers.shift, window, cx);
                    }
                    "down" | "up"
                        if no_mods
                            && !event.keystroke.modifiers.shift
                            && picker_focused
                            && keydown_ranked
                                .as_ref()
                                .is_some_and(|r| !r.visible.is_empty()) =>
                    {
                        let down = event.keystroke.key.as_str() == "down";
                        let len = keydown_ranked.as_ref().map_or(0, |r| r.visible.len());
                        cx.stop_propagation();
                        let next = this.st.update(cx, |s, cx| {
                            let next = s.draft.as_mut().map(|d| {
                                d.model_highlight =
                                    step_model_highlight(d.model_highlight, len, down);
                                d.model_highlight
                            });
                            cx.notify();
                            next
                        });
                        if let Some(idx) = next {
                            this.modal_model_scroll.scroll_to_item(idx);
                        }
                    }
                    "enter" if no_mods && !event.keystroke.modifiers.shift && picker_focused => {
                        cx.stop_propagation();
                        if let Some(model_id) = keydown_ranked
                            .as_ref()
                            .and_then(|r| r.visible.get(highlighted_idx))
                            .map(|m| m.id.clone())
                        {
                            this.inp
                                .prov_model
                                .update(cx, |i, cx| i.set_value(model_id, window, cx));
                            this.st.update(cx, |s, cx| {
                                if let Some(d) = &mut s.draft {
                                    d.model_error = None;
                                }
                                cx.notify();
                            });
                        }
                    }
                    "enter"
                        if no_mods
                            && !event.keystroke.modifiers.shift
                            && input_handles.iter().any(|h| h.is_focused(window)) =>
                    {
                        cx.stop_propagation();
                        this.save_provider_modal(window, cx);
                    }
                    _ => {}
                }
            }))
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
            [
                "haiku",
                "sonnet",
                "opus",
                "claude-sonnet-5-6",
                "claude-opus-5-6"
            ]
        );
        // Codex e custom-cli ficam sem sugestão fixa; Agy lista os IDs confirmados na CLI.
        assert!(suggested_models("codex").is_empty());
        assert_eq!(
            suggested_models("agy-cli"),
            [
                "gemini-4-neon",
                "gemini-4-carbon",
                "gemini-helium",
                "gemini-4-hydrogen",
                "claude-opus-5-5",
                "claude-sonnet-5-5",
            ]
        );
        assert_eq!(suggested_models("gemini-cli"), suggested_models("agy-cli"));
        assert!(suggested_models("custom-cli").is_empty());
    }

    #[test]
    fn all_three_subscription_clis_offer_effort() {
        for preset in ["claude-code", "codex", "agy-cli"] {
            assert!(supports_effort(preset), "{preset}");
        }
        assert!(!supports_effort("custom-cli"));
    }

    fn catalog(ids: &[&str]) -> (Vec<ModelInfo>, String) {
        let models = ids
            .iter()
            .map(|id| ModelInfo {
                id: (*id).into(),
                name: (*id).into(),
            })
            .collect();
        (models, "2026-12-22 14:03".into())
    }

    #[test]
    fn a_model_is_confirmed_suggested_or_unavailable() {
        let found = catalog(&["m-a", "llama3:latest", "gemini-x"]);
        let at = "2026-12-22 14:03";
        for listed in ["m-a", " llama3 ", "models/gemini-x"] {
            assert_eq!(
                model_status(listed, Some(&found)),
                ModelStatus::Confirmed(at),
                "{listed}"
            );
        }
        assert_eq!(model_status("m-a", None), ModelStatus::Suggested);
        assert_eq!(
            model_status("m-gone", Some(&found)),
            ModelStatus::Unavailable(at)
        );
    }

    #[test]
    fn status_text_carries_the_consultation_time() {
        for lang in [crate::i18n::Lang::PtBr, crate::i18n::Lang::En] {
            for status in [
                ModelStatus::Confirmed("2026-12-22 14:03"),
                ModelStatus::Unavailable("2026-12-22 14:03"),
            ] {
                assert!(model_status_text(L(lang), status).contains("2026-12-22 14:03"));
            }
        }
    }

    #[test]
    fn a_saved_profile_keeps_its_model_even_when_unavailable() {
        let old =
            r#"{"id":"cc","preset":"claude-code","provider":"cli","model":"claude-opus-5-5"}"#;
        let profile: Profile = serde_json::from_str(old).unwrap();
        assert_eq!(effective_model(&profile), "claude-opus-5-5");

        let old = r#"{"id":"an","preset":"anthropic","provider":"anthropic","model":"m-gone"}"#;
        let profile: Profile = serde_json::from_str(old).unwrap();
        assert_eq!(
            model_status(&effective_model(&profile), Some(&catalog(&["m-a"]))),
            ModelStatus::Unavailable("2026-12-22 14:03")
        );
        let sent = promptlens_core::providers::ApiConfig::from_profile(&profile, None);
        assert_eq!(sent.model, "m-gone");
    }

    #[test]
    fn provider_modal_field_visibility_and_validation() {
        assert!(show_base_url(ProviderKind::OpenAi));
        assert!(!show_base_url(ProviderKind::Cli));
        assert!(!show_api_key("ollama", ProviderKind::OpenAi));
        assert!(!show_api_key("lmstudio", ProviderKind::OpenAi));
        assert!(!show_api_key("claude-code", ProviderKind::Cli));
        assert!(show_api_key("custom", ProviderKind::OpenAi));
        assert!(!show_model_field("custom-cli"));
        assert!(show_model_field("claude-code"));
        assert!(show_model_field("openai"));
        assert_eq!(
            validate_provider_fields(
                "custom",
                ProviderKind::OpenAi,
                "",
                "",
                false,
                false,
                "",
                "",
                ""
            ),
            (
                Some("ui.base_url_required"),
                Some("ui.api_key_required"),
                Some("ui.model_required"),
                None,
                None
            )
        );
        assert_eq!(
            validate_provider_fields(
                "openai",
                ProviderKind::OpenAi,
                "",
                "   ",
                false,
                false,
                "gpt-4.1-mini",
                "",
                ""
            ),
            (None, Some("ui.api_key_required"), None, None, None)
        );
        assert_eq!(
            validate_provider_fields(
                "anthropic",
                ProviderKind::Anthropic,
                "",
                "sk-ant-123",
                false,
                false,
                "claude-haiku-4-5",
                "",
                ""
            ),
            (None, None, None, None, None)
        );
        assert_eq!(
            validate_provider_fields(
                "gemini",
                ProviderKind::OpenAi,
                "",
                "",
                true,
                false,
                "gemini-2.5-flash",
                "",
                ""
            ),
            (None, None, None, None, None)
        );
        assert_eq!(
            validate_provider_fields(
                "openai",
                ProviderKind::OpenAi,
                "",
                "",
                false,
                true,
                "gpt-4.1-mini",
                "",
                ""
            ),
            (None, None, None, None, None)
        );
        assert_eq!(
            validate_provider_fields(
                "custom-cli",
                ProviderKind::Cli,
                "",
                "",
                false,
                false,
                "",
                "   ",
                ""
            ),
            (None, None, None, Some("ui.command_required"), None)
        );
        assert_eq!(
            validate_provider_fields(
                "custom-cli",
                ProviderKind::Cli,
                "",
                "",
                false,
                false,
                "",
                r"C:\Tools\my-cli.exe",
                r#"--config "C:\Program Files\App\cfg.json" --flag"#
            ),
            (None, None, None, None, None)
        );
        assert_eq!(
            validate_provider_fields(
                "custom-cli",
                ProviderKind::Cli,
                "",
                "",
                false,
                false,
                "",
                r"C:\Tools\my-cli.exe",
                r#"--config "C:\Program Files\App\cfg.json"#
            ),
            (
                None,
                None,
                None,
                None,
                Some("ui.custom_args_unclosed_quote")
            )
        );
        assert_eq!(
            validate_provider_fields(
                "custom-cli",
                ProviderKind::Cli,
                "",
                "",
                false,
                false,
                "",
                r"C:\Tools\my-cli.exe",
                "--flag\n--next"
            ),
            (None, None, None, None, Some("ui.custom_args_control_char"))
        );
        assert_eq!(
            validate_provider_fields(
                "custom-cli",
                ProviderKind::Cli,
                "",
                "",
                false,
                false,
                "",
                r"C:\Tools\my-cli.cmd",
                "--flag a&b"
            ),
            (
                None,
                None,
                None,
                None,
                Some("ui.custom_args_unsafe_cmd_shim")
            )
        );
        assert_eq!(
            validate_provider_fields(
                "ollama",
                ProviderKind::OpenAi,
                "",
                "",
                false,
                false,
                "llama3",
                "",
                ""
            ),
            (None, None, None, None, None)
        );
        for local_url in [
            "http://127.0.0.1:8080/v1",
            "http://localhost:8000/v1",
            "http://[::1]:8080/v1",
            "  http://localhost:8000/v1  ",
        ] {
            assert_eq!(
                validate_provider_fields(
                    "custom",
                    ProviderKind::OpenAi,
                    local_url,
                    "",
                    false,
                    false,
                    "local-model",
                    "",
                    ""
                ),
                (None, None, None, None, None),
                "{local_url}"
            );
        }
        assert_eq!(
            validate_provider_fields(
                "custom",
                ProviderKind::OpenAi,
                "https://example.com/v1",
                "",
                false,
                false,
                "gpt-4o-mini",
                "",
                ""
            ),
            (None, Some("ui.api_key_required"), None, None, None)
        );
        assert_eq!(
            validate_provider_fields(
                "custom",
                ProviderKind::OpenAi,
                "not a url",
                "",
                false,
                false,
                "local-model",
                "",
                ""
            ),
            (None, Some("ui.api_key_required"), None, None, None)
        );
        assert_eq!(
            validate_provider_fields(
                "anthropic",
                ProviderKind::Anthropic,
                "http://localhost:8080",
                "",
                false,
                false,
                "claude-haiku-4-5",
                "",
                ""
            ),
            (None, Some("ui.api_key_required"), None, None, None)
        );
    }

    #[test]
    fn chain_row_labels_distinguish_custom_cli_from_subscription_clis() {
        let mut custom = Profile::from_preset("p-custom", "custom-cli");
        custom.command = r"C:\Tools\my-cli.exe".to_string();
        assert_eq!(
            chain_row_detail(L(crate::i18n::Lang::En), &custom, None),
            r"Custom CLI · C:\Tools\my-cli.exe"
        );
        assert_eq!(
            chain_row_detail(L(crate::i18n::Lang::PtBr), &custom, None),
            r"CLI personalizada · C:\Tools\my-cli.exe"
        );

        custom.command.clear();
        assert_eq!(
            chain_row_detail(L(crate::i18n::Lang::En), &custom, None),
            "Custom CLI"
        );

        let claude = Profile::from_preset("p-claude", "claude-code");
        assert_eq!(
            chain_row_detail(L(crate::i18n::Lang::En), &claude, None),
            "Subscription"
        );
        assert_eq!(
            chain_row_detail(L(crate::i18n::Lang::PtBr), &claude, None),
            "Assinatura"
        );
    }

    #[test]
    fn cli_rows_list_agy_instead_of_gemini() {
        let rows = cli_rows();
        assert_eq!(rows[2].0, CliKind::AgyCli);
        assert_eq!(rows[2].1, "Agy CLI");
    }

    #[test]
    fn modal_presets_include_custom_cli() {
        assert!(MODAL_PRESETS.contains(&"custom-cli"));
        assert!(show_preset_chips(None, "custom-cli"));
        assert!(show_preset_chips(Some("prof-1"), "custom-cli"));
        assert!(show_preset_chips(Some("prof-1"), "openai"));
        assert!(!show_preset_chips(Some("prof-1"), "claude-code"));
        assert!(!show_preset_chips(Some("prof-1"), "codex"));
        assert!(!show_preset_chips(Some("prof-1"), "agy-cli"));
    }

    #[test]
    fn label_fallback_and_preset_switch_rules() {
        assert_eq!(
            resolved_profile_label("  Work OpenAI  ", "openai"),
            "Work OpenAI"
        );
        assert_eq!(resolved_profile_label("   ", "openai"), "OpenAI");
        assert_eq!(
            resolved_profile_label("", "custom-cli"),
            "Custom CLI (prompt on stdin)"
        );

        // Untouched default or empty label updates to the newly selected preset default.
        assert_eq!(
            label_for_preset_switch("Anthropic", "anthropic", "openai").as_deref(),
            Some("OpenAI")
        );
        assert_eq!(
            label_for_preset_switch("   ", "anthropic", "custom-cli").as_deref(),
            Some("Custom CLI (prompt on stdin)")
        );
        // Custom label is preserved when switching presets.
        assert_eq!(
            label_for_preset_switch("My Fast Profile", "anthropic", "openai"),
            None
        );
    }

    #[test]
    fn preset_switch_resets_credentials_and_cli_inputs() {
        assert_eq!(preset_switch_reset("openai", "openai", "OpenAI"), None);

        let to_openai = preset_switch_reset("anthropic", "openai", "Anthropic").unwrap();
        assert_eq!(to_openai.label.as_deref(), Some("OpenAI"));
        assert_eq!(to_openai.key, "");
        assert!(to_openai.key_masked);
        assert_eq!(to_openai.command, "");
        assert_eq!(to_openai.custom_args, "");
        assert_eq!(to_openai.url, "");
        assert_eq!(to_openai.model, preset_or_custom("openai").model);

        let to_ollama = preset_switch_reset("openai", "ollama", "Custom Name").unwrap();
        assert_eq!(to_ollama.label, None);
        assert_eq!(to_ollama.key, "");
        assert!(to_ollama.key_masked);
        assert_eq!(to_ollama.url, preset_or_custom("ollama").base_url);

        let to_custom_cli = preset_switch_reset("openai", "custom-cli", "OpenAI").unwrap();
        assert_eq!(
            to_custom_cli.label.as_deref(),
            Some("Custom CLI (prompt on stdin)")
        );
        assert_eq!(to_custom_cli.command, "");
        assert_eq!(to_custom_cli.custom_args, "");
        assert_eq!(to_custom_cli.key, "");
        assert!(to_custom_cli.key_masked);
    }

    #[test]
    fn saved_secret_only_valid_for_original_preset() {
        let mut draft = ProviderDraft {
            editing: Some("prof-1".to_string()),
            original_preset: Some("anthropic".to_string()),
            preset: "anthropic".to_string(),
            effort: None,
            conn: None,
            models: Vec::new(),
            models_revision: 0,
            model_highlight: 0,
            url_error: None,
            key_error: None,
            model_error: None,
            command_error: None,
            args_error: None,
            max_tokens_error: None,
            initial: ProviderDraftSnapshot {
                preset: "anthropic".to_string(),
                label: "Anthropic".to_string(),
                model: String::new(),
                base_url: String::new(),
                command: String::new(),
                custom_args: String::new(),
                max_tokens: DEFAULT_MAX_TOKENS.to_string(),
                effort: None,
            },
        };
        assert!(draft_uses_saved_secret(&draft, Some(KeySource::Secret)));
        assert!(!draft_uses_saved_secret(&draft, Some(KeySource::Env)));
        assert!(!draft_uses_saved_secret(&draft, None));

        // Switching to another preset invalidates the previous saved secret.
        draft.preset = "openai".to_string();
        assert!(!draft_uses_saved_secret(&draft, Some(KeySource::Secret)));

        // Switching back restores recognition of the original profile's saved secret.
        draft.preset = "anthropic".to_string();
        assert!(draft_uses_saved_secret(&draft, Some(KeySource::Secret)));

        // New profiles never have a saved secret.
        draft.editing = None;
        draft.original_preset = None;
        assert!(!draft_uses_saved_secret(&draft, Some(KeySource::Secret)));
    }

    #[test]
    fn parse_max_tokens_clamps_and_validates() {
        assert_eq!(parse_max_tokens(""), Ok(DEFAULT_MAX_TOKENS));
        assert_eq!(parse_max_tokens("   "), Ok(DEFAULT_MAX_TOKENS));
        assert_eq!(parse_max_tokens("16"), Ok(MIN_MAX_TOKENS));
        assert_eq!(parse_max_tokens("128"), Ok(128));
        assert_eq!(parse_max_tokens("16000"), Ok(16000));
        assert_eq!(parse_max_tokens("999999"), Ok(MAX_MAX_TOKENS));
        assert_eq!(parse_max_tokens("abc"), Err("ui.max_tokens_invalid"));
        assert_eq!(parse_max_tokens("-500"), Err("ui.max_tokens_invalid"));
    }

    #[test]
    fn cli_profiles_skip_max_tokens_validation_and_preserve_existing_value() {
        assert!(!show_max_tokens(ProviderKind::Cli));
        assert!(show_max_tokens(ProviderKind::OpenAi));
        assert!(show_max_tokens(ProviderKind::Anthropic));

        // CLI profiles skip max_tokens validation even if stale or invalid input is present.
        assert_eq!(validate_max_tokens(ProviderKind::Cli, "abc"), Ok(None));
        assert_eq!(validate_max_tokens(ProviderKind::Cli, "-500"), Ok(None));
        assert_eq!(validate_max_tokens(ProviderKind::Cli, "16000"), Ok(None));
        assert_eq!(
            resolve_profile_max_tokens(ProviderKind::Cli, "abc", 4096),
            4096
        );
        assert_eq!(
            resolve_profile_max_tokens(ProviderKind::Cli, "32000", 4096),
            4096
        );

        // HTTP profiles validate and clamp token limits.
        for kind in [ProviderKind::OpenAi, ProviderKind::Anthropic] {
            assert_eq!(validate_max_tokens(kind, ""), Ok(Some(DEFAULT_MAX_TOKENS)));
            assert_eq!(validate_max_tokens(kind, "16"), Ok(Some(MIN_MAX_TOKENS)));
            assert_eq!(validate_max_tokens(kind, "16000"), Ok(Some(16000)));
            assert_eq!(
                validate_max_tokens(kind, "999999"),
                Ok(Some(MAX_MAX_TOKENS))
            );
            assert_eq!(
                validate_max_tokens(kind, "abc"),
                Err("ui.max_tokens_invalid")
            );
            assert_eq!(
                validate_max_tokens(kind, "-500"),
                Err("ui.max_tokens_invalid")
            );
            assert_eq!(
                resolve_profile_max_tokens(kind, "16", DEFAULT_MAX_TOKENS),
                MIN_MAX_TOKENS
            );
            assert_eq!(
                resolve_profile_max_tokens(kind, "999999", DEFAULT_MAX_TOKENS),
                MAX_MAX_TOKENS
            );
            assert_eq!(
                resolve_profile_max_tokens(kind, "16000", DEFAULT_MAX_TOKENS),
                16000
            );
            assert_eq!(resolve_profile_max_tokens(kind, "abc", 4096), 4096);
        }
    }

    #[test]
    fn provider_draft_error_clearing_and_live_notify_rules() {
        let mut draft = ProviderDraft {
            editing: None,
            original_preset: None,
            preset: "openai".to_string(),
            effort: None,
            conn: None,
            models: Vec::new(),
            models_revision: 0,
            model_highlight: 0,
            url_error: Some("ui.base_url_required"),
            key_error: Some("ui.api_key_required"),
            model_error: Some("ui.model_required"),
            command_error: Some("ui.command_required"),
            args_error: Some("ui.custom_args_unclosed_quote"),
            max_tokens_error: Some("ui.max_tokens_invalid"),
            initial: ProviderDraftSnapshot {
                preset: "openai".to_string(),
                label: "OpenAI".to_string(),
                model: String::new(),
                base_url: String::new(),
                command: String::new(),
                custom_args: String::new(),
                max_tokens: DEFAULT_MAX_TOKENS.to_string(),
                effort: None,
            },
        };

        // Clearing a single field error clears only that field, including prov_max_tokens.
        assert_eq!(
            clear_provider_field_error(&mut draft, "prov_max_tokens"),
            Some("ui.max_tokens_invalid")
        );
        assert_eq!(draft.max_tokens_error, None);
        assert_eq!(
            clear_provider_field_error(&mut draft, "prov_max_tokens"),
            None
        );
        assert_eq!(draft.url_error, Some("ui.base_url_required"));

        // Valid submit clears every error on ProviderDraft, including max_tokens_error.
        draft.max_tokens_error = Some("ui.max_tokens_invalid");
        clear_draft_errors(&mut draft);
        assert_eq!(draft.url_error, None);
        assert_eq!(draft.key_error, None);
        assert_eq!(draft.model_error, None);
        assert_eq!(draft.command_error, None);
        assert_eq!(draft.args_error, None);
        assert_eq!(draft.max_tokens_error, None);

        // Live-notify triggers for prov_model and prov_max_tokens so chips/presets refresh.
        assert!(should_notify_on_field_change("prov_model"));
        assert!(should_notify_on_field_change("prov_max_tokens"));
        assert!(!should_notify_on_field_change("prov_url"));
        assert!(!should_notify_on_field_change("prov_key"));
        assert!(!should_notify_on_field_change("prov_cmd"));

        // Chave ou URL nova invalida o que foi consultado no modal e pede redesenho.
        for field in ["prov_key", "prov_url"] {
            draft.models = catalog(&["m-a"]).0;
            draft.conn = Some(Conn::Testing);
            assert!(clear_provider_field_error(&mut draft, field).is_some());
            assert!(draft.models.is_empty() && draft.conn.is_none(), "{field}");
        }
        draft.models = catalog(&["m-a"]).0;
        assert_eq!(clear_provider_field_error(&mut draft, "prov_model"), None);
        assert_eq!(draft.models.len(), 1);
    }

    #[test]
    fn filter_and_rank_models_prioritizes_active_default_prefix_then_substring() {
        let models = vec![
            ModelInfo {
                id: "anthropic/gpt-4.1-proxy".into(),
                name: "Proxy GPT".into(),
            },
            ModelInfo {
                id: "gpt-4.1".into(),
                name: "GPT 4.1".into(),
            },
            ModelInfo {
                id: "gpt-4.1-mini".into(),
                name: "GPT 4.1 Mini".into(),
            },
            ModelInfo {
                id: "gpt-4.1-nano".into(),
                name: "GPT 4.1 Nano".into(),
            },
            ModelInfo {
                id: "gpt-4o".into(),
                name: "GPT 4o".into(),
            },
            ModelInfo {
                id: "o3-mini".into(),
                name: "Reasoning Mini".into(),
            },
        ];

        // Active value first, preset default second, prefix matches next (alphabetical), then substring.
        let ranked = filter_and_rank_models(&models, "GPT-4.1", "gpt-4.1-nano", "gpt-4.1-mini");
        let ids: Vec<&str> = ranked.visible.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "gpt-4.1-nano",
                "gpt-4.1-mini",
                "gpt-4.1",
                "anthropic/gpt-4.1-proxy",
            ]
        );
        assert_eq!(ranked.matched_count, 4);
        assert_eq!(ranked.total_count, 6);
        assert_eq!(ranked.remaining_count, 0);

        // Case-insensitive match against ModelInfo.name as well as id.
        let by_name = filter_and_rank_models(&models, "reasoning", "", "gpt-4.1-mini");
        assert_eq!(by_name.visible.len(), 1);
        assert_eq!(by_name.visible[0].id, "o3-mini");

        // Empty query still places active and preset default at the top.
        let empty = filter_and_rank_models(&models, "", "gpt-4o", "gpt-4.1-mini");
        assert_eq!(empty.visible[0].id, "gpt-4o");
        assert_eq!(empty.visible[1].id, "gpt-4.1-mini");
        assert_eq!(empty.matched_count, 6);
    }

    #[test]
    fn filter_and_rank_models_caps_visible_rows_at_max_visible() {
        let models: Vec<ModelInfo> = (0..120)
            .map(|i| ModelInfo {
                id: format!("openai/model-{i:03}"),
                name: format!("Model {i:03}"),
            })
            .collect();

        let ranked =
            filter_and_rank_models(&models, "model-", "openai/model-099", "openai/model-050");
        assert_eq!(ranked.visible.len(), MODEL_PICKER_MAX_VISIBLE);
        assert_eq!(ranked.matched_count, 120);
        assert_eq!(ranked.total_count, 120);
        assert_eq!(ranked.remaining_count, 120 - MODEL_PICKER_MAX_VISIBLE);
        assert_eq!(ranked.visible[0].id, "openai/model-099");
        assert_eq!(ranked.visible[1].id, "openai/model-050");
    }

    #[test]
    fn step_model_highlight_wraps_both_directions() {
        assert_eq!(step_model_highlight(0, 0, true), 0);
        assert_eq!(step_model_highlight(0, 3, true), 1);
        assert_eq!(step_model_highlight(2, 3, true), 0);
        assert_eq!(step_model_highlight(0, 3, false), 2);
        assert_eq!(step_model_highlight(2, 3, false), 1);
        assert_eq!(step_model_highlight(10, 3, true), 0);
    }

    #[test]
    fn cached_ranked_models_reuses_rc_and_invalidates_on_key_or_revision_changes() {
        let models: Vec<ModelInfo> = (0..80)
            .map(|i| ModelInfo {
                id: format!("openai/model-{i:03}"),
                name: format!("Model {i:03}"),
            })
            .collect();
        let cache: ModelPickerCache = RefCell::new(None);
        let rev1 = next_models_revision();

        let first = cached_ranked_models_in(
            &cache,
            rev1,
            &models,
            "model-",
            "openai/model-077",
            "openai/model-010",
        );
        let second = cached_ranked_models_in(
            &cache,
            rev1,
            &models,
            "model-",
            "openai/model-077",
            "openai/model-010",
        );
        assert!(Rc::ptr_eq(&first, &second));

        // Parity with filter_and_rank_models
        let direct =
            filter_and_rank_models(&models, "model-", "openai/model-077", "openai/model-010");
        assert_eq!(first.matched_count, direct.matched_count);
        assert_eq!(first.total_count, direct.total_count);
        assert_eq!(first.remaining_count, direct.remaining_count);
        let first_ids: Vec<&str> = first.visible.iter().map(|m| m.id.as_str()).collect();
        let direct_ids: Vec<&str> = direct.visible.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(first_ids, direct_ids);

        // Invalidation on query, active_model, preset_default, and models_revision
        let by_query = cached_ranked_models_in(
            &cache,
            rev1,
            &models,
            "077",
            "openai/model-077",
            "openai/model-010",
        );
        assert!(!Rc::ptr_eq(&first, &by_query));
        assert_eq!(by_query.matched_count, 1);

        let by_active = cached_ranked_models_in(
            &cache,
            rev1,
            &models,
            "model-",
            "openai/model-001",
            "openai/model-010",
        );
        assert_eq!(by_active.visible[0].id, "openai/model-001");

        let by_default = cached_ranked_models_in(
            &cache,
            rev1,
            &models,
            "model-",
            "openai/model-001",
            "openai/model-002",
        );
        assert_eq!(by_default.visible[1].id, "openai/model-002");

        let rev2 = next_models_revision();
        let by_rev = cached_ranked_models_in(
            &cache,
            rev2,
            &models,
            "model-",
            "openai/model-001",
            "openai/model-002",
        );
        assert!(!Rc::ptr_eq(&by_default, &by_rev));
    }

    #[test]
    fn filter_and_rank_models_with_limit_paginates_past_50_and_filters_tail_models() {
        let models: Vec<ModelInfo> = (0..120)
            .map(|i| ModelInfo {
                id: format!("provider/model-{i:03}"),
                name: format!("Catalog Model {i:03}"),
            })
            .collect();

        // First page: 50 visible, 70 remaining.
        let page1 =
            filter_and_rank_models_with_limit(&models, "", "", "", MODEL_PICKER_MAX_VISIBLE);
        assert_eq!(page1.visible.len(), 50);
        assert_eq!(page1.remaining_count, 70);

        // Second page: 100 visible, 20 remaining.
        let limit2 = next_account_catalog_limit(MODEL_PICKER_MAX_VISIBLE);
        assert_eq!(limit2, 100);
        let page2 = filter_and_rank_models_with_limit(&models, "", "", "", limit2);
        assert_eq!(page2.visible.len(), 100);
        assert_eq!(page2.remaining_count, 20);
        assert_eq!(page2.visible[99].id, "provider/model-099");

        // Third page: all 120 visible, 0 remaining.
        let limit3 = next_account_catalog_limit(limit2);
        assert_eq!(limit3, 150);
        let page3 = filter_and_rank_models_with_limit(&models, "", "", "", limit3);
        assert_eq!(page3.visible.len(), 120);
        assert_eq!(page3.remaining_count, 0);
        assert_eq!(page3.visible[119].id, "provider/model-119");

        // Searching finds models ranked past index 50 immediately on page 1.
        let tail_search = filter_and_rank_models_with_limit(
            &models,
            "model-115",
            "",
            "",
            MODEL_PICKER_MAX_VISIBLE,
        );
        assert_eq!(tail_search.visible.len(), 1);
        assert_eq!(tail_search.visible[0].id, "provider/model-115");
        assert_eq!(tail_search.remaining_count, 0);

        // Unmatched query returns empty visible list and zero remaining.
        let no_match = filter_and_rank_models_with_limit(
            &models,
            "nonexistent-xyz",
            "",
            "",
            MODEL_PICKER_MAX_VISIBLE,
        );
        assert!(no_match.visible.is_empty());
        assert_eq!(no_match.matched_count, 0);
        assert_eq!(no_match.remaining_count, 0);
    }

    #[test]
    fn sidebar_labels_disambiguate_colliding_base_prefixes_and_shorten_unique_ones() {
        let mut p1 = Profile::from_preset("p-1", "claude-code");
        p1.label = "Claude Code (subscription)".to_string();
        let mut p2 = Profile::from_preset("p-2", "claude-code");
        p2.label = "Claude Code (work)".to_string();
        let mut p3 = Profile::from_preset("p-3", "openai");
        p3.label = "OpenAI (personal)".to_string();
        let mut p4 = Profile::from_preset("p-4", "deepseek");
        p4.label = "DeepSeek".to_string();

        // Unique profile with parenthetical qualifier is shortened.
        assert_eq!(
            account::sidebar_labels(std::slice::from_ref(&p1)),
            vec!["Claude Code".to_string()]
        );

        // Colliding base prefixes keep full labels while unique profiles remain compact.
        assert_eq!(
            account::sidebar_labels(&[p1, p2, p3, p4]),
            vec![
                "Claude Code (subscription)".to_string(),
                "Claude Code (work)".to_string(),
                "OpenAI".to_string(),
                "DeepSeek".to_string(),
            ]
        );
    }

    #[test]
    fn models_account_selection_resets_pagination_on_switch_and_escape() {
        let mut selected: Option<String> = None;
        let mut visible_limit = MODEL_PICKER_MAX_VISIBLE;

        // Opening an account changes selection and keeps the initial 50-row limit.
        assert!(apply_models_account_selection(
            &mut selected,
            &mut visible_limit,
            Some("acc-1".to_string()),
        ));
        assert_eq!(selected.as_deref(), Some("acc-1"));
        assert_eq!(visible_limit, MODEL_PICKER_MAX_VISIBLE);

        // Show-more advances the page limit by 50 each activation.
        visible_limit = next_account_catalog_limit(visible_limit);
        visible_limit = next_account_catalog_limit(visible_limit);
        assert_eq!(visible_limit, MODEL_PICKER_MAX_VISIBLE * 3);

        // Re-selecting the same account does not reset pagination.
        assert!(!apply_models_account_selection(
            &mut selected,
            &mut visible_limit,
            Some("acc-1".to_string()),
        ));
        assert_eq!(visible_limit, MODEL_PICKER_MAX_VISIBLE * 3);

        // Switching to a different account resets pagination back to 50.
        assert!(apply_models_account_selection(
            &mut selected,
            &mut visible_limit,
            Some("acc-2".to_string()),
        ));
        assert_eq!(selected.as_deref(), Some("acc-2"));
        assert_eq!(visible_limit, MODEL_PICKER_MAX_VISIBLE);

        // Paginate again, then exit via Escape (None) and confirm reset back to 50.
        visible_limit = next_account_catalog_limit(visible_limit);
        assert_eq!(visible_limit, MODEL_PICKER_MAX_VISIBLE * 2);
        assert!(apply_models_account_selection(
            &mut selected,
            &mut visible_limit,
            None,
        ));
        assert_eq!(selected, None);
        assert_eq!(visible_limit, MODEL_PICKER_MAX_VISIBLE);
    }

    #[test]
    fn account_catalog_i18n_keys_localize_show_more_and_search_placeholder() {
        for lang in [crate::i18n::Lang::PtBr, crate::i18n::Lang::En] {
            let l = L(lang);
            let ph = l.t("ui.models_search_placeholder");
            assert_ne!(ph, "ui.models_search_placeholder");
            assert!(!ph.is_empty());

            let remaining = l.f("ui.models_remaining", &[("n", "42")]);
            assert!(remaining.contains("42"));
            assert!(!remaining.contains('{') && !remaining.contains('}'));
            assert!(
                !remaining.to_lowercase().contains("edit")
                    && !remaining.to_lowercase().contains("edite"),
                "ui.models_remaining should not direct users to edit the account: {remaining}"
            );
        }
    }
}
