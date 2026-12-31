//! View raiz do PromptLens: uma janela, um `AppState`, dois layouts (flutuante e completo).
//!
//! Alternar o modo só redimensiona a janela e troca a função de desenho: o composer, os anexos,
//! o contexto marcado, o desfazer e o resultado vivem em `AppState`/`Inputs` e não são recriados.

mod appearance;
mod composer;
mod confirm_lock;
mod focus_mode;
mod mini_mode;
mod platform;
mod popover_keys;
mod types;
mod window;

pub(crate) use composer::MentionLookup;
#[cfg(test)]
use composer::{
    inline_triggers_allowed, match_mention_triggers_at, match_mention_triggers_indexed,
};
#[cfg(test)]
use confirm_lock::{
    invalidate_custom_style_edit, invalidate_eval_case_edit, invalidate_folder_edit,
    invalidate_quick_edit, invalidate_rule_edit, invalidate_struct_edit,
};
pub use platform::*;
#[cfg(test)]
use popover_keys::sync_result_list_state;
use popover_keys::{reconcile_stream_follow, should_notify_followup_change};
pub use types::*;
pub use window::*;

use crate::i18n::{L, Lang, trx, tx};
use crate::markdown::{self, IncrementalMarkdown, ParsedMarkdown};
use crate::prefs::MiniAnchor;
use crate::state::{
    AppState, CompareBase, Enhanced, Mode, PasteFailureReason, Phase, QuickSel, RulesTab,
    StateEvent, Tab, UndoEntry,
};
use crate::theme::{
    self, FLOATING_MAX_HEIGHT, FLOATING_SIZE, Fonts, MINI_PEEK_HORIZONTAL_SIZE,
    MINI_PEEK_VERTICAL_SIZE, MINI_SIZE, Palette, WORKBENCH_MIN_SIZE, WORKBENCH_SIZE,
};
use crate::views::area::Areas;
use crate::views::improve::comparison::{self, AbDiffMode, DiffResult};
use crate::views::shared::{CachedPackedContextPreview, ParsedCodePreview, parse_code_preview};
use crate::widgets::Ui;
use crate::windows::{floating, mini, workbench};
use gpui::{
    AnyElement, App, AppContext, ClipboardEntry, ClipboardItem, Context, Entity, ExternalPaths,
    FocusHandle, Focusable, IntoElement, KeyBinding, KeyDownEvent, ListAlignment, ListState,
    ParentElement, PathPromptOptions, Pixels, Point, Render, ScrollHandle, SharedString, Size,
    Styled, Subscription, Task, Window, actions, div, point, prelude::*, px, size,
};
use gpui_component::input::{Input, InputEvent, InputState, TextareaState};
use promptlens_core::attachments::{RedactedFileGuard, SavedAttachment};
use promptlens_core::cli_runner::CliKind;
use promptlens_core::context::{ContextFormat, Level};
use promptlens_core::quick::{QuickScopeFilter, match_inline_triggers_at};
use promptlens_core::skills::export::{DiffLine, line_diff};
use promptlens_core::storage::{
    Project, SecretGuardTarget, SessionDraft, Storage, StorageError, clear_session_draft,
    load_session_draft, save_session_draft,
};
use promptlens_platform::geometry::{permille_to_ratio, point_in_rect};
use promptlens_platform::terminal::{LaunchRequest, LaunchTarget};
use promptlens_platform::traits::{
    HotkeyError, HotkeyParseError, HotkeySpec, Notifier as _, PasteError, PasteMode, PastePolicy,
    TerminalLauncher as _, format_paste_override_apps, resolve_paste_mode_with,
};
use promptlens_platform::windows::{
    ClipboardSnapshot, SnapshotCapture, TrayLabels, WindowsNotifier, WindowsPasteBack,
    WindowsTerminalLauncher, activate_editor, active_monitor, capture_clipboard_snapshot,
    center_window, clipboard_sequence_number, copy_to_clipboard, cursor_pos,
    logical_to_physical_size, paste_keys_released, position_window_dock,
    restore_clipboard_snapshot_if_unchanged, set_mini_drag_snap_enabled, set_window_min_size,
    should_restore_clipboard, take_pending_mini_snap, trim_working_set, window_monitor,
    window_rect,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const STREAM_LIST_OVERDRAW: f32 = 240.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StreamListSync {
    enhance_gen: u64,
    block_count: usize,
    text_len: usize,
}

const DIFF_CACHE_CAPACITY: usize = 4;
const LINE_DIFF_CACHE_CAPACITY: usize = 8;

type MarkdownCache = RefCell<IncrementalMarkdown>;
type DiffCache = RefCell<VecDeque<(String, String, Rc<DiffResult>)>>;
type LineDiffCache = RefCell<VecDeque<(String, String, Rc<Vec<DiffLine>>)>>;

fn cached_diff_in(cache: &DiffCache, base: &str, text: &str) -> Rc<DiffResult> {
    let mut cache = cache.borrow_mut();
    if let Some(pos) = cache
        .iter()
        .position(|(cached_base, cached_text, _)| cached_base == base && cached_text == text)
        && let Some(entry) = cache.remove(pos)
    {
        let diff = entry.2.clone();
        cache.push_back(entry);
        return diff;
    }
    let diff = Rc::new(comparison::changes(base, text));
    if cache.len() >= DIFF_CACHE_CAPACITY {
        cache.pop_front();
    }
    cache.push_back((base.to_string(), text.to_string(), diff.clone()));
    diff
}

fn cached_line_diff_with<F>(
    cache: &LineDiffCache,
    before: &str,
    after: &str,
    compute: F,
) -> Rc<Vec<DiffLine>>
where
    F: FnOnce(&str, &str) -> Vec<DiffLine>,
{
    let mut cache = cache.borrow_mut();
    if let Some(pos) = cache.iter().position(|(cached_before, cached_after, _)| {
        cached_before == before && cached_after == after
    }) && let Some(entry) = cache.remove(pos)
    {
        let diff = Rc::clone(&entry.2);
        cache.push_back(entry);
        return diff;
    }
    let diff = Rc::new(compute(before, after));
    if cache.len() >= LINE_DIFF_CACHE_CAPACITY {
        cache.pop_front();
    }
    cache.push_back((before.to_string(), after.to_string(), Rc::clone(&diff)));
    diff
}

fn cached_line_diff_in(cache: &LineDiffCache, before: &str, after: &str) -> Rc<Vec<DiffLine>> {
    cached_line_diff_with(cache, before, after, line_diff)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PackedContextFingerprint {
    hash: u64,
    active_count: usize,
    total_bytes: usize,
    format: ContextFormat,
    line_numbers: bool,
    token_encoding: promptlens_core::tokens::TokenEncoding,
}

fn packed_context_fingerprint(s: &AppState) -> PackedContextFingerprint {
    let mut hasher = DefaultHasher::new();
    let mut active_count = 0usize;
    let mut total_bytes = 0usize;
    for item in s.context.iter().filter(|c| !s.excluded.contains(&c.id)) {
        active_count += 1;
        total_bytes += item.id.len()
            + item.kind.len()
            + item.label.len()
            + item.note.as_deref().map_or(0, str::len)
            + item.content.len();
        item.id.hash(&mut hasher);
        item.kind.hash(&mut hasher);
        item.label.hash(&mut hasher);
        item.note.as_deref().hash(&mut hasher);
        item.content.hash(&mut hasher);
    }
    active_count.hash(&mut hasher);
    s.context_export_format.hash(&mut hasher);
    s.context_export_line_numbers.hash(&mut hasher);
    let token_encoding = s.token_encoding();
    token_encoding.hash(&mut hasher);
    PackedContextFingerprint {
        hash: hasher.finish(),
        active_count,
        total_bytes,
        format: s.context_export_format,
        line_numbers: s.context_export_line_numbers,
        token_encoding,
    }
}

struct PackedPreviewCacheEntry {
    fingerprint: PackedContextFingerprint,
    snapshot: Rc<CachedPackedContextPreview>,
}

type PackedPreviewCache = RefCell<Option<PackedPreviewCacheEntry>>;

fn cached_packed_context_preview_with<F>(
    cache: &PackedPreviewCache,
    s: &AppState,
    build: F,
) -> Rc<CachedPackedContextPreview>
where
    F: FnOnce(&AppState) -> CachedPackedContextPreview,
{
    let fingerprint = packed_context_fingerprint(s);
    if let Some(entry) = cache.borrow().as_ref()
        && entry.fingerprint == fingerprint
    {
        return Rc::clone(&entry.snapshot);
    }
    let snapshot = Rc::new(build(s));
    *cache.borrow_mut() = Some(PackedPreviewCacheEntry {
        fingerprint,
        snapshot: Rc::clone(&snapshot),
    });
    snapshot
}

fn cached_packed_context_preview_in(
    cache: &PackedPreviewCache,
    s: &AppState,
) -> Rc<CachedPackedContextPreview> {
    cached_packed_context_preview_with(cache, s, |state| {
        let xml = state.packed_context_preview();
        let preview = parse_code_preview(&xml);
        let encoding = state.token_encoding();
        let tokens = promptlens_core::tokens::count_tokens(&xml, encoding);
        let token_tree =
            promptlens_core::context::build_token_tree(&state.active_context_items(), encoding, 0);
        CachedPackedContextPreview {
            xml,
            preview,
            tokens,
            token_tree,
        }
    })
}

fn packed_context_xml_in(cache: &PackedPreviewCache, s: &AppState) -> String {
    if let Some(entry) = cache.borrow().as_ref()
        && entry.fingerprint == packed_context_fingerprint(s)
    {
        return entry.snapshot.xml.clone();
    }
    s.packed_context_preview()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ItemPreviewFingerprint {
    hash: u64,
    id_len: usize,
    content_len: usize,
}

fn item_preview_fingerprint(id: &str, content: &str) -> ItemPreviewFingerprint {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    content.hash(&mut hasher);
    ItemPreviewFingerprint {
        hash: hasher.finish(),
        id_len: id.len(),
        content_len: content.len(),
    }
}

struct ItemPreviewCacheEntry {
    fingerprint: ItemPreviewFingerprint,
    preview: Rc<ParsedCodePreview>,
}

type ItemPreviewCache = RefCell<Option<ItemPreviewCacheEntry>>;

fn cached_item_code_preview_with<F>(
    cache: &ItemPreviewCache,
    id: &str,
    content: &str,
    build: F,
) -> Rc<ParsedCodePreview>
where
    F: FnOnce(&str) -> ParsedCodePreview,
{
    let fingerprint = item_preview_fingerprint(id, content);
    if let Some(entry) = cache.borrow().as_ref()
        && entry.fingerprint == fingerprint
    {
        return Rc::clone(&entry.preview);
    }
    let preview = Rc::new(build(content));
    *cache.borrow_mut() = Some(ItemPreviewCacheEntry {
        fingerprint,
        preview: Rc::clone(&preview),
    });
    preview
}

fn cached_item_code_preview_in(
    cache: &ItemPreviewCache,
    id: &str,
    content: &str,
) -> Rc<ParsedCodePreview> {
    cached_item_code_preview_with(cache, id, content, parse_code_preview)
}

pub struct PromptLens {
    pub st: Entity<AppState>,
    pub inp: Inputs,
    pub previous: WindowsPasteBack,
    pub pop: Option<Pop>,
    pub pop_anchor: Option<Point<Pixels>>,
    pub style_query: String,
    pub quick_pop_scope: QuickScopeFilter,
    pub quick_form: Option<crate::views::quick::PendingForm>,
    /// ID de Quick Prompt disparado por gatilho externo aguardando carregamento inicial para abrir o overlay.
    pub pending_external_trigger: Option<String>,
    pub inline_triggers: InlineTriggerState,
    pub comparing: bool,
    pub ab_panel_open: bool,
    pub ab_assert_forbidden_error: Option<String>,
    /// Skill que o botão principal do editor vai começar.
    pub agent_skill: Option<String>,
    /// Conta aberta na área Modelos.
    pub models_account: Option<String>,
    /// Limite atual de modelos visíveis no catálogo da conta aberta em Modelos.
    pub models_account_visible_limit: usize,
    pub ab_diff_mode: AbDiffMode,
    pub history_diff: bool,
    pub filters_open: bool,
    pub context_strip_expanded: bool,
    pub preview_context_id: Option<String>,
    pub preview_context_payload: bool,
    pub show_omitted_context: bool,
    pub show_token_tree: bool,
    pub show_budget_popover: bool,
    pub collapsed_token_dirs: std::collections::HashSet<String>,
    pub token_tree_min_tokens: usize,
    pub inspect_pre_send_secrets: bool,
    pub pop_sel: usize,
    pub overlay_focus: FocusHandle,
    pub root_focus: FocusHandle,
    pub focus: FocusRegistry,
    pub editing_draft: bool,
    pub inspect: bool,
    pub inspect_dropped: bool,
    pub rule_edit: Option<RuleEdit>,
    pub struct_edit: Option<StructEdit>,
    pub eval_case_edit: Option<EvalCaseEdit>,
    pub show_prompt_preview: bool,
    pub quick_edit: Option<QuickEdit>,
    pub folder_edit: Option<FolderEdit>,
    pub custom_style_edit: Option<CustomStyleEdit>,
    pub rules_scroll: ScrollHandle,
    pub quick_scroll: ScrollHandle,
    pub settings_scroll: ScrollHandle,
    pub modal_model_scroll: ScrollHandle,
    pub pop_scroll: ScrollHandle,
    pub inline_trigger_scroll: ScrollHandle,
    /// Chave i18n do erro inline do campo de timeout nas Configurações (`None` = válido).
    pub timeout_error: Option<&'static str>,
    pub improve_scroll: ScrollHandle,
    improve_scroll_tracker: crate::views::improve::StackedScrollTracker,
    /// Resultado da última tentativa de trocar o atalho global (`None` = mostra o que está ativo).
    pub hotkey_status: Option<HotkeyStatus>,
    /// Enquanto existe, o gravador de atalho consome as teclas (ver `views::settings`).
    pub hotkey_rec: Option<Subscription>,
    /// Ação de alto impacto "armada" pelo 1º clique (trava de 2 cliques, D13).
    pub armed: Option<String>,
    /// Modo Mini: último `is_window_hovered` visto no desenho (detecta entrada e saída do cursor).
    mini_hovered: bool,
    /// Modo Mini: timer único (one-shot) agendado quando o cursor sai da janela; zero polling em repouso.
    mini_collapse_task: Option<Task<()>>,
    /// Última digitação no composer (o auto-ocultar espera ~1,5 s de silêncio).
    last_typed: Option<Instant>,
    /// Última altura aplicada ao Modo Flutuante (evita redimensionamentos repetidos).
    last_floating_height: f32,
    /// Evita colagens concorrentes enquanto leitura/escrita de clipboard roda em background.
    paste_in_flight: bool,
    /// Marca quando o prompt atual já foi entregue (copiado/disparado), evitando regravar o rascunho ao fechar.
    draft_delivered: bool,
    /// Cache do markdown já analisado do resultado atual (independe de tema).
    markdown_cache: MarkdownCache,
    /// Lista virtualizada dos blocos de markdown durante o streaming ativo.
    pub stream_list: ListState,
    /// Último estado sincronizado em `stream_list` para splices incrementais ou reset.
    stream_list_sync: Cell<Option<StreamListSync>>,
    /// Lista virtualizada dos blocos de markdown do resultado concluído.
    pub result_list: ListState,
    /// Última contagem de blocos sincronizada em `result_list`.
    result_list_sync: Cell<Option<usize>>,
    /// Último estado não vazio do campo de refinamento para evitar redesenhos redundantes.
    followup_has_text: bool,
    /// Cache do diff LCS do painel de comparação.
    diff_cache: DiffCache,
    /// Cache LRU limitado de `line_diff` compartilhado entre prévia de escopo e entrevistas.
    line_diff_cache: LineDiffCache,
    /// Cache lazy do XML `<project_context>` e das linhas pré-analisadas do preview empacotado.
    packed_preview_cache: PackedPreviewCache,
    /// Cache lazy das linhas pré-analisadas do preview de um item individual de contexto.
    item_preview_cache: ItemPreviewCache,
    /// Cache lazy dos modelos filtrados e ranqueados do modal de provedor.
    model_picker_cache: crate::views::models::ModelPickerCache,
    /// Cache lazy dos modelos filtrados e ranqueados da coluna de conta em Modelos.
    account_model_picker_cache: crate::views::models::ModelPickerCache,
    /// Handle persistente do `result-scroll` para medir overflow real do preview.
    pub result_scroll: ScrollHandle,
    /// Último texto de resultado renderizado (reseta rolagem quando muda).
    last_result_text: Option<String>,
    /// Último contexto de layout do `result-scroll` para atualizar o indicador após o prepaint.
    result_scroll_layout_key: Option<(Mode, bool, i32, i32)>,
    /// Handle persistente do streaming (`#stream-scroll` / `#mini-status`).
    pub stream_scroll: ScrollHandle,
    /// Segue automaticamente novos tokens enquanto o usuário não rolar para cima.
    pub stream_auto_follow: bool,
    /// Geração do último streaming acompanhado (reseta rolagem ao iniciar novo pedido).
    last_stream_gen: u64,
    /// Tamanho do último texto de streaming renderizado (detecta novos deltas e `Reset`).
    last_stream_len: usize,
    /// Último `offset().y` observado no `stream_scroll` para distinguir rolagem do usuário.
    last_stream_scroll_y: f32,
    pub fonts: Fonts,
    /// Campos e escolhas das áreas de agentes.
    pub areas: Areas,
    _subs: Vec<Subscription>,
}

pub(crate) fn input(
    window: &mut Window,
    cx: &mut Context<PromptLens>,
    placeholder: &str,
) -> Entity<InputState> {
    let placeholder: SharedString = placeholder.to_string().into();
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}

pub(crate) fn textarea(
    window: &mut Window,
    cx: &mut Context<PromptLens>,
    placeholder: &str,
    rows: (usize, usize),
) -> Entity<TextareaState> {
    let placeholder: SharedString = placeholder.to_string().into();
    cx.new(|cx| {
        TextareaState::new(window, cx)
            .auto_grow(rows.0, rows.1)
            .placeholder(placeholder)
    })
}

impl PromptLens {
    pub fn cached_markdown(&self, text: &str) -> Rc<ParsedMarkdown> {
        self.markdown_cache.borrow_mut().update(text)
    }

    /// Sincroniza `stream_list` com os blocos atuais do streaming (`block_count` + barra do cursor).
    ///
    /// Faz `splice` incremental quando o streaming cresce dentro da mesma geração e `reset` quando
    /// `enhance_gen` muda, o texto é reiniciado (`StreamEvent::Reset`) ou o número de blocos diminui.
    pub fn sync_stream_list(&self, enhance_gen: u64, block_count: usize, text_len: usize) {
        let expected_items = block_count + 1;
        let next = StreamListSync {
            enhance_gen,
            block_count,
            text_len,
        };
        let current_items = self.stream_list.item_count();
        if let Some(prev) = self.stream_list_sync.get() {
            if prev == next && current_items == expected_items {
                return;
            }
            if prev.enhance_gen == enhance_gen
                && block_count >= prev.block_count
                && text_len >= prev.text_len
                && current_items == prev.block_count + 1
            {
                let old_start = prev.block_count.saturating_sub(1);
                self.stream_list
                    .splice(old_start..current_items, expected_items - old_start);
                self.stream_list_sync.set(Some(next));
                return;
            }
        }
        self.stream_list.reset(expected_items);
        self.stream_list_sync.set(Some(next));
    }

    /// Indica se o contêiner de streaming tem conteúdo abaixo da dobra visível.
    pub fn stream_has_scroll_more(&self) -> bool {
        let max_y = f32::from(self.stream_scroll.max_offset().y);
        let offset_y = f32::from(self.stream_scroll.offset().y);
        markdown::has_vertical_scroll_more(max_y, offset_y)
    }

    /// Volta ao final do streaming e retoma o acompanhamento automático de novos tokens.
    pub fn jump_stream_to_latest(&mut self, cx: &mut Context<Self>) {
        self.stream_auto_follow = true;
        let max_y = f32::from(self.stream_scroll.max_offset().y);
        if max_y > 0.0 {
            self.stream_scroll.set_offset(point(px(0.), px(-max_y)));
            self.last_stream_scroll_y = -max_y;
        } else {
            self.last_stream_scroll_y = f32::from(self.stream_scroll.offset().y);
        }
        cx.notify();
    }

    pub fn cached_diff(&self, base: &str, text: &str) -> Rc<DiffResult> {
        cached_diff_in(&self.diff_cache, base, text)
    }

    pub fn cached_line_diff(&self, before: &str, after: &str) -> Rc<Vec<DiffLine>> {
        cached_line_diff_in(&self.line_diff_cache, before, after)
    }

    pub fn cached_packed_context_preview(&self, s: &AppState) -> Rc<CachedPackedContextPreview> {
        cached_packed_context_preview_in(&self.packed_preview_cache, s)
    }

    pub fn packed_context_xml(&self, s: &AppState) -> String {
        packed_context_xml_in(&self.packed_preview_cache, s)
    }

    pub fn cached_item_code_preview(&self, id: &str, content: &str) -> Rc<ParsedCodePreview> {
        cached_item_code_preview_in(&self.item_preview_cache, id, content)
    }

    pub fn cached_ranked_models(
        &self,
        models_revision: u64,
        models: &[promptlens_core::providers::ModelInfo],
        query: &str,
        active_model: &str,
        preset_default: &str,
    ) -> Rc<crate::views::models::CachedRankedModels> {
        crate::views::models::cached_ranked_models_in(
            &self.model_picker_cache,
            models_revision,
            models,
            query,
            active_model,
            preset_default,
        )
    }

    pub fn clear_model_picker_cache(&self) {
        self.model_picker_cache.borrow_mut().take();
    }

    pub fn cached_account_ranked_models(
        &self,
        models_revision: u64,
        models: &[promptlens_core::providers::ModelInfo],
        query: &str,
        active_model: &str,
        preset_default: &str,
        max_visible: usize,
    ) -> Rc<crate::views::models::CachedRankedModels> {
        crate::views::models::cached_ranked_models_with_limit_in(
            &self.account_model_picker_cache,
            models_revision,
            models,
            query,
            active_model,
            preset_default,
            max_visible,
        )
    }

    pub fn clear_account_model_picker_cache(&self) {
        self.account_model_picker_cache.borrow_mut().take();
    }

    /// Limpa o filtro de busca e volta a paginação do catálogo da conta para o limite inicial.
    pub fn reset_models_account_catalog_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.models_account_visible_limit = crate::views::models::MODEL_PICKER_MAX_VISIBLE;
        if !self.inp.account_model_search.read(cx).value().is_empty() {
            self.inp
                .account_model_search
                .update(cx, |i, cx| i.set_value(String::new(), window, cx));
        }
    }

    /// Seleciona ou fecha a conta aberta na área Modelos, reiniciando busca e paginação ao trocar.
    pub fn select_models_account(
        &mut self,
        account: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::views::models::apply_models_account_selection(
            &mut self.models_account,
            &mut self.models_account_visible_limit,
            account,
        ) {
            self.clear_account_model_picker_cache();
            self.reset_models_account_catalog_view(window, cx);
            cx.notify();
        }
    }

    /// Revela mais uma página de modelos no catálogo da conta aberta em Modelos.
    pub fn show_more_models_account(&mut self, cx: &mut Context<Self>) {
        self.models_account_visible_limit =
            crate::views::models::next_account_catalog_limit(self.models_account_visible_limit);
        cx.notify();
    }

    /// Atualiza os placeholders dos campos localizados ao carregar ou trocar o idioma.
    pub fn sync_placeholders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = self.st.read(cx).l();
        self.areas.set_placeholders(l, window, cx);
        self.inp.composer.update(cx, |i, cx| {
            i.set_placeholder(l.t("improve.placeholder"), window, cx)
        });
        self.inp.followup.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.refine_placeholder"), window, cx)
        });
        self.inp.project_filter.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.projects_search"), window, cx)
        });
        self.inp.pin_file_query.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.pin_file_placeholder"), window, cx)
        });
        self.inp.exclude_glob.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.exclude_glob_placeholder"), window, cx)
        });
        self.inp.custom_token_budget.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.token_budget_placeholder"), window, cx)
        });
        self.inp.quick_search.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_search_placeholder"), window, cx)
        });
        self.inp.quick_library_search.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_search_placeholder"), window, cx)
        });
        self.inp.history_search.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.search_history"), window, cx)
        });
        self.inp.rule_body.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.placeholder"), window, cx)
        });
        self.inp.struct_label.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.struct_name"), window, cx)
        });
        self.inp.eval_case_request.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_case_request_ph"), window, cx)
        });
        self.inp.eval_case_must_keep.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_case_terms_ph"), window, cx)
        });
        self.inp.eval_case_forbidden.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_case_regex_ph"), window, cx)
        });
        self.inp.eval_case_lead_cmd.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_case_cmd_ph"), window, cx)
        });
        self.inp.eval_case_language.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_case_lang_ph"), window, cx)
        });
        self.inp.eval_case_max_chars.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_case_max_ph"), window, cx)
        });
        self.inp.eval_case_out_contains.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_out_contains_ph"), window, cx)
        });
        self.inp.eval_case_out_forbidden.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_out_forbidden_ph"), window, cx)
        });
        self.inp.eval_case_out_sections.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_out_sections_ph"), window, cx)
        });
        self.inp.eval_case_out_max_chars.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_case_max_ph"), window, cx)
        });
        self.inp.eval_case_out_max_latency.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.eval_out_max_latency_ph"), window, cx)
        });
        self.inp.ab_assert_contains.update(cx, |i, cx| {
            i.set_placeholder(l.t("improve.ab_assert_contains_ph"), window, cx)
        });
        self.inp.ab_assert_forbidden.update(cx, |i, cx| {
            i.set_placeholder(l.t("improve.ab_assert_forbidden_ph"), window, cx)
        });
        self.inp.ab_assert_max_chars.update(cx, |i, cx| {
            i.set_placeholder(l.t("improve.ab_assert_max_chars_ph"), window, cx)
        });
        self.inp.ab_assert_max_latency.update(cx, |i, cx| {
            i.set_placeholder(l.t("improve.ab_assert_max_ms_ph"), window, cx)
        });
        self.inp.quick_title.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_title_label"), window, cx)
        });
        let quick_trigger_ph = if self
            .quick_edit
            .as_ref()
            .is_some_and(|e| e.trigger_mode.is_regex())
        {
            l.t("ui.quick_trigger_regex_placeholder")
        } else {
            l.t("ui.quick_trigger_placeholder")
        };
        self.inp
            .quick_trigger
            .update(cx, |i, cx| i.set_placeholder(quick_trigger_ph, window, cx));
        self.inp.quick_include_apps.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_app_filter_placeholder"), window, cx)
        });
        self.inp.quick_exclude_apps.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_app_filter_placeholder"), window, cx)
        });
        self.inp.quick_folder.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_folder_name"), window, cx)
        });
        self.inp.quick_folder_include_apps.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_app_filter_placeholder"), window, cx)
        });
        self.inp.quick_folder_exclude_apps.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_app_filter_placeholder"), window, cx)
        });
        self.inp.prov_label.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.display_name_placeholder"), window, cx)
        });
        self.inp.prov_model_search.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.model_search_placeholder"), window, cx)
        });
        self.inp.account_model_search.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.models_search_placeholder"), window, cx)
        });
        self.inp.sync_path.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.sync_path_placeholder"), window, cx)
        });
        self.inp.paste_ctrl_shift_apps.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.paste_custom_apps_placeholder"), window, cx)
        });
        self.inp.trigger_blocked_apps.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.trigger_blocked_apps_placeholder"), window, cx)
        });
        self.inp.custom_style_name.update(cx, |i, cx| {
            i.set_placeholder(l.t("style.custom_name_placeholder"), window, cx)
        });
        self.inp.custom_style_instructions.update(cx, |i, cx| {
            i.set_placeholder(l.t("style.custom_instructions_placeholder"), window, cx)
        });
    }

    // ---------------------------------------------------------------------------------------
    // Tema
}

