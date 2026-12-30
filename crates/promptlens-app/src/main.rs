#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod agents;
mod app;
mod backend;
mod cache;
mod engine;
mod expander;
mod i18n;
mod markdown;
mod prefs;
mod state;
mod theme;
mod views;
mod widgets;
mod windows;

use app::{
    ExpanderSync, PasteKind, PasteReopenRequest, PromptLens, StartupWarning, bind_keys,
    capture_selection_enabled, clear_delivered_redacted_files, clear_session_snapshot,
    close_window, focus_editor, install_expander_sync_channel, install_paste_reopen_channel,
    install_rebind_channel, install_tray_label_channel, mode_size, push_startup_warning,
    set_active_hotkey, set_capture_selection, tray_labels_for, trim_when_idle, update_tray_labels,
};
use async_channel::Sender;
use gpui::{
    App, AsyncApp, Bounds, DisplayId, QuitMode, TitlebarOptions, WindowBounds, WindowHandle,
    WindowOptions, prelude::*,
};
use gpui_component::Root;
use promptlens_platform::{
    selection::SELECTION_CAPTURE_OPEN_BUDGET,
    traits::HotkeySpec,
    windows::{
        DesktopEvent, SingleInstance, SingleInstanceStatus, WindowsHotkey, WindowsPasteBack,
        WindowsTray, active_monitor,
    },
};
use state::Mode;
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

struct ComponentsInitialized;
impl gpui::Global for ComponentsInitialized {}

struct BenchProbe {
    started: Instant,
    frame: Sender<Option<f64>>,
    loaded: Sender<Option<f64>>,
}

