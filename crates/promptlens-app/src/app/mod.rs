//! View raiz do PromptLens: uma janela, um `AppState`, dois layouts (flutuante e completo).
//!
//! Alternar o modo só redimensiona a janela e troca a função de desenho: o composer, os anexos,
//! o contexto marcado, o desfazer e o resultado vivem em `AppState`/`Inputs` e não são recriados.

use crate::i18n::L;
use crate::markdown::{self, IncrementalMarkdown, ParsedMarkdown};
use crate::state::{AppState, Mode, Phase, QuickSel, StateEvent};
use crate::theme::{FLOATING_SIZE, Fonts};
use crate::views::improve::comparison::{self, DiffResult};
use gpui::{
    AppContext, Context, Entity, FocusHandle, FollowMode, ListAlignment, ListState, Pixels, Point,
    ScrollHandle, SharedString, Subscription, Task, Window, point, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use promptlens_core::quick::QuickScopeFilter;
use promptlens_core::storage::{Storage, load_session_draft};
use promptlens_platform::traits::{Notifier as _, TerminalLauncher as _};
use promptlens_platform::windows::WindowsPasteBack;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

mod appearance;
mod composer;
mod confirm_lock;
mod focus_mode;
mod mini_mode;
mod platform;
mod popover_keys;
#[cfg(test)]
mod tests;
mod types;
mod window;

use self::types::*;
pub use platform::{
    FolderEdit, FolderEditSnapshot, HotkeyRebindError, HotkeyStatus, Inputs, ModalFocusTarget,
    PasteKind, PasteReopenRequest, Pop, QuickEdit, QuickEditSnapshot, RuleEdit, StartupWarning,
    StructEdit, active_hotkey, capture_selection_enabled, install_paste_reopen_channel,
    install_rebind_channel, install_tray_label_channel, push_startup_warning, request_rebind,
    set_active_hotkey, set_capture_selection, take_startup_warnings, tray_labels,
    update_tray_labels,
};
pub use types::{
    FocusRegistry, bind_keys, clear_delivered_redacted_files, clear_session_snapshot,
    floating_height, mode_size, take_session_snapshot,
};
pub use window::{
    clipboard_image, close_window, focus_editor, framed_input, framed_input_state, trim_when_idle,
};

const STREAM_LIST_OVERDRAW: f32 = 240.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StreamListSync {
    enhance_gen: u64,
    block_count: usize,
    text_len: usize,
}

type MarkdownCache = RefCell<IncrementalMarkdown>;
type DiffCache = RefCell<Option<(String, String, Rc<DiffResult>)>>;

pub struct PromptLens {
    pub st: Entity<AppState>,
    pub inp: Inputs,
    pub previous: WindowsPasteBack,
    pub pop: Option<Pop>,
    pub pop_anchor: Option<Point<Pixels>>,
    pub style_query: String,
    pub quick_pop_scope: QuickScopeFilter,
    pub quick_form: Option<crate::views::quick::PendingForm>,
    pub compare_previous: bool,
    pub comparing: bool,
    pub filters_open: bool,
    pub context_strip_expanded: bool,
    pub pop_sel: usize,
    pub overlay_focus: FocusHandle,
    pub root_focus: FocusHandle,
    pub focus: FocusRegistry,
    pub editing_draft: bool,
    pub inspect: bool,
    pub inspect_dropped: bool,
    pub rule_edit: Option<RuleEdit>,
    pub struct_edit: Option<StructEdit>,
    pub quick_edit: Option<QuickEdit>,
    pub folder_edit: Option<FolderEdit>,
    pub rules_scroll: ScrollHandle,
    pub quick_scroll: ScrollHandle,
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
    /// Cache do diff LCS do painel de comparação.
    diff_cache: DiffCache,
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
    _subs: Vec<Subscription>,
}

fn input(
    window: &mut Window,
    cx: &mut Context<PromptLens>,
    placeholder: &str,
) -> Entity<InputState> {
    let placeholder: SharedString = placeholder.to_string().into();
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}

fn textarea(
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
    pub fn new(
        mode: Mode,
        previous: WindowsPasteBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let st = cx.new(|_| {
            let mut s = AppState::new();
            s.mode = mode;
            s
        });
        let lang = L(st.read(cx).lang);
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 6)
                .submit_on_enter(true)
                .placeholder(lang.t("improve.placeholder"))
        });
        let inp = Inputs {
            composer,
            draft: textarea(window, cx, "", (8, 16)),
            followup: input(window, cx, &lang.t("ui.refine_placeholder")),
            project_filter: input(window, cx, &lang.t("ui.projects_search")),
            pin_file_query: input(window, cx, &lang.t("ui.pin_file_placeholder")),
            exclude_glob: input(window, cx, &lang.t("ui.exclude_glob_placeholder")),
            quick_search: input(window, cx, &lang.t("ui.quick_search_placeholder")),
            quick_library_search: input(window, cx, &lang.t("ui.quick_search_placeholder")),
            history_search: input(window, cx, &lang.t("ui.search_history")),
            rule_body: textarea(window, cx, &lang.t("rules.placeholder"), (6, 12)),
            struct_label: input(window, cx, &lang.t("ui.struct_name")),
            struct_sections: textarea(window, cx, "", (6, 12)),
            quick_title: input(window, cx, &lang.t("ui.quick_title_label")),
            quick_text: textarea(window, cx, "", (6, 12)),
            quick_folder: input(window, cx, &lang.t("ui.quick_folder_name")),
            prov_label: input(window, cx, &lang.t("ui.display_name_placeholder")),
            prov_key: cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("sk-…")),
            prov_model: input(window, cx, ""),
            prov_url: input(window, cx, "https://"),
            prov_cmd: input(window, cx, "claude"),
            prov_args: input(window, cx, "--model ..."),
            prov_max_tokens: input(window, cx, "8000"),
            terminal: input(window, cx, "Windows Terminal"),
            editor: input(window, cx, "VS Code"),
            sync_path: input(window, cx, &lang.t("ui.sync_path_placeholder")),
            cli_template: input(window, cx, "aider --message {{prompt}}"),
            timeout_secs: input(window, cx, "60"),
        };
        let fonts = Fonts::cached(cx);
        let mut subs = Vec::new();
        subs.push(cx.observe(&st, |_, _, cx| cx.notify()));
        subs.push(cx.subscribe_in(
            &st,
            window,
            |this, _, event: &StateEvent, window, cx| match event {
                StateEvent::SetComposer(text) => {
                    this.set_composer(text, window, cx);
                    this.reconcile_focus(window, cx);
                }
                StateEvent::Appearance => {
                    this.sync_theme(window, cx);
                    this.sync_placeholders(window, cx);
                }
                StateEvent::Loaded => {
                    this.fill_settings_inputs(window, cx);
                    this.sync_placeholders(window, cx);
                    this.reconcile_mini_collapse(window, cx);
                }
                StateEvent::EnhanceStarted => this.reconcile_focus(window, cx),
                StateEvent::EnhanceFinished => {
                    let succeeded = this.st.read(cx).phase == Phase::Done;
                    if succeeded {
                        this.inp
                            .followup
                            .update(cx, |i, cx| i.set_value(String::new(), window, cx));
                    }
                    this.st.update(cx, |s, _| {
                        if matches!(s.phase, Phase::Done | Phase::Failed { .. }) {
                            s.mini_review_pending = true;
                        }
                    });
                    this.reconcile_mini_collapse(window, cx);
                    this.reconcile_focus(window, cx);
                }
                StateEvent::OpenProviderSetup => {
                    this.open_provider_setup(window, cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.composer,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.draft_delivered = false;
                    this.last_typed = Some(Instant::now());
                    let text = this.composer_text(cx);
                    this.st.update(cx, |s, cx| {
                        if !s.phase.busy() {
                            s.mini_review_pending = false;
                        }
                        s.refresh_context(text, cx);
                    });
                    if !this.mini_hovered {
                        this.reconcile_mini_collapse(window, cx);
                    }
                }
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false,
                } => this.enhance(window, cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.followup,
            window,
            |this, _, event: &InputEvent, _window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false,
                } => this.refine(cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.history_search,
            window,
            |this, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = state.read(cx).value().to_string();
                    this.st.update(cx, |s, cx| {
                        s.history_query = text;
                        s.search_history_debounced(cx);
                    });
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.project_filter,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.pop_sel = 0;
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.pin_file_query,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.pop_sel = 0;
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.quick_search,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.pop_sel = 0;
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.exclude_glob,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if matches!(
                    event,
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false,
                    }
                ) {
                    let pattern = state.read(cx).value().to_string();
                    if !pattern.trim().is_empty() {
                        let prompt = this.composer_text(cx);
                        this.st
                            .update(cx, |s, cx| s.add_exclude_pattern(pattern, prompt, cx));
                        state.update(cx, |i, cx| i.set_value(String::new(), window, cx));
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.quick_library_search,
            window,
            |_this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        // Digitar em um campo apaga o erro inline dele.
        for (field, entity) in [
            ("struct_label", &inp.struct_label),
            ("quick_folder", &inp.quick_folder),
            ("prov_url", &inp.prov_url),
            ("prov_key", &inp.prov_key),
            ("prov_model", &inp.prov_model),
            ("prov_cmd", &inp.prov_cmd),
        ] {
            subs.push(cx.subscribe_in(
                entity,
                window,
                move |this, _, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.clear_field_error(field, cx);
                    }
                },
            ));
        }
        for (field, entity) in [
            ("rule_body", &inp.rule_body),
            ("struct_sections", &inp.struct_sections),
            ("quick_text", &inp.quick_text),
        ] {
            subs.push(cx.subscribe_in(
                entity,
                window,
                move |this, _, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.clear_field_error(field, cx);
                    }
                },
            ));
        }
        subs.push(
            cx.observe_window_appearance(window, |this, window, cx| this.sync_theme(window, cx)),
        );

        let stream_list = ListState::new(0, ListAlignment::Top, px(STREAM_LIST_OVERDRAW));
        stream_list.set_follow_mode(FollowMode::Tail);
        let mut this = Self {
            st: st.clone(),
            inp,
            previous,
            pop: None,
            pop_anchor: None,
            style_query: String::new(),
            quick_pop_scope: QuickScopeFilter::All,
            quick_form: None,
            compare_previous: false,
            comparing: false,
            filters_open: false,
            context_strip_expanded: false,
            pop_sel: 0,
            overlay_focus: cx.focus_handle(),
            root_focus: cx.focus_handle(),
            focus: FocusRegistry::new(),
            editing_draft: false,
            inspect: false,
            inspect_dropped: false,
            rule_edit: None,
            struct_edit: None,
            quick_edit: None,
            folder_edit: None,
            rules_scroll: ScrollHandle::new(),
            quick_scroll: ScrollHandle::new(),
            hotkey_status: None,
            hotkey_rec: None,
            armed: None,
            mini_hovered: false,
            mini_collapse_task: None,
            last_typed: None,
            last_floating_height: FLOATING_SIZE.1,
            paste_in_flight: false,
            draft_delivered: false,
            markdown_cache: RefCell::new(IncrementalMarkdown::new()),
            stream_list,
            stream_list_sync: Cell::new(None),
            diff_cache: RefCell::new(None),
            result_scroll: ScrollHandle::new(),
            last_result_text: None,
            result_scroll_layout_key: None,
            stream_scroll: ScrollHandle::new(),
            stream_auto_follow: true,
            last_stream_gen: 0,
            last_stream_len: 0,
            last_stream_scroll_y: 0.0,
            fonts,
            _subs: subs,
        };
        if let Some(snap) = take_session_snapshot() {
            let composer = snap.composer.clone();
            this.inp
                .composer
                .update(cx, |input, cx| input.set_value(composer, window, cx));
            st.update(cx, |s, _| {
                s.session_hydrated = true;
                s.attachments = snap.attachments;
                s.excluded = snap.excluded;
                s.project = snap.project;
                s.level = snap.level;
                s.quick = snap.quick;
                s.result = snap.result;
                s.phase = snap.phase;
                s.undo = snap.undo;
                s.paste_recovery = snap.paste_recovery;
                s.paste_manual_retry_only = snap.manual_retry_only;
            });
        } else if let Ok(Some(draft)) = load_session_draft(&Storage::default_dir())
            && !draft.composer.trim().is_empty()
        {
            let composer = draft.composer.clone();
            this.inp
                .composer
                .update(cx, |input, cx| input.set_value(composer, window, cx));
            st.update(cx, |s, _| {
                s.session_hydrated = true;
                s.project = draft.project;
                s.level = crate::backend::level_from_str(&draft.context_level);
                s.quick = QuickSel::from_draft_str(&draft.quick_mode);
            });
        }
        let initial_prompt = this.composer_text(cx);
        st.update(cx, |s, cx| s.load(initial_prompt, cx));
        if st.read(cx).loaded {
            this.fill_settings_inputs(window, cx);
            this.sync_placeholders(window, cx);
        }
        this.sync_theme(window, cx);
        apply_min_size(mode, window);
        if mode == Mode::Mini {
            this.enter_mini(window, cx);
        }
        this
    }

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
        self.stream_list.set_follow_mode(FollowMode::Tail);
        self.stream_list_sync.set(Some(next));
    }

    /// Indica se o `result-scroll` tem conteúdo abaixo da dobra visível.
    pub fn result_has_scroll_more(&self) -> bool {
        let max_y = f32::from(self.result_scroll.max_offset().y);
        let offset_y = f32::from(self.result_scroll.offset().y);
        markdown::has_vertical_scroll_more(max_y, offset_y)
    }

    /// Indica se o contêiner de streaming tem conteúdo abaixo da dobra visível.
    pub fn stream_has_scroll_more(&self) -> bool {
        let max_y = f32::from(self.stream_scroll.max_offset().y);
        let offset_y = f32::from(self.stream_scroll.offset().y);
        markdown::has_vertical_scroll_more(max_y, offset_y)
    }

    /// Indica se a lista virtualizada de streaming tem conteúdo abaixo da dobra visível.
    pub fn stream_list_has_scroll_more(&self) -> bool {
        let max_y = f32::from(self.stream_list.max_offset_for_scrollbar().y);
        let offset_y = f32::from(self.stream_list.scroll_px_offset_for_scrollbar().y);
        markdown::has_vertical_scroll_more(max_y, offset_y)
    }

    /// Volta ao final do streaming e retoma o acompanhamento automático de novos tokens.
    pub fn jump_stream_to_latest(&mut self, cx: &mut Context<Self>) {
        self.stream_auto_follow = true;
        self.stream_list.set_follow_mode(FollowMode::Tail);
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
        if let Some((cached_base, cached_text, diff)) = self.diff_cache.borrow().as_ref()
            && cached_base == base
            && cached_text == text
        {
            return diff.clone();
        }
        let diff = Rc::new(comparison::changes(base, text));
        *self.diff_cache.borrow_mut() = Some((base.to_string(), text.to_string(), diff.clone()));
        diff
    }

    /// Atualiza os placeholders dos campos localizados ao carregar ou trocar o idioma.
    pub fn sync_placeholders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = self.st.read(cx).l();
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
        self.inp.quick_title.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_title_label"), window, cx)
        });
        self.inp.quick_folder.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_folder_name"), window, cx)
        });
        self.inp.prov_label.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.display_name_placeholder"), window, cx)
        });
        self.inp.sync_path.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.sync_path_placeholder"), window, cx)
        });
    }
}