impl Focusable for PromptLens {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.root_focus.clone()
    }
}

impl Render for PromptLens {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame();
        crate::widgets::begin_spoken_frame();
        let modal_open = self.quick_form.is_some() || {
            let s = self.st.read(cx);
            s.mode == Mode::Workbench && s.draft.is_some()
        };
        crate::widgets::set_modal_open(modal_open);
        crate::widgets::sync_revealed_focus(window, cx);
        let ui = self.ui(window, cx);
        let (
            mode,
            tab,
            enhance_gen,
            stacked_kind,
            stacked_target_h,
            notice,
            target_floating_h,
            result_changed,
            stream_info,
        ) = {
            let s = self.st.read(cx);
            let current_result = s.result.as_ref().map(|r| r.text.as_str());
            let changed = if current_result != self.last_result_text.as_deref() {
                self.last_result_text = current_result.map(str::to_string);
                self.result_scroll.set_offset(point(px(0.), px(0.)));
                self.result_list.reset(0);
                self.result_list_sync.set(None);
                true
            } else {
                false
            };
            let stream_info = (s.phase == Phase::Calling)
                .then(|| s.stream.as_ref().map(|st| (s.enhance_gen, st.text.len())))
                .flatten();
            let stacked_kind = s.stacked_phase_kind();
            let ab_bar_visible = crate::views::improve::show_ab_pair_bar(
                crate::views::improve::has_ab_models(s),
                self.ab_panel_open,
                s.ab_compare.is_some(),
            );
            let stacked_target_h =
                crate::views::improve::stacked_left_target_height(ab_bar_visible);
            (
                s.mode,
                s.tab,
                s.enhance_gen,
                stacked_kind,
                stacked_target_h,
                s.notice.clone(),
                (s.mode == Mode::Floating).then(|| {
                    let base = floating_height(s, self.composer_lines(cx));
                    if self.has_active_inline_triggers(cx) {
                        (base + 140.0).min(FLOATING_MAX_HEIGHT)
                    } else {
                        base
                    }
                }),
                changed,
                stream_info,
            )
        };
        let mut schedule_next_frame = false;
        let is_stacked_improve = mode == Mode::Workbench
            && tab == Tab::Improve
            && f32::from(window.viewport_size().width) < crate::views::improve::STACKED_BREAKPOINT;
        let improve_offset_y = f32::from(self.improve_scroll.offset().y);
        let improve_max_y = f32::from(self.improve_scroll.max_offset().y);
        let (improve_target_y, improve_next_frame) = self.improve_scroll_tracker.reconcile(
            is_stacked_improve,
            enhance_gen,
            stacked_kind,
            result_changed,
            crate::views::improve::StackedScrollBounds {
                offset_y: improve_offset_y,
                max_offset_y: improve_max_y,
                target_height: stacked_target_h,
            },
        );
        if let Some(y) = improve_target_y {
            self.improve_scroll.set_offset(point(px(0.), px(y)));
        }
        if improve_next_frame {
            schedule_next_frame = true;
        }
        if let Some((stream_gen, stream_len)) = stream_info {
            if stream_gen != self.last_stream_gen || stream_len < self.last_stream_len {
                self.last_stream_gen = stream_gen;
                self.last_stream_len = stream_len;
                self.stream_auto_follow = true;
                self.stream_scroll.set_offset(point(px(0.), px(0.)));
                self.last_stream_scroll_y = 0.0;
                if stream_len > 0 {
                    schedule_next_frame = true;
                }
            } else {
                let text_grew = stream_len > self.last_stream_len;
                self.last_stream_len = stream_len;
                let max_y = f32::from(self.stream_scroll.max_offset().y);
                let offset_y = f32::from(self.stream_scroll.offset().y);
                let (next_follow, target_y) = reconcile_stream_follow(
                    self.stream_auto_follow,
                    max_y,
                    offset_y,
                    self.last_stream_scroll_y,
                );
                self.stream_auto_follow = next_follow;
                if let Some(y) = target_y {
                    self.stream_scroll.set_offset(point(px(0.), px(y)));
                    self.last_stream_scroll_y = y;
                } else {
                    self.last_stream_scroll_y = offset_y;
                }
                if text_grew && self.stream_auto_follow {
                    schedule_next_frame = true;
                }
            }
        } else {
            self.stream_auto_follow = true;
            self.last_stream_len = 0;
            self.last_stream_scroll_y = 0.0;
        }
        let bounds = window.bounds().size;
        let layout_key = (
            mode,
            self.editing_draft,
            f32::from(bounds.width).round() as i32,
            f32::from(bounds.height).round() as i32,
        );
        if result_changed
            || schedule_next_frame
            || self.result_scroll_layout_key != Some(layout_key)
        {
            self.result_scroll_layout_key = Some(layout_key);
            let view_id = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(view_id));
        }
        if let Some(h) = target_floating_h
            && (h - self.last_floating_height).abs() >= 1.0
        {
            self.last_floating_height = h;
            window.resize(size(px(FLOATING_SIZE.0), px(h)));
        }
        // No Windows o GPUI não emite `MouseExited` ao sair da janela, então `on_hover(false)` não
        // dispara; `WM_MOUSELEAVE` só atualiza `is_window_hovered` e redesenha.
        if mode == Mode::Mini {
            if let Some((anchor, pos)) = take_pending_mini_snap() {
                self.st.update(cx, |s, cx| {
                    s.prefs
                        .set_mini_anchor(MiniAnchor::from_platform(anchor), pos);
                    s.save_prefs(cx);
                    cx.notify();
                });
            }
            let hovered = window.is_window_hovered();
            if hovered != self.mini_hovered {
                self.on_mini_hover(hovered, window, cx);
            }
        }
        let p = ui.p;
        let body: AnyElement = match mode {
            Mode::Floating => floating::render(self, &ui, window, cx),
            Mode::Workbench => workbench::render(self, &ui, window, cx),
            Mode::Mini => mini::render(self, &ui, window, cx),
        };
        let quick_form = crate::widgets::in_modal(|| {
            crate::views::quick::form_overlay(self, &ui, window.viewport_size(), cx)
        });
        self.focus.prune();
        div()
            .id("promptlens-root")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(p.surface())
            .text_color(p.text())
            .font_family(self.fonts.ui.clone())
            .text_size(px(theme::TEXT_BODY))
            .key_context("PromptLens")
            .track_focus(&self.root_focus)
            .capture_action(cx.listener(|this, _: &CloseToTray, window, cx| {
                if this.focus_scope(cx) != FocusScope::HotkeyRecorder {
                    this.on_escape(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &PasteToPrevious, window, cx| {
                let (mode, tab) = {
                    let s = this.st.read(cx);
                    (s.mode, s.tab)
                };
                let scope = this.focus_scope(cx);
                if can_paste_to_previous(scope, mode, tab) {
                    this.paste_back(window, cx);
                } else if mode == Mode::Workbench
                    && tab.is_agent_area()
                    && scope.allows_window_shortcuts()
                {
                    this.confirm_area(tab, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleSkills, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Skills, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleProjects, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Projects, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleQuickPrompts, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    if this.st.read(cx).mini_collapsed {
                        this.mini_expand(window, cx);
                    }
                    this.open_pop(Pop::QuickPrompts, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleStyles, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Style, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleLevel, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Level, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &AddFolder, window, cx| {
                if this.focus_scope(cx).allows_window_shortcuts() {
                    this.pick_folder(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &OpenTerminal, _window, cx| {
                if !this.focus_scope(cx).allows_window_shortcuts() {
                    return;
                }
                if this.confirm_click("cli-key", cx) {
                    this.launch_cli(None, cx);
                } else {
                    let text = L(this.st.read(cx).lang)
                        .t("ui.confirm_launch_key")
                        .to_string();
                    this.st.update(cx, |s, cx| s.notify_user(text, cx));
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleMode, window, cx| {
                if this.focus_scope(cx).allows_window_shortcuts() {
                    this.toggle_mode(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &RetryEnhance, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    let s = this.st.read(cx);
                    if s.phase.busy() {
                        return;
                    }
                    let has_visible = s.has_visible_result();
                    if has_visible {
                        this.regenerate(cx);
                    } else {
                        this.enhance(window, cx);
                    }
                }
            }))
            .capture_action(cx.listener(|this, _: &SwitchModel, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Model, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &Slot1, window, cx| {
                this.run_slot_shortcut(1, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot2, window, cx| {
                this.run_slot_shortcut(2, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot3, window, cx| {
                this.run_slot_shortcut(3, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot4, window, cx| {
                this.run_slot_shortcut(4, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot5, window, cx| {
                this.run_slot_shortcut(5, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot6, window, cx| {
                this.run_slot_shortcut(6, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot7, window, cx| {
                this.run_slot_shortcut(7, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot8, window, cx| {
                this.run_slot_shortcut(8, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend1, window, cx| {
                this.run_slot_shortcut(1, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend2, window, cx| {
                this.run_slot_shortcut(2, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend3, window, cx| {
                this.run_slot_shortcut(3, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend4, window, cx| {
                this.run_slot_shortcut(4, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend5, window, cx| {
                this.run_slot_shortcut(5, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend6, window, cx| {
                this.run_slot_shortcut(6, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend7, window, cx| {
                this.run_slot_shortcut(7, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend8, window, cx| {
                this.run_slot_shortcut(8, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab1, window, cx| {
                this.switch_workbench_tab(Tab::Improve, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab2, window, cx| {
                this.switch_workbench_tab(Tab::Quick, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab3, window, cx| {
                this.switch_workbench_tab(Tab::Models, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab4, window, cx| {
                this.switch_workbench_tab(Tab::Rules, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab5, window, cx| {
                this.switch_workbench_tab(Tab::History, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab6, window, cx| {
                this.switch_workbench_tab(Tab::Settings, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab7, window, cx| {
                this.switch_workbench_tab(Tab::Agent, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab8, window, cx| {
                this.switch_workbench_tab(Tab::Skills, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab9, window, cx| {
                this.switch_workbench_tab(Tab::Swarm, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab0, window, cx| {
                this.switch_workbench_tab(Tab::Projects, window, cx)
            }))
            .child(body)
            .children(quick_form)
            .when_some(notice, |root, text| {
                root.child(
                    div()
                        .absolute()
                        .bottom(px(14.))
                        .left_0()
                        .right_0()
                        .px(px(14.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .min_w_0()
                                .max_w(px(560.))
                                .px(px(12.))
                                .py(px(7.))
                                .rounded(px(theme::RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.card())
                                .shadow_lg()
                                .text_size(px(theme::TEXT_SMALL))
                                .text_color(p.text())
                                .child(crate::widgets::spoken(text)),
                        ),
                )
            })
    }
}

// -------------------------------------------------------------------------------------------
// Janela: foco, fechar e colar de volta (P0, preservado)
// -------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests;