fn open_window(
    cx: &mut App,
    mode: Mode,
    previous: WindowsPasteBack,
    selection: Option<String>,
    benchmark: Option<BenchProbe>,
) -> gpui::Task<gpui::Result<WindowHandle<Root>>> {
    if !cx.has_global::<ComponentsInitialized>() {
        gpui_component::init(cx);
        bind_keys(cx);
        cx.set_global(ComponentsInitialized);
    }
    let display_id = active_monitor(previous.previous().0 as isize, 0)
        .ok()
        .and_then(|monitor| monitor.display_id())
        .map(DisplayId::new);
    let bounds = Bounds::centered(display_id, mode_size(mode), cx);
    cx.open_window(
        WindowOptions {
            display_id,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // Sem a barra nativa: o cabeçalho do PromptLens desenha título, arrasto e controles,
            // e o Windows mantém resize, snap e sombra.
            titlebar: Some(TitlebarOptions {
                title: Some("PromptLens".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title("PromptLens");
            focus_editor(window, cx);
            let bench_loaded = if let Some(probe) = benchmark {
                let started = probe.started;
                let finished = probe.frame;
                // GPUI calls on_next_frame before drawing/presenting. The second
                // callback runs after the first frame has been submitted to D3D.
                window.on_next_frame(move |window, _| {
                    window.on_next_frame(move |_, _| {
                        let _ = finished.try_send(Some(started.elapsed().as_secs_f64() * 1_000.));
                    });
                });
                Some((started, probe.loaded))
            } else {
                None
            };
            let view = cx.new(|cx| {
                let mut view = PromptLens::new(mode, previous, window, cx);
                if let Some(text) = &selection {
                    view.set_captured_selection(text, window, cx);
                }
                // Uma sessão restaurada pode abrir direto no resultado, sem composer.
                view.refocus(window, cx);
                view
            });
            if let Some((started, loaded_tx)) = bench_loaded {
                let st = view.read(cx).st.clone();
                if st.read(cx).loaded {
                    let _ = loaded_tx.try_send(Some(started.elapsed().as_secs_f64() * 1_000.));
                } else {
                    cx.observe(&st, move |st, cx| {
                        if st.read(cx).loaded {
                            let _ =
                                loaded_tx.try_send(Some(started.elapsed().as_secs_f64() * 1_000.));
                        }
                    })
                    .detach();
                }
            }
            let editor = view.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                if let Some(view) = editor.upgrade() {
                    let (previous, snapshot) = view.update(cx, |v, cx| {
                        v.flush_pending_history_clear(cx);
                        v.save_session(cx);
                        let s = v.st.read(cx);
                        let snapshot =
                            (s.loaded && s.backend.is_some()).then(|| s.capture_snapshot());
                        (v.previous, snapshot)
                    });
                    if let Some(snapshot) = snapshot {
                        cache::sync_cached_snapshot(cx, snapshot);
                    }
                    close_window(window, cx, previous, PasteKind::None);
                }
                false
            });
            cx.new(|cx| Root::new(view, window, cx))
        },
    )
}

fn initial_lang() -> i18n::Lang {
    let dir = promptlens_core::storage::Storage::default_dir();
    promptlens_core::storage::Storage::open(&dir)
        .and_then(|s| s.settings())
        .map(|s| i18n::Lang::from_tag(&s.ui_language))
        .unwrap_or(i18n::Lang::PtBr)
}

/// Atalho das preferências; inválido vira o padrão (com aviso na janela).
fn configured_hotkey(text: &str) -> HotkeySpec {
    HotkeySpec::parse(text).unwrap_or_else(|error| {
        eprintln!("PromptLens: invalid configured hotkey: {error}");
        push_startup_warning(StartupWarning::InvalidHotkey {
            error,
            fallback: HotkeySpec::default_hotkey().to_string(),
        });
        HotkeySpec::default_hotkey()
    })
}

enum LoopEvent {
    Desktop(DesktopEvent),
    SelectionCaptured {
        generation: u64,
        target: WindowsPasteBack,
        selection: Option<String>,
    },
    SelectionCaptureTimedOut {
        generation: u64,
        target: WindowsPasteBack,
    },
    ReopenPasteFailure(PasteReopenRequest),
    TriggerOverlay(expander::ExternalTriggerOverlay),
    ExpanderSync(ExpanderSync),
}

/// Coordena capturas de seleção em background para que qualquer novo evento de desktop
/// cancele imediatamente uma captura pendente, abra a janela ao expirar o orçamento de abertura
/// e descarte resultados atrasados.
#[derive(Default)]
struct PendingCapture {
    generation: u64,
    cancel: Option<Arc<AtomicBool>>,
    task: Option<gpui::Task<()>>,
    timeout_task: Option<gpui::Task<()>>,
}

impl PendingCapture {
    fn cancel(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(flag) = self.cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.task = None;
        self.timeout_task = None;
    }

    fn begin(&mut self) -> (u64, Arc<AtomicBool>) {
        self.cancel();
        let flag = Arc::new(AtomicBool::new(false));
        self.cancel = Some(flag.clone());
        (self.generation, flag)
    }

    fn set_tasks(&mut self, task: gpui::Task<()>, timeout_task: gpui::Task<()>) {
        self.task = Some(task);
        self.timeout_task = Some(timeout_task);
    }

    fn accept(&mut self, generation: u64) -> bool {
        if generation != self.generation || self.cancel.is_none() {
            return false;
        }
        self.cancel = None;
        self.task = None;
        self.timeout_task = None;
        true
    }

    /// Expira a espera da UI para `generation` sem sinalizar cancelamento duro nem abortar a
    /// tarefa de limpeza em background (que pode ainda estar restaurando o clipboard).
    fn expire(&mut self, generation: u64) -> bool {
        if generation != self.generation || self.cancel.is_none() {
            return false;
        }
        self.cancel = None;
        if let Some(task) = self.task.take() {
            task.detach();
        }
        self.timeout_task = None;
        true
    }
}

async fn present_desktop_window(
    cx: &mut AsyncApp,
    handle: &mut Option<WindowHandle<Root>>,
    target: WindowsPasteBack,
    toggle: bool,
    mini: bool,
    selection: Option<String>,
) {
    if let Some(open) = *handle
        && open
            .update(cx, |root, window, cx| {
                focus_editor(window, cx);
                let view = root.view().clone().downcast::<PromptLens>().ok().unwrap();
                view.update(cx, |view, cx| {
                    view.st.update(cx, |s, cx| s.refresh_live_vars(cx));
                    if target.validate_target().is_ok() {
                        view.previous = target;
                    }
                    if let Some(text) = &selection {
                        view.set_captured_selection(text, window, cx);
                    }
                    if mini {
                        view.set_mode(Mode::Mini, window, cx);
                    } else if toggle {
                        view.toggle_mode(window, cx);
                    } else {
                        let current_mode = view.st.read(cx).mode;
                        view.reposition_on_active_monitor(current_mode, window, cx);
                        view.focus_composer(window, cx);
                    }
                });
            })
            .is_ok()
    {
        return;
    }
    let mode = if mini {
        Mode::Mini
    } else if toggle {
        Mode::Workbench
    } else {
        Mode::Floating
    };
    let task = cx.update(|cx| open_window(cx, mode, target, selection, None));
    match task.await {
        Ok(open) => *handle = Some(open),
        Err(error) => eprintln!("PromptLens: {error}"),
    }
}

async fn desktop(
    cx: &mut AsyncApp,
    tray_only: bool,
    mut single_instance: Option<SingleInstance>,
) -> Result<(), String> {
    let (send, events) = async_channel::unbounded::<LoopEvent>();
    if let Some(instance) = single_instance.as_mut() {
        let send = send.clone();
        instance.on_activate(move |event| {
            let _ = send.try_send(LoopEvent::Desktop(event));
        });
    }
    let (
        initial_prefs,
        lang,
        initial_folders,
        initial_prompts,
        initial_project_key,
        initial_live_vars,
    ) = cx
        .background_executor()
        .spawn(async move {
            let dir = promptlens_core::storage::Storage::default_dir();
            let prefs = prefs::Prefs::load(&dir);
            let lang = initial_lang();
            let storage = promptlens_core::storage::Storage::open(&dir).ok();
            let quick_lib = storage
                .as_ref()
                .and_then(|s| s.quick().ok())
                .unwrap_or_default();
            let (project_key, live_vars) = match prefs.last_project.as_deref() {
                Some(path_str) if !path_str.trim().is_empty() => {
                    let path = std::path::Path::new(path_str);
                    let key = promptlens_core::storage::canonical_project_key(path);
                    let vars =
                        promptlens_core::variables::Variables::from_project(Some(path), "", None);
                    (Some(key), vars)
                }
                _ => (None, promptlens_core::variables::Variables::default()),
            };
            (
                prefs,
                lang,
                quick_lib.folders,
                quick_lib.prompts,
                project_key,
                live_vars,
            )
        })
        .await;
    // Win32 requires the tray and hotkey windows to share the thread that pumps their messages.
    let tray = Rc::new(
        WindowsTray::new(&tray_labels_for(
            lang,
            initial_prefs.system_trigger_expansion,
            false,
        ))
        .map_err(|e| e.to_string())?,
    );
    tray.on_event({
        let send = send.clone();
        move |event| {
            let _ = send.try_send(LoopEvent::Desktop(event));
        }
    });
    let reopen_rx = install_paste_reopen_channel();
    let reopen_task = cx.spawn({
        let send = send.clone();
        async move |_cx| {
            while let Ok(request) = reopen_rx.recv().await {
                let _ = send.try_send(LoopEvent::ReopenPasteFailure(request));
            }
        }
    });
    let tray_label_rx = install_tray_label_channel();
    let tray_label_task = cx.spawn({
        let tray = tray.clone();
        async move |_cx| {
            while let Ok(labels) = tray_label_rx.recv().await {
                tray.set_labels(&labels);
            }
        }
    });
    update_tray_labels(lang);
    let expander_sync_rx = install_expander_sync_channel();
    let expander_sync_task = cx.spawn({
        let send = send.clone();
        async move |_cx| {
            while let Ok(msg) = expander_sync_rx.recv().await {
                let _ = send.try_send(LoopEvent::ExpanderSync(msg));
            }
        }
    });
    let mut trigger_expander = expander::SystemTriggerExpander::new(
        initial_prefs.system_trigger_expansion,
        initial_prefs.paste_shortcut.clone(),
        initial_prefs.paste_ctrl_shift_apps.clone(),
        initial_prefs.preserve_clipboard,
        initial_prefs.trigger_blocked_apps.clone(),
        initial_prefs.trigger_undo_backspace,
        initial_folders,
        initial_prompts,
        initial_project_key,
        initial_live_vars,
        {
            let send = send.clone();
            move |overlay| {
                let _ = send.try_send(LoopEvent::TriggerOverlay(overlay));
            }
        },
    );
    set_capture_selection(initial_prefs.capture_selection);
    let requested = configured_hotkey(&initial_prefs.hotkey);
    let hotkey = Rc::new(WindowsHotkey::new().and_then(|hotkey| {
        hotkey.on_open({
            let send = send.clone();
            move |event| {
                let _ = send.try_send(LoopEvent::Desktop(event));
            }
        });
        // Atalho ocupado por outro programa: cai em Ctrl+Alt+P e avisa na janela.
        let outcome = hotkey.register(&requested)?;
        set_active_hotkey(outcome.active.to_string());
        if let Some(warning) = &outcome.warning {
            eprintln!("PromptLens: {warning}");
        }
        if let Some(fb) = outcome.fallback {
            push_startup_warning(StartupWarning::HotkeyFallback {
                requested: fb.requested.to_string(),
                active: fb.active.to_string(),
                error: fb.reason,
            });
        }
        Ok(hotkey)
    }));
    // Configurações troca o atalho ao vivo: esta tarefa (mesma thread que registrou o atalho)
    // desregistra o anterior e registra o novo, e devolve o resultado.
    let rebind_requests = install_rebind_channel();
    let rebind_task = cx.spawn({
        let hotkey = hotkey.clone();
        async move |_cx| {
            while let Ok(request) = rebind_requests.recv().await {
                let result = match &*hotkey {
                    Ok(hotkey) => hotkey.rebind(&request.spec).map(|active| {
                        set_active_hotkey(active.to_string());
                        active.to_string()
                    }),
                    Err(error) => Err(error.clone()),
                };
                let _ = request.reply.send(result).await;
            }
        }
    });
    if let Err(error) = &*hotkey {
        eprintln!("PromptLens: {error}");
        push_startup_warning(StartupWarning::HotkeyFailed {
            error: error.clone(),
        });
    }
    cx.update(cache::warmup_backend);
    if tray_only {
        trim_when_idle(cx).await;
    }
    let mut handle = None::<WindowHandle<Root>>;
    if !tray_only {
        handle = Some(
            cx.update(|cx| {
                open_window(cx, Mode::Floating, WindowsPasteBack::capture(), None, None)
            })
            .await
            .map_err(|e| e.to_string())?,
        );
    }

    let mut pending_capture = PendingCapture::default();
    while let Ok(event) = events.recv().await {
        match event {
            LoopEvent::ReopenPasteFailure(request) => {
                pending_capture.cancel();
                // Não captura seleção (Ctrl+C) para preservar o prompt já copiado no clipboard.
                let reason = request.reason.clone();
                if let Some(open) = handle
                    && open
                        .update(cx, |root, window, cx| {
                            focus_editor(window, cx);
                            let view = root.view().clone().downcast::<PromptLens>().ok().unwrap();
                            view.update(cx, |view, cx| {
                                if request.previous.validate_target().is_ok() {
                                    view.previous = request.previous;
                                }
                                view.st.update(cx, |s, cx| {
                                    s.paste_recovery = Some(reason.clone());
                                    s.paste_manual_retry_only = true;
                                    cx.notify();
                                });
                                view.refocus(window, cx);
                            });
                        })
                        .is_ok()
                {
                    continue;
                }
                let task =
                    cx.update(|cx| open_window(cx, request.mode, request.previous, None, None));
                match task.await {
                    Ok(open) => handle = Some(open),
                    Err(error) => eprintln!("PromptLens: {error}"),
                }
                continue;
            }
            LoopEvent::SelectionCaptured {
                generation,
                target,
                selection,
            } => {
                if !pending_capture.accept(generation) {
                    continue;
                }
                present_desktop_window(cx, &mut handle, target, false, false, selection).await;
            }
            LoopEvent::SelectionCaptureTimedOut { generation, target } => {
                if !pending_capture.expire(generation) {
                    continue;
                }
                present_desktop_window(cx, &mut handle, target, false, false, None).await;
            }
            LoopEvent::ExpanderSync(msg) => {
                trigger_expander.apply_sync(msg);
                continue;
            }
            LoopEvent::TriggerOverlay(request) => {
                pending_capture.cancel();
                let prompt_id = request.prompt_id;
                let target = request.target;
                let backspace_count = request.backspace_count;
                if let Some(open) = handle
                    && open
                        .update(cx, |root, window, cx| {
                            let Ok(view) = root.view().clone().downcast::<PromptLens>() else {
                                return;
                            };
                            if backspace_count > 0 && target.is_foreground() {
                                let _ = target.erase_typed_chars(backspace_count);
                            }
                            focus_editor(window, cx);
                            view.update(cx, |view, cx| {
                                view.st.update(cx, |s, cx| s.refresh_live_vars(cx));
                                if target.validate_target().is_ok() {
                                    view.previous = target;
                                }
                                let current_mode = view.st.read(cx).mode;
                                view.reposition_on_active_monitor(current_mode, window, cx);
                                view.open_external_trigger(&prompt_id, window, cx);
                            });
                        })
                        .is_ok()
                {
                    continue;
                }
                erase_trigger_before_open(
                    backspace_count,
                    || target.is_foreground(),
                    |count| {
                        let _ = target.erase_typed_chars(count);
                    },
                );
                let task = cx.update(|cx| open_window(cx, Mode::Floating, target, None, None));
                match task.await {
                    Ok(open) => {
                        let _ = open.update(cx, |root, window, cx| {
                            if let Ok(view) = root.view().clone().downcast::<PromptLens>() {
                                view.update(cx, |view, cx| {
                                    view.open_external_trigger(&prompt_id, window, cx);
                                });
                            }
                        });
                        handle = Some(open);
                    }
                    Err(error) => eprintln!("PromptLens: {error}"),
                }
                continue;
            }
            LoopEvent::Desktop(desktop_event) => {
                pending_capture.cancel();
                let (target, toggle, mini) = match desktop_event {
                    DesktopEvent::Open(target) => (target, false, false),
                    DesktopEvent::ToggleMode(target) => (target, true, false),
                    DesktopEvent::Mini(target) => (target, false, true),
                    DesktopEvent::ToggleExpanderPause => {
                        trigger_expander.toggle_pause();
                        continue;
                    }
                    DesktopEvent::Exit => {
                        let pending_draft = handle.and_then(|open| {
                            open.update(cx, |root, _window, cx| {
                                root.view()
                                    .clone()
                                    .downcast::<PromptLens>()
                                    .ok()
                                    .map(|view| {
                                        view.update(cx, |v, cx| {
                                            v.flush_pending_history_clear(cx);
                                            v.capture_disk_draft_for_exit(cx)
                                        })
                                    })
                            })
                            .ok()
                            .flatten()
                        });
                        if let Some((dir, draft)) = pending_draft {
                            cx.background_executor()
                                .spawn(async move {
                                    let _ = match draft {
                                        Some(draft) => {
                                            promptlens_core::storage::save_session_draft(
                                                &dir, &draft,
                                            )
                                        }
                                        None => promptlens_core::storage::clear_session_draft(&dir),
                                    };
                                })
                                .await;
                        }
                        if let Some(backend) = cx.update(|cx| cache::warm_backend(cx)) {
                            cx.background_executor()
                                .spawn(async move { backend.save_agents() })
                                .await;
                        }
                        break;
                    }
                };
                // Opcional (Configurações): traz o texto selecionado na janela anterior para o composer.
                // Roda em background com prazo de parede limitado para nunca atrasar a abertura da
                // barra flutuante além do orçamento.
                if !toggle && !mini && capture_selection_enabled() {
                    let (generation, cancel) = pending_capture.begin();
                    let deadline = Instant::now() + SELECTION_CAPTURE_OPEN_BUDGET;
                    let send_capture = send.clone();
                    let capture_cancel = cancel.clone();
                    let task = cx.background_executor().spawn(async move {
                        let selection =
                            target.capture_selected_text_with_deadline(&capture_cancel, deadline);
                        if !capture_cancel.load(Ordering::Relaxed) {
                            let _ = send_capture.try_send(LoopEvent::SelectionCaptured {
                                generation,
                                target,
                                selection,
                            });
                        }
                    });
                    let timer = cx
                        .background_executor()
                        .timer(SELECTION_CAPTURE_OPEN_BUDGET);
                    let send_timeout = send.clone();
                    let timeout_task = cx.background_executor().spawn(async move {
                        timer.await;
                        if !cancel.load(Ordering::Relaxed) {
                            let _ = send_timeout.try_send(LoopEvent::SelectionCaptureTimedOut {
                                generation,
                                target,
                            });
                        }
                    });
                    pending_capture.set_tasks(task, timeout_task);
                    continue;
                }
                present_desktop_window(cx, &mut handle, target, toggle, mini, None).await;
            }
        }
    }
    pending_capture.cancel();
    let active_mcp_clients: Vec<std::sync::Arc<promptlens_core::tools_mcp::McpClient>> = {
        let mut clients = Vec::new();
        if let Some(open) = handle
            && let Ok(Some(client)) = open.update(cx, |root, _window, cx| {
                root.view()
                    .clone()
                    .downcast::<PromptLens>()
                    .ok()
                    .and_then(|view| {
                        view.read(cx)
                            .st
                            .read(cx)
                            .backend
                            .as_ref()
                            .and_then(|b| b.mcp_client_if_initialized())
                    })
            })
        {
            clients.push(client);
        }
        if let Some(warm_client) = cx.update(|cx| cache::warm_mcp_client(cx))
            && !clients
                .iter()
                .any(|c| std::sync::Arc::ptr_eq(c, &warm_client))
        {
            clients.push(warm_client);
        }
        clients
    };
    if !active_mcp_clients.is_empty() {
        cx.background_executor()
            .spawn(async move {
                let handle = promptlens_core::runtime::shared().spawn(async move {
                    promptlens_core::tools_mcp::McpClient::disconnect_all_clients_with_timeout(
                        active_mcp_clients,
                        Duration::from_secs(2),
                    )
                    .await;
                });
                let _ = handle.await;
            })
            .await;
    }
    cache::await_history_clear_flushes(cx).await;
    cx.update(|cx| {
        cache::clear_process_cache(cx);
        theme::Fonts::clear_cache(cx);
    });
    clear_session_snapshot();
    clear_delivered_redacted_files();
    trigger_expander.stop();
    drop(trigger_expander);
    drop(expander_sync_task);
    drop(reopen_task);
    drop(tray_label_task);
    drop(rebind_task);
    drop(hotkey);
    drop(tray);
    drop(single_instance);
    Ok(())
}

async fn bench_open(cx: &mut AsyncApp, with_capture: bool) -> Result<(), String> {
    let mut samples = Vec::new();
    let mut loaded_samples = Vec::new();
    let mut capture_samples = Vec::new();
    for cycle in 1..=5 {
        trim_when_idle(cx).await;
        let (frame_tx, rendered) = async_channel::bounded(1);
        let (loaded_tx, loaded_rx) = async_channel::bounded(1);
        let target = WindowsPasteBack::capture();
        let started = Instant::now();
        let selection = if with_capture {
            let capture_started = Instant::now();
            let deadline = capture_started + SELECTION_CAPTURE_OPEN_BUDGET;
            let (tx, rx) = async_channel::bounded(1);
            let tx_timeout = tx.clone();
            let capture_task = cx.background_executor().spawn(async move {
                let cancel = AtomicBool::new(false);
                let selection = target.capture_selected_text_with_deadline(&cancel, deadline);
                let _ = tx.try_send(selection);
            });
            let timer = cx
                .background_executor()
                .timer(SELECTION_CAPTURE_OPEN_BUDGET);
            let timeout_task = cx.background_executor().spawn(async move {
                timer.await;
                let _ = tx_timeout.try_send(None);
            });
            let selection = rx.recv().await.ok().flatten();
            capture_task.detach();
            drop(timeout_task);
            let capture_ms = capture_started.elapsed().as_secs_f64() * 1_000.;
            println!("capture-{cycle}-ms={capture_ms:.3}");
            capture_samples.push(capture_ms);
            selection
        } else {
            None
        };
        let open_started = if with_capture {
            started
        } else {
            Instant::now()
        };
        let task = cx.update(|cx| {
            open_window(
                cx,
                Mode::Floating,
                target,
                selection,
                Some(BenchProbe {
                    started: open_started,
                    frame: frame_tx.clone(),
                    loaded: loaded_tx.clone(),
                }),
            )
        });
        let window = task.await.map_err(|e| e.to_string())?;
        let timeout = cx.background_executor().spawn({
            let timer = cx.background_executor().timer(Duration::from_secs(5));
            async move {
                timer.await;
                let _ = frame_tx.try_send(None);
                let _ = loaded_tx.try_send(None);
            }
        });
        let sample = rendered.recv().await.ok().flatten();
        let loaded_sample = loaded_rx.recv().await.ok().flatten();
        drop(timeout);
        window
            .update(cx, |_, window, _| window.remove_window())
            .map_err(|e| e.to_string())?;
        let ms = sample.ok_or_else(|| format!("ciclo {cycle}: nenhum frame em 5 s"))?;
        let loaded_ms =
            loaded_sample.ok_or_else(|| format!("ciclo {cycle}: estado não carregou em 5 s"))?;
        println!("open-{cycle}-ms={ms:.3}");
        println!("loaded-{cycle}-ms={loaded_ms:.3}");
        samples.push(ms);
        loaded_samples.push(loaded_ms);
    }
    if with_capture {
        capture_samples.sort_by(f64::total_cmp);
        println!("median-capture-ms={:.3}", capture_samples[2]);
    }
    samples.sort_by(f64::total_cmp);
    loaded_samples.sort_by(f64::total_cmp);
    println!("median-open-ms={:.3}", samples[2]);
    println!("median-loaded-ms={:.3}", loaded_samples[2]);
    Ok(())
}

fn main() -> std::process::ExitCode {
    promptlens_core::cli_runner::set_registry_path_provider(
        promptlens_platform::windows::registry_path_values,
    );

    let mut tray_only = false;
    let mut benchmark = false;
    let mut bench_capture = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--tray" => tray_only = true,
            "--bench-open" => benchmark = true,
            "--bench-open-capture" => {
                benchmark = true;
                bench_capture = true;
            }
            _ => {}
        }
    }

    let single_instance = if !benchmark {
        match SingleInstance::acquire(!tray_only) {
            Ok(SingleInstanceStatus::Primary(guard)) => Some(guard),
            Ok(SingleInstanceStatus::AlreadyRunning) => return std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("PromptLens: single-instance lock failed: {error}");
                None
            }
        }
    } else {
        None
    };

    let failed = std::rc::Rc::new(std::cell::Cell::new(false));
    let run_failed = failed.clone();
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            cx.spawn(async move |cx| {
                let result = if benchmark {
                    bench_open(cx, bench_capture).await
                } else {
                    desktop(cx, tray_only, single_instance).await
                };
                if let Err(error) = result {
                    eprintln!("PromptLens: {error}");
                    run_failed.set(true);
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    if failed.get() {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

fn erase_trigger_before_open(
    backspace_count: usize,
    is_foreground: impl FnOnce() -> bool,
    erase: impl FnOnce(usize),
) {
    if backspace_count > 0 && is_foreground() {
        erase(backspace_count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_capture_cancels_previous_and_rejects_stale_generations() {
        let mut pending = PendingCapture::default();

        let (gen1, cancel1) = pending.begin();
        assert!(!cancel1.load(Ordering::Relaxed));

        let (gen2, cancel2) = pending.begin();
        assert_ne!(gen1, gen2);
        assert!(
            cancel1.load(Ordering::Relaxed),
            "starting a newer capture must cancel the previous one"
        );
        assert!(!cancel2.load(Ordering::Relaxed));

        assert!(
            !pending.accept(gen1),
            "stale capture generation must be ignored"
        );
        assert!(pending.accept(gen2));
        assert!(
            !pending.accept(gen2),
            "already-accepted capture must not be applied twice"
        );
    }

    #[test]
    fn pending_capture_cancel_signals_flag_and_invalidates_generation() {
        let mut pending = PendingCapture::default();
        let (generation, cancel) = pending.begin();
        pending.cancel();
        assert!(cancel.load(Ordering::Relaxed));
        assert!(!pending.accept(generation));
        assert!(!pending.expire(generation));
    }

    #[test]
    fn pending_capture_expires_without_canceling_cleanup_and_ignores_late_capture() {
        let mut pending = PendingCapture::default();
        let (generation, cancel) = pending.begin();

        assert!(
            pending.expire(generation),
            "active generation should expire to open the window on deadline"
        );
        assert!(
            !cancel.load(Ordering::Relaxed),
            "deadline expiry must not signal hard cancellation so clipboard cleanup can finish"
        );
        assert!(
            !pending.expire(generation),
            "expired generation must not open the window twice"
        );
        assert!(
            !pending.accept(generation),
            "late SelectionCaptured from an expired generation must be ignored"
        );

        let (gen2, _cancel2) = pending.begin();
        assert!(
            !pending.expire(generation),
            "stale timeout from older generation must be ignored"
        );
        assert!(pending.accept(gen2));
        assert!(
            !pending.expire(gen2),
            "timeout firing after accepted capture must be ignored"
        );
    }

    #[test]
    fn erase_trigger_before_open_erases_only_when_foreground_and_nonzero() {
        let mut erased = Vec::new();
        erase_trigger_before_open(4, || true, |n| erased.push(n));
        assert_eq!(erased, vec![4]);

        erased.clear();
        erase_trigger_before_open(4, || false, |n| erased.push(n));
        assert!(erased.is_empty());

        erased.clear();
        erase_trigger_before_open(0, || true, |n| erased.push(n));
        assert!(erased.is_empty());
    }
}
