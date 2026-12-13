#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod backend;
mod engine;
mod i18n;
mod markdown;
mod prefs;
mod state;
mod theme;
mod views;
mod widgets;
mod windows;

use app::{
    PasteKind, PromptLens, StartupWarning, bind_keys, capture_selection_enabled,
    clear_delivered_redacted_files, clear_session_snapshot, close_window, focus_editor,
    install_rebind_channel, install_tray_label_channel, mode_size, push_startup_warning,
    set_active_hotkey, set_capture_selection, tray_labels, trim_when_idle,
};
use async_channel::Sender;
use gpui::{
    App, AsyncApp, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions,
    prelude::*,
};
use gpui_component::Root;
use promptlens_platform::{
    traits::HotkeySpec,
    windows::{DesktopEvent, WindowsHotkey, WindowsPasteBack, WindowsTray},
};
use state::Mode;
use std::rc::Rc;
use std::time::{Duration, Instant};

struct ComponentsInitialized;
impl gpui::Global for ComponentsInitialized {}

fn open_window(
    cx: &mut App,
    mode: Mode,
    previous: WindowsPasteBack,
    selection: Option<String>,
    benchmark: Option<(Instant, Sender<Option<f64>>)>,
) -> gpui::Task<gpui::Result<WindowHandle<Root>>> {
    if !cx.has_global::<ComponentsInitialized>() {
        gpui_component::init(cx);
        bind_keys(cx);
        cx.set_global(ComponentsInitialized);
    }
    let bounds = Bounds::centered(None, mode_size(mode), cx);
    cx.open_window(
        WindowOptions {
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
            if let Some((started, finished)) = benchmark {
                // GPUI calls on_next_frame before drawing/presenting. The second
                // callback runs after the first frame has been submitted to D3D.
                window.on_next_frame(move |window, _| {
                    window.on_next_frame(move |_, _| {
                        let _ = finished.try_send(Some(started.elapsed().as_secs_f64() * 1_000.));
                    });
                });
            }
            let view = cx.new(|cx| {
                let mut view = PromptLens::new(mode, previous, window, cx);
                if let Some(text) = &selection {
                    view.set_captured_selection(text, window, cx);
                }
                // Uma sessão restaurada pode abrir direto no resultado, sem composer.
                view.refocus(window, cx);
                view
            });
            let editor = view.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                if let Some(view) = editor.upgrade() {
                    let previous = {
                        let v = view.read(cx);
                        v.save_session(cx);
                        v.previous
                    };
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
        push_startup_warning(StartupWarning::InvalidHotkey {
            error,
            fallback: HotkeySpec::default_hotkey().to_string(),
        });
        HotkeySpec::default_hotkey()
    })
}

async fn desktop(cx: &mut AsyncApp, tray_only: bool) -> Result<(), String> {
    let (send, events) = async_channel::unbounded();
    let (initial_prefs, lang) = cx
        .background_executor()
        .spawn(async move {
            let prefs = prefs::Prefs::load(&promptlens_core::storage::Storage::default_dir());
            let lang = initial_lang();
            (prefs, lang)
        })
        .await;
    // Win32 requires the tray and hotkey windows to share the thread that pumps their messages.
    let tray = Rc::new(WindowsTray::new(&tray_labels(lang))?);
    tray.on_event({
        let send = send.clone();
        move |event| {
            let _ = send.try_send(event);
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
    set_capture_selection(initial_prefs.capture_selection);
    let requested = configured_hotkey(&initial_prefs.hotkey);
    let hotkey = Rc::new(WindowsHotkey::new().and_then(|hotkey| {
        hotkey.on_open(move |event| {
            let _ = send.try_send(event);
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

    while let Ok(event) = events.recv().await {
        let (target, toggle, mini) = match event {
            DesktopEvent::Open(target) => (target, false, false),
            DesktopEvent::ToggleMode(target) => (target, true, false),
            DesktopEvent::Mini(target) => (target, false, true),
            DesktopEvent::Exit => break,
        };
        // Opcional (Configurações): traz o texto selecionado na janela anterior para o composer.
        // Precisa rodar antes de o PromptLens tomar o foco.
        let selection = if !toggle && !mini && capture_selection_enabled() {
            cx.background_executor()
                .spawn(async move { target.capture_selected_text() })
                .await
        } else {
            None
        };
        if let Some(open) = handle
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
                            view.focus_composer(window, cx);
                        }
                    });
                })
                .is_ok()
        {
            continue;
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
            Ok(open) => handle = Some(open),
            Err(error) => eprintln!("PromptLens: {error}"),
        }
    }
    clear_session_snapshot();
    clear_delivered_redacted_files();
    drop(tray_label_task);
    drop(rebind_task);
    drop(hotkey);
    drop(tray);
    Ok(())
}

async fn bench_open(cx: &mut AsyncApp) -> Result<(), String> {
    let mut samples = Vec::new();
    for cycle in 1..=5 {
        trim_when_idle(cx).await;
        let (finished, rendered) = async_channel::bounded(1);
        let task = cx.update(|cx| {
            open_window(
                cx,
                Mode::Floating,
                WindowsPasteBack::capture(),
                None,
                Some((Instant::now(), finished.clone())),
            )
        });
        let window = task.await.map_err(|e| e.to_string())?;
        let timeout = cx.background_executor().spawn({
            let timer = cx.background_executor().timer(Duration::from_secs(5));
            async move {
                timer.await;
                let _ = finished.try_send(None);
            }
        });
        let sample = rendered.recv().await.ok().flatten();
        drop(timeout);
        window
            .update(cx, |_, window, _| window.remove_window())
            .map_err(|e| e.to_string())?;
        let ms = sample.ok_or_else(|| format!("ciclo {cycle}: nenhum frame em 5 s"))?;
        println!("open-{cycle}-ms={ms:.3}");
        samples.push(ms);
    }
    samples.sort_by(f64::total_cmp);
    println!("median-open-ms={:.3}", samples[2]);
    Ok(())
}

#[cfg(windows)]
fn register_windows_registry_reader() {
    promptlens_core::cli_runner::register_registry_reader(|hive, subkey, name| {
        let root = match hive {
            promptlens_core::cli_runner::RegistryHive::CurrentUser => {
                promptlens_platform::windows::RegistryRoot::CurrentUser
            }
            promptlens_core::cli_runner::RegistryHive::LocalMachine => {
                promptlens_platform::windows::RegistryRoot::LocalMachine
            }
        };
        promptlens_platform::windows::read_registry_string(root, subkey, name)
    });
}

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    register_windows_registry_reader();

    let mut tray_only = false;
    let mut benchmark = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--tray" => tray_only = true,
            "--bench-open" => benchmark = true,
            _ => {}
        }
    }

    let failed = std::rc::Rc::new(std::cell::Cell::new(false));
    let run_failed = failed.clone();
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            cx.spawn(async move |cx| {
                let result = if benchmark {
                    bench_open(cx).await
                } else {
                    desktop(cx, tray_only).await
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

#[cfg(all(test, windows))]
mod tests {
    use super::register_windows_registry_reader;
    use promptlens_core::cli_runner::{
        CliKind, detect_clis, detect_installed_clis, search_path_from,
    };
    use std::ffi::OsStr;

    /// Verificação real nesta máquina (depende do que está instalado): `cargo test -p promptlens-app
    /// -- --ignored detects_claude_codex_and_agy_even_with_a_stale_path --nocapture`.
    #[test]
    #[ignore = "depende das CLIs instaladas nesta máquina"]
    fn detects_claude_codex_and_agy_even_with_a_stale_path() {
        register_windows_registry_reader();
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        // PATH "velho" como o de um app aberto pelo Menu Iniciar: sem nenhuma pasta de CLI.
        let stale = OsStr::new(r"C:\Windows\System32");
        assert!(detect_clis(stale, &pathext).is_empty());
        let found = detect_clis(&search_path_from(stale), &pathext);
        for cli in &found {
            println!("{:?} -> {}", cli.kind, cli.path.display());
        }
        let kinds: Vec<_> = found.iter().map(|d| d.kind).collect();
        assert!(
            kinds.contains(&CliKind::ClaudeCode),
            "claude não encontrado: {found:?}"
        );
        assert!(
            kinds.contains(&CliKind::Codex),
            "codex não encontrado: {found:?}"
        );
        assert!(
            kinds.contains(&CliKind::AgyCli),
            "agy não encontrado: {found:?}"
        );
        let agy = found.iter().find(|d| d.kind == CliKind::AgyCli).unwrap();
        assert_eq!(
            agy.path.file_name().and_then(OsStr::to_str),
            Some("agy.exe"),
            "{:?}",
            agy.path
        );
        for cli in &found {
            let ext = cli
                .path
                .extension()
                .and_then(OsStr::to_str)
                .unwrap_or_default()
                .to_lowercase();
            assert!(
                ["exe", "cmd", "bat", "com"].contains(&ext.as_str()),
                "{:?}",
                cli.path
            );
        }
        // E o `detect_installed_clis()` do processo atual enxerga o mesmo.
        let real: Vec<_> = detect_installed_clis().iter().map(|d| d.kind).collect();
        assert!(
            real.contains(&CliKind::ClaudeCode)
                && real.contains(&CliKind::Codex)
                && real.contains(&CliKind::AgyCli),
            "{real:?}"
        );
    }
}
