use crate::autostart::{AutostartError, RUN_KEY_PATH, RunKeyStore};
use crate::clipboard::{
    CF_UNICODETEXT, ClipboardFormatKind, ClipboardSnapshotBuilder, classify_clipboard_format,
    decode_utf16le_clipboard_bytes,
};
use crate::geometry::{
    Corner, DockAnchor, MINI_CORNER_SNAP_THRESHOLD_LOGICAL, Rect, STANDARD_DPI,
    centered_rect_clamped, corner_rect, dock_rect, ratio_to_permille, resolve_active_monitor,
    resolve_window_monitor, scale_factor_from_dpi, snap_to_dock,
};
use crate::opener::{OpenPlan, OpenRequest, plan_open};
use crate::selection::{
    FALLBACK_CLIPBOARD_RESTORE_GRACE, FALLBACK_POLL_INTERVAL, UiaSelectionOutcome,
    capture_selection_with_fallback, has_send_input_budget, normalize_selected_text,
    poll_until_or_cancel_before,
};
use crate::terminal::{LaunchRequest, plan_launch};
use crate::traits::{
    ClipboardError, FileOpenError, FileOpener, HotkeyError, HotkeyOutcome, HotkeySpec,
    KeyboardHookError, Notifier, PasteError, PasteMode, TerminalLaunchError, TerminalLauncher,
    TrayError, WindowError, normalize_executable_basename, register_with_fallback,
    swap_registration, uipi_blocks,
};
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER, GetLastError, GlobalFree,
            HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, RPC_E_CHANGED_MODE, WAIT_OBJECT_0,
            WPARAM,
        },
        Graphics::Gdi::{
            GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
            MonitorFromWindow,
        },
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            DataExchange::{
                CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
                GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            ProcessStatus::K32EmptyWorkingSet,
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE,
                REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW,
                RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
            },
            Threading::{
                AttachThreadInput, CreateEventW, CreateMutexW, EVENT_MODIFY_STATE,
                GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, INFINITE, OpenEventW,
                OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, SetEvent,
                WaitForMultipleObjects,
            },
        },
        UI::{
            Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationTextPattern,
                SupportedTextSelection_None, UIA_TextPatternId,
            },
            HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
                KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_BACK, VK_C,
                VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME,
                VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_NEXT, VK_NUMLOCK,
                VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN,
                VK_SCROLL, VK_SHIFT, VK_UP, VK_V,
            },
            Shell::{
                DefSubclassProc, NIF_INFO, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE,
                NOTIFYICONDATAW, RemoveWindowSubclass, SetWindowSubclass, Shell_NotifyIconW,
                ShellExecuteW,
            },
            WindowsAndMessaging::{
                CallNextHookEx, CreateWindowExW, DestroyWindow, DispatchMessageW, GetClientRect,
                GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowRect,
                GetWindowThreadProcessId, HC_ACTION, HHOOK, HWND_MESSAGE, HWND_NOTOPMOST,
                HWND_TOPMOST, IsHungAppWindow, IsIconic, IsWindow, IsZoomed, KBDLLHOOKSTRUCT,
                LLKHF_INJECTED, MINMAXINFO, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
                SIZE_MINIMIZED, SPI_GETWORKAREA, SW_RESTORE, SW_SHOWNORMAL, SWP_NOACTIVATE,
                SWP_NOSENDCHANGING, SetForegroundWindow, SetWindowPos, SetWindowsHookExW,
                ShowWindow, ShowWindowAsync, SystemParametersInfoW, TranslateMessage,
                UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WINDOW_EX_STYLE, WINDOW_STYLE,
                WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
                WM_MBUTTONDOWN, WM_NCDESTROY, WM_QUIT, WM_RBUTTONDOWN, WM_SIZE, WM_SYSKEYDOWN,
                WM_SYSKEYUP, WM_XBUTTONDOWN,
            },
        },
    },
    core::{PCWSTR, PWSTR, w},
};

pub use crate::clipboard::{
    CLIPBOARD_OPEN_CAPTURE_MAX_BYTES, CLIPBOARD_SNAPSHOT_MAX_BYTES, ClipboardSnapshot,
    SnapshotCapture, SnapshotSkipReason, should_restore_clipboard,
};
pub use crate::geometry::logical_to_physical_size;
pub use crate::selection::SELECTION_CAPTURE_OPEN_BUDGET;

const TRAY_ID: &str = "promptlens";
const TRAY_OPEN_ID: &str = "open-promptlens";
const TRAY_TOGGLE_ID: &str = "toggle-mode";
const TRAY_MINI_ID: &str = "mini-mode";
const TRAY_TOGGLE_EXPANDER_ID: &str = "toggle-expander";
const TRAY_EXIT_ID: &str = "exit-promptlens";

#[derive(Clone, Copy)]
pub enum DesktopEvent {
    Open(WindowsPasteBack),
    ToggleMode(WindowsPasteBack),
    /// Item "Modo Mini" da bandeja.
    Mini(WindowsPasteBack),
    /// Item de pausar/retomar expansão automática de gatilhos na bandeja.
    ToggleExpanderPause,
    Exit,
}

pub struct WindowsHotkey {
    manager: GlobalHotKeyManager,
    /// Id do atalho ativo, lido pelo handler de eventos (muda quando cai na reserva).
    active_id: Arc<AtomicU32>,
    registered: Mutex<Option<HotKey>>,
}

/// `HotkeySpec` → `HotKey` do `global-hotkey`.
pub fn to_hotkey(spec: &HotkeySpec) -> Result<HotKey, HotkeyError> {
    let mut mods = Modifiers::empty();
    for (on, flag) in [
        (spec.ctrl, Modifiers::CONTROL),
        (spec.alt, Modifiers::ALT),
        (spec.shift, Modifiers::SHIFT),
        (spec.win, Modifiers::META),
    ] {
        if on {
            mods |= flag;
        }
    }
    let name = match spec.key.as_str() {
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphabetic() => format!("Key{k}"),
        k if k.len() == 1 => format!("Digit{k}"),
        "Up" => "ArrowUp".to_string(),
        "Down" => "ArrowDown".to_string(),
        "Left" => "ArrowLeft".to_string(),
        "Right" => "ArrowRight".to_string(),
        other => other.to_string(),
    };
    let code = Code::from_str(&name).map_err(|_| HotkeyError::UnsupportedKey(spec.key.clone()))?;
    Ok(HotKey::new(Some(mods), code))
}

impl WindowsHotkey {
    pub fn new() -> Result<Self, HotkeyError> {
        let manager = GlobalHotKeyManager::new().map_err(|e| HotkeyError::ManagerInit {
            detail: Some(e.to_string()),
        })?;
        Ok(Self {
            manager,
            active_id: Arc::new(AtomicU32::new(0)),
            registered: Mutex::new(None),
        })
    }

    pub fn on_open(&self, emit: impl Fn(DesktopEvent) + Send + Sync + 'static) {
        let active = self.active_id.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.id == active.load(Ordering::Relaxed) && event.state == HotKeyState::Pressed {
                emit(DesktopEvent::Open(WindowsPasteBack::capture()));
            }
        }));
    }

    /// Registra `requested`; se estiver ocupado, cai em `Ctrl+Alt+P` e devolve um aviso para a UI.
    pub fn register(&self, requested: &HotkeySpec) -> Result<HotkeyOutcome, HotkeyError> {
        register_with_fallback(requested, |spec| {
            let hotkey = to_hotkey(spec)?;
            self.manager
                .register(hotkey)
                .map_err(|e| HotkeyError::RegistrationFailed {
                    detail: Some(e.to_string()),
                })?;
            let mut slot = self.registered.lock().unwrap();
            if let Some(old) = slot.replace(hotkey) {
                let _ = self.manager.unregister(old);
            }
            self.active_id.store(hotkey.id(), Ordering::Relaxed);
            Ok(())
        })
    }
}

impl WindowsHotkey {
    /// Troca o atalho ativo por `requested` sem reiniciar: desregistra o anterior, registra o novo
    /// e, se estiver ocupado por outro programa, devolve o anterior ao lugar e retorna o erro (sem
    /// cair na reserva: quem pediu precisa saber que o atalho escolhido não ficou ativo).
    pub fn rebind(&self, requested: &HotkeySpec) -> Result<HotkeySpec, HotkeyError> {
        let next = to_hotkey(requested)?;
        let mut slot = self.registered.lock().unwrap();
        let previous = *slot;
        swap_registration(
            previous.as_ref(),
            &next,
            |old| {
                let _ = self.manager.unregister(*old);
            },
            |key| {
                self.manager
                    .register(*key)
                    .map_err(|e| HotkeyError::RegistrationFailed {
                        detail: Some(e.to_string()),
                    })
            },
        )?;
        *slot = Some(next);
        self.active_id.store(next.id(), Ordering::Relaxed);
        Ok(requested.clone())
    }
}

/// Localized labels for the Windows system tray context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLabels {
    pub open: String,
    pub toggle: String,
    pub mini: String,
    pub toggle_expander: String,
    pub expander_enabled: bool,
    pub exit: String,
}

/// Carrega o ícone de bandeja a partir do recurso `.ico` embutido no executável (ID `1` do
/// `winresource`, gerado de `assets/promptlens.ico`) e cai num ícone RGBA da lente âmbar quando
/// o recurso não está presente (ex.: binários de teste).
fn load_tray_icon() -> Result<Icon, TrayError> {
    if let Ok(icon) = Icon::from_resource(1, None) {
        return Ok(icon);
    }
    build_fallback_tray_icon()
}

fn build_fallback_tray_icon() -> Result<Icon, TrayError> {
    const SIZE: usize = 32;
    let mut rgba = Vec::with_capacity(SIZE * SIZE * 4);
    let center = (SIZE as f32 - 1.0) / 2.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 - center;
            let fy = y as f32 - center;
            let dist = (fx * fx + fy * fy).sqrt();
            // Cantos arredondados da base escura.
            let corner_x = fx.abs() - 10.5;
            let corner_y = fy.abs() - 10.5;
            let outside_rounded = corner_x > 0.0
                && corner_y > 0.0
                && (corner_x * corner_x + corner_y * corner_y).sqrt() > 5.0;
            if outside_rounded {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let outer_ring = (dist - 10.2).abs() <= 1.35;
            let inner_ring = (dist - 7.0).abs() <= 0.85;
            let sparkle = (fx.abs() + fy.abs()) <= 3.0
                || (fx.abs() <= 0.9 && fy.abs() <= 4.2)
                || (fy.abs() <= 0.9 && fx.abs() <= 4.2);
            let px = if sparkle {
                [253, 186, 116, 255]
            } else if outer_ring || inner_ring {
                [249, 115, 22, 255]
            } else {
                [22, 22, 26, 255]
            };
            rgba.extend_from_slice(&px);
        }
    }
    Icon::from_rgba(rgba, SIZE as u32, SIZE as u32).map_err(|e| TrayError::IconCreationFailed {
        detail: Some(e.to_string()),
    })
}

pub struct WindowsTray {
    _tray: TrayIcon,
    open: MenuItem,
    toggle: MenuItem,
    mini: MenuItem,
    toggle_expander: MenuItem,
    exit: MenuItem,
}

impl WindowsTray {
    pub fn new(labels: &TrayLabels) -> Result<Self, TrayError> {
        let menu = Menu::new();
        let open = MenuItem::with_id(TRAY_OPEN_ID, &labels.open, true, None);
        let toggle = MenuItem::with_id(TRAY_TOGGLE_ID, &labels.toggle, true, None);
        let mini = MenuItem::with_id(TRAY_MINI_ID, &labels.mini, true, None);
        let toggle_expander = MenuItem::with_id(
            TRAY_TOGGLE_EXPANDER_ID,
            &labels.toggle_expander,
            labels.expander_enabled,
            None,
        );
        let exit = MenuItem::with_id(TRAY_EXIT_ID, &labels.exit, true, None);
        menu.append_items(&[&open, &toggle, &mini, &toggle_expander, &exit])
            .map_err(|e| TrayError::MenuBuildFailed {
                detail: Some(e.to_string()),
            })?;

        let icon = load_tray_icon()?;
        let tray = TrayIconBuilder::new()
            .with_id(TRAY_ID)
            .with_icon(icon)
            .with_tooltip("PromptLens")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| TrayError::TrayCreationFailed {
                detail: Some(e.to_string()),
            })?;
        Ok(Self {
            _tray: tray,
            open,
            toggle,
            mini,
            toggle_expander,
            exit,
        })
    }

    pub fn set_labels(&self, labels: &TrayLabels) {
        self.open.set_text(&labels.open);
        self.toggle.set_text(&labels.toggle);
        self.mini.set_text(&labels.mini);
        self.toggle_expander.set_text(&labels.toggle_expander);
        self.toggle_expander.set_enabled(labels.expander_enabled);
        self.exit.set_text(&labels.exit);
    }

    pub fn on_event(&self, emit: impl Fn(DesktopEvent) + Clone + Send + Sync + 'static) {
        let menu_target = Arc::new(Mutex::new(WindowsPasteBack::default()));
        let click_target = menu_target.clone();
        let click_emit = emit.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                id,
                button,
                button_state: MouseButtonState::Down,
                ..
            } = event
                && id.as_ref() == TRAY_ID
            {
                match button {
                    // tray-icon activates its hidden menu window after this callback.
                    MouseButton::Right => {
                        *click_target.lock().unwrap() = WindowsPasteBack::capture()
                    }
                    MouseButton::Left => {
                        click_emit(DesktopEvent::Open(WindowsPasteBack::capture()))
                    }
                    _ => {}
                }
            }
        }));
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let target = || *menu_target.lock().unwrap();
            match event.id.as_ref() {
                TRAY_OPEN_ID => emit(DesktopEvent::Open(target())),
                TRAY_TOGGLE_ID => emit(DesktopEvent::ToggleMode(target())),
                TRAY_MINI_ID => emit(DesktopEvent::Mini(target())),
                TRAY_TOGGLE_EXPANDER_ID => emit(DesktopEvent::ToggleExpanderPause),
                TRAY_EXIT_ID => emit(DesktopEvent::Exit),
                _ => {}
            }
        }));
    }
}

#[derive(Clone, Copy, Default)]
pub struct WindowsPasteBack {
    // HWNDs identify windows across threads. Keep the numeric value in events.
    previous: isize,
}

impl WindowsPasteBack {
    pub fn capture() -> Self {
        unsafe {
            let hwnd = GetForegroundWindow();
            let mut process = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut process));
            if process == GetCurrentProcessId() {
                return Self::default();
            }
            Self::from_hwnd(hwnd)
        }
    }

    pub fn from_hwnd(previous: HWND) -> Self {
        Self {
            previous: previous.0 as isize,
        }
    }

    /// Constrói um alvo a partir de um `HWND` capturado no momento da tecla, rejeitando
    /// janelas nulas ou pertencentes ao próprio processo do PromptLens.
    pub fn from_external_hwnd(hwnd_raw: isize) -> Option<Self> {
        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        let mut process = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut process));
            if process == 0 || process == GetCurrentProcessId() {
                return None;
            }
        }
        Some(Self { previous: hwnd_raw })
    }

    pub fn previous(&self) -> HWND {
        HWND(self.previous as *mut _)
    }

    pub fn validate_target(&self) -> Result<(), PasteError> {
        if self.previous == 0 {
            return Err(PasteError::NoPreviousWindow);
        }
        if !unsafe { IsWindow(Some(self.previous())) }.as_bool() {
            return Err(PasteError::PreviousWindowClosed);
        }
        Ok(())
    }

    pub fn restore_focus(&self) -> Result<(), PasteError> {
        self.validate_target()?;
        let hwnd = self.previous();
        unsafe {
            if GetForegroundWindow() != hwnd && !SetForegroundWindow(hwnd).as_bool() {
                return Err(PasteError::RestoreFocusDenied);
            }
        }
        Ok(())
    }

    pub fn is_foreground(&self) -> bool {
        (unsafe { GetForegroundWindow() }) == self.previous()
    }

    /// A janela de destino roda como administrador e o PromptLens não: o Windows (UIPI) descarta
    /// a entrada simulada. Nesse caso só dá para deixar o texto na área de transferência.
    pub fn is_target_elevated(&self) -> bool {
        self.previous != 0
            && uipi_blocks(
                is_window_elevated(self.previous()),
                is_current_process_elevated(),
            )
    }

    /// Retorna o nome-base do executável da janela de destino (ex.: `windowsterminal.exe`),
    /// usando apenas `PROCESS_QUERY_LIMITED_INFORMATION`. Retorna `None` em qualquer falha.
    pub fn target_executable_name(&self) -> Option<String> {
        if self.previous == 0 {
            return None;
        }
        window_executable_name(self.previous())
    }

    /// Apaga `count` caracteres digitados na janela de destino enviando pares de `VK_BACK` via
    /// `SendInput`. Respeita UIPI e verifica o foco antes de cada lote. Nunca envia `Enter`.
    pub fn erase_typed_chars(&self, count: usize) -> Result<(), PasteError> {
        if count == 0 {
            return Ok(());
        }
        self.validate_target()?;
        if self.is_target_elevated() {
            return Err(PasteError::ElevatedTarget);
        }
        let mut remaining = count;
        while remaining > 0 {
            if unsafe { GetForegroundWindow() != self.previous() } {
                return Err(PasteError::FocusLostBeforePaste);
            }
            let batch = remaining.min(CURSOR_REWIND_BATCH_STEPS);
            let inputs = backspace_inputs(batch);
            let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
            if sent != inputs.len() as u32 {
                return Err(PasteError::SendInputIncomplete {
                    mode: PasteMode::CtrlV,
                });
            }
            remaining -= batch;
        }
        Ok(())
    }

    /// Apaga `count` caracteres à frente do cursor na janela de destino enviando pares de
    /// `VK_DELETE` estendidos via `SendInput`. Respeita UIPI e verifica o foco antes de cada
    /// lote. Nunca envia `Enter`.
    pub fn erase_forward_chars(&self, count: usize) -> Result<(), PasteError> {
        if count == 0 {
            return Ok(());
        }
        self.validate_target()?;
        if self.is_target_elevated() {
            return Err(PasteError::ElevatedTarget);
        }
        let mut remaining = count;
        while remaining > 0 {
            if unsafe { GetForegroundWindow() != self.previous() } {
                return Err(PasteError::FocusLostBeforePaste);
            }
            let batch = remaining.min(CURSOR_REWIND_BATCH_STEPS);
            let inputs = forward_delete_inputs(batch);
            let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
            if sent != inputs.len() as u32 {
                return Err(PasteError::SendInputIncomplete {
                    mode: PasteMode::CtrlV,
                });
            }
            remaining -= batch;
        }
        Ok(())
    }

    /// Envia `Ctrl+V` ou `Ctrl+Shift+V` (terminais). Nunca envia `Enter`.
    pub fn paste_clipboard_with(&self, mode: PasteMode) -> Result<(), PasteError> {
        self.paste_clipboard_with_rewind(mode, 0)
    }

    /// Envia `Ctrl+V` ou `Ctrl+Shift+V` (terminais) e, quando `cursor_rewind > 0`, aguarda
    /// brevemente o app de destino processar a colagem e envia `cursor_rewind` toques de
    /// `Left Arrow` estendidos para posicionar o cursor em `{{cursor}}`. Nunca envia `Enter`.
    pub fn paste_clipboard_with_rewind(
        &self,
        mode: PasteMode,
        cursor_rewind: usize,
    ) -> Result<(), PasteError> {
        self.validate_target()?;
        if self.is_target_elevated() {
            return Err(PasteError::ElevatedTarget);
        }
        unsafe {
            if GetForegroundWindow() != self.previous() {
                return Err(PasteError::FocusLostBeforePaste);
            }
            let inputs: Vec<INPUT> = match mode {
                PasteMode::CtrlV => vec![
                    key(VK_CONTROL, false),
                    key(VK_V, false),
                    key(VK_V, true),
                    key(VK_CONTROL, true),
                ],
                PasteMode::CtrlShiftV => vec![
                    key(VK_CONTROL, false),
                    key(VK_SHIFT, false),
                    key(VK_V, false),
                    key(VK_V, true),
                    key(VK_SHIFT, true),
                    key(VK_CONTROL, true),
                ],
            };
            if SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) != inputs.len() as u32 {
                return Err(PasteError::SendInputIncomplete { mode });
            }
        }
        if cursor_rewind > 0 {
            std::thread::sleep(PASTE_REWIND_SETTLE_DELAY);
            let mut remaining = cursor_rewind;
            while remaining > 0 {
                if unsafe { GetForegroundWindow() != self.previous() } {
                    break;
                }
                let batch = remaining.min(CURSOR_REWIND_BATCH_STEPS);
                let rewind_inputs = cursor_rewind_inputs(batch);
                let sent =
                    unsafe { SendInput(&rewind_inputs, std::mem::size_of::<INPUT>() as i32) };
                if sent != rewind_inputs.len() as u32 {
                    break;
                }
                remaining -= batch;
            }
        }
        Ok(())
    }

    /// Consulta o elemento focado via Windows UI Automation (`TextPattern::GetSelection`)
    /// sem tocar na área de transferência nem esperar as teclas do atalho subirem.
    /// Deve rodar em uma thread de trabalho (inicializa COM MTA com escopo nesta thread).
    fn query_uia_selection(&self) -> UiaSelectionOutcome {
        let Ok(_com) = ComGuard::init_mta() else {
            return UiaSelectionOutcome::Unsupported;
        };
        let Ok(automation): windows::core::Result<IUIAutomation> =
            (unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) })
        else {
            return UiaSelectionOutcome::Unsupported;
        };
        let Ok(focused) = (unsafe { automation.GetFocusedElement() }) else {
            return UiaSelectionOutcome::Unsupported;
        };
        if !self.is_foreground() {
            return UiaSelectionOutcome::Empty;
        }
        let Ok(pattern) =
            (unsafe { focused.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) })
        else {
            return UiaSelectionOutcome::Unsupported;
        };
        match unsafe { pattern.SupportedTextSelection() } {
            Ok(supported) if supported == SupportedTextSelection_None => {
                return UiaSelectionOutcome::Unsupported;
            }
            Err(_) => return UiaSelectionOutcome::Unsupported,
            Ok(_) => {}
        }
        let Ok(ranges) = (unsafe { pattern.GetSelection() }) else {
            return UiaSelectionOutcome::Unsupported;
        };
        let Ok(count) = (unsafe { ranges.Length() }) else {
            return UiaSelectionOutcome::Unsupported;
        };
        if count <= 0 {
            return UiaSelectionOutcome::Empty;
        }
        let mut combined = String::new();
        for index in 0..count {
            let Ok(range) = (unsafe { ranges.GetElement(index) }) else {
                return UiaSelectionOutcome::Unsupported;
            };
            let Ok(bstr) = (unsafe { range.GetText(-1) }) else {
                return UiaSelectionOutcome::Unsupported;
            };
            let chunk = bstr.to_string();
            if !chunk.is_empty() {
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(&chunk);
            }
        }
        match normalize_selected_text(&combined) {
            Some(text) => UiaSelectionOutcome::Selected(text),
            None => UiaSelectionOutcome::Empty,
        }
    }

    /// Fallback limitado via `Ctrl+C` simulado para controles que não expõem UIA `TextPattern`.
    /// Compartilha `deadline` entre espera de teclas e polling do clipboard, limita o snapshot ao
    /// teto rápido de abertura e garante restauração em background caso o prazo expire após `SendInput`.
    fn capture_selected_text_ctrl_c_fallback(
        &self,
        cancelled: &AtomicBool,
        deadline: std::time::Instant,
    ) -> Option<String> {
        // Com Ctrl/Shift/Alt do atalho global ainda pressionados, o Ctrl+C viraria outro comando.
        let keys_released = poll_until_or_cancel_before(
            deadline,
            FALLBACK_POLL_INTERVAL,
            cancelled,
            paste_keys_released,
            std::thread::sleep,
        );
        if !keys_released
            || !self.is_foreground()
            || !has_send_input_budget(std::time::Instant::now(), deadline)
        {
            return None;
        }
        // Snapshot multi-formato antes do Ctrl+C simulado com teto reduzido no caminho de abertura.
        // Se o clipboard contém payload grande demais ou formato não serializável, pulamos a captura
        // destrutiva para não perder dados nem estourar o orçamento de 150 ms.
        let snapshot = match capture_clipboard_snapshot_with_limit(CLIPBOARD_OPEN_CAPTURE_MAX_BYTES)
        {
            SnapshotCapture::Captured(snapshot) => snapshot,
            SnapshotCapture::Unsafe(_) => return None,
        };
        if cancelled.load(Ordering::Relaxed)
            || !self.is_foreground()
            || !has_send_input_budget(std::time::Instant::now(), deadline)
        {
            return None;
        }
        let before = clipboard_sequence_number();
        let inputs = [
            key(VK_CONTROL, false),
            key(VK_C, false),
            key(VK_C, true),
            key(VK_CONTROL, true),
        ];
        if unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) } != inputs.len() as u32
        {
            return None;
        }
        let updated = poll_until_or_cancel_before(
            deadline,
            FALLBACK_POLL_INTERVAL,
            cancelled,
            || clipboard_sequence_number() != before,
            std::thread::sleep,
        );
        if !updated {
            // O prazo de abertura expirou (ou a captura foi cancelada) depois que SendInput já
            // rodou. Desbloqueamos a UI imediatamente e deixamos uma thread curta em background
            // restaurar o snapshot caso o app alvo termine de copiar logo em seguida.
            if !snapshot.is_empty() {
                spawn_delayed_clipboard_restore(snapshot, before, FALLBACK_CLIPBOARD_RESTORE_GRACE);
            }
            return None;
        }
        let after_copy_seq = clipboard_sequence_number();
        let captured = read_clipboard_text().and_then(|t| normalize_selected_text(&t));
        if !snapshot.is_empty() {
            let _ = restore_clipboard_snapshot_if_unchanged(0, &snapshot, after_copy_seq);
        }
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        captured
    }

    /// Captura o texto selecionado na janela anterior respeitando `deadline` de tempo de parede.
    /// Usa UI Automation primeiro e só cai para `Ctrl+C` limitado quando há orçamento restante.
    /// Deve rodar fora da thread de UI (inicializa COM MTA com escopo na thread de trabalho).
    pub fn capture_selected_text_with_deadline(
        &self,
        cancelled: &AtomicBool,
        deadline: std::time::Instant,
    ) -> Option<String> {
        if cancelled.load(Ordering::Relaxed)
            || std::time::Instant::now() >= deadline
            || self.validate_target().is_err()
            || self.is_target_elevated()
            || !self.is_foreground()
        {
            return None;
        }
        capture_selection_with_fallback(
            cancelled,
            deadline,
            || self.query_uia_selection(),
            |cancel, dl| self.capture_selected_text_ctrl_c_fallback(cancel, dl),
        )
    }

    /// Captura o texto selecionado na janela anterior usando o orçamento padrão de abertura
    /// ([`SELECTION_CAPTURE_OPEN_BUDGET`]). Pode ser cancelada via `cancelled` se um evento mais
    /// novo chegar. Deve rodar fora da thread de UI.
    pub fn capture_selected_text_cancelable(&self, cancelled: &AtomicBool) -> Option<String> {
        self.capture_selected_text_with_deadline(
            cancelled,
            std::time::Instant::now() + SELECTION_CAPTURE_OPEN_BUDGET,
        )
    }

    /// Captura o texto selecionado na janela anterior (atalho sem cancelamento explícito).
    /// Deve rodar fora da thread de UI.
    pub fn capture_selected_text(&self) -> Option<String> {
        let cancelled = AtomicBool::new(false);
        self.capture_selected_text_cancelable(&cancelled)
    }
}

/// Aguarda brevemente em background por uma atualização tardia do clipboard após `SendInput` e
/// restaura `snapshot` via [`restore_clipboard_snapshot_if_unchanged`] sem bloquear a abertura da UI.
fn spawn_delayed_clipboard_restore(
    snapshot: ClipboardSnapshot,
    before_sequence: u32,
    grace: std::time::Duration,
) {
    let _ = std::thread::Builder::new()
        .name("promptlens-clipboard-restore".into())
        .spawn(move || {
            let never_cancelled = AtomicBool::new(false);
            let deadline = std::time::Instant::now() + grace;
            let updated = poll_until_or_cancel_before(
                deadline,
                FALLBACK_POLL_INTERVAL,
                &never_cancelled,
                || clipboard_sequence_number() != before_sequence,
                std::thread::sleep,
            );
            if updated {
                let after_copy_seq = clipboard_sequence_number();
                let _ = restore_clipboard_snapshot_if_unchanged(0, &snapshot, after_copy_seq);
            }
        });
}

struct ComGuard {
    uninitialize: bool,
}

impl ComGuard {
    /// Inicializa COM em modo MTA nesta thread de trabalho. Nunca chamar na thread de UI do GPUI.
    fn init_mta() -> Result<Self, windows::core::HRESULT> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self { uninitialize: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                uninitialize: false,
            })
        } else {
            Err(hr)
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninitialize {
            unsafe { CoUninitialize() };
        }
    }
}

fn process_elevated(process: HANDLE) -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

pub fn is_current_process_elevated() -> bool {
    process_elevated(unsafe { GetCurrentProcess() })
}

/// Sem acesso ao processo da janela (negado) conta como elevada: é o que o UIPI faria.
pub fn is_window_elevated(hwnd: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(process) => {
                let elevated = process_elevated(process);
                let _ = CloseHandle(process);
                elevated
            }
            Err(_) => true,
        }
    }
}

/// Extrai o nome-base do executável dono de `hwnd` usando apenas `PROCESS_QUERY_LIMITED_INFORMATION`.
fn window_executable_name(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut capacity = 512usize;
        let path = loop {
            let mut buf = vec![0u16; capacity];
            let mut len = buf.len() as u32;
            match QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            ) {
                Ok(()) => {
                    let text = String::from_utf16_lossy(&buf[..len as usize]);
                    break Some(text);
                }
                Err(_) if GetLastError() == ERROR_INSUFFICIENT_BUFFER && capacity < 32_768 => {
                    capacity *= 2;
                }
                Err(_) => break None,
            }
        };
        let _ = CloseHandle(process);
        path.as_deref()
            .and_then(normalize_executable_basename)
            .map(str::to_string)
    }
}

pub fn activate_editor(handle: isize) -> Result<(), WindowError> {
    let window = HWND(handle as *mut _);
    unsafe {
        if !IsWindow(Some(window)).as_bool() {
            return Err(WindowError::WindowClosed);
        }
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        let foreground = GetForegroundWindow();
        if foreground == window || SetForegroundWindow(window).as_bool() {
            return Ok(());
        }

        // Share the foreground queue briefly when Windows refuses a transfer.
        // Simulating Alt here would leave menu focus in apps such as Notepad.
        let current_thread = GetCurrentThreadId();
        let foreground_thread = GetWindowThreadProcessId(foreground, None);
        if foreground_thread != 0
            && foreground_thread != current_thread
            && !IsHungAppWindow(foreground).as_bool()
            && AttachThreadInput(current_thread, foreground_thread, true).as_bool()
        {
            let activated = SetForegroundWindow(window).as_bool();
            let _ = AttachThreadInput(current_thread, foreground_thread, false);
            if activated {
                return Ok(());
            }
        }
    }
    Err(WindowError::ActivationDenied)
}

const OPEN_CLIPBOARD_ATTEMPTS: usize = 10;
const OPEN_CLIPBOARD_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(10);

fn clipboard_owner(owner: isize) -> Option<HWND> {
    (owner != 0).then_some(HWND(owner as *mut _))
}

fn retry_open_clipboard<E>(
    attempts: usize,
    mut open: impl FnMut() -> Result<(), E>,
    mut sleep: impl FnMut(),
) -> Result<(), E> {
    let attempts = attempts.max(1);
    let mut last_error = None;
    for attempt in 0..attempts {
        match open() {
            Ok(()) => return Ok(()),
            Err(error) => {
                last_error = Some(error);
                if attempt + 1 < attempts {
                    sleep();
                }
            }
        }
    }
    Err(last_error.expect("attempts is at least 1"))
}

fn open_clipboard_with_retry(owner: isize) -> Result<(), ClipboardError> {
    let hwnd = clipboard_owner(owner);
    retry_open_clipboard(
        OPEN_CLIPBOARD_ATTEMPTS,
        || unsafe { OpenClipboard(hwnd) },
        || std::thread::sleep(OPEN_CLIPBOARD_RETRY_DELAY),
    )
    .map_err(|e| ClipboardError::OpenFailed {
        detail: Some(e.to_string()),
    })
}

pub fn clipboard_sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

struct TempClipboardOwner(Option<HWND>);

impl Drop for TempClipboardOwner {
    fn drop(&mut self) {
        if let Some(hwnd) = self.0 {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

/// `EmptyClipboard` requires a real HWND owner for `SetClipboardData` to succeed.
/// When `owner` is 0 (e.g., headless restore after the PromptLens window closes),
/// create a short-lived message-only window instead of passing `NULL`.
fn ensure_copy_owner(owner: isize) -> (isize, TempClipboardOwner) {
    if owner != 0 {
        return (owner, TempClipboardOwner(None));
    }
    let temp = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
        .ok()
    };
    if let Some(hwnd) = temp {
        return (hwnd.0 as isize, TempClipboardOwner(Some(hwnd)));
    }
    let foreground = unsafe { GetForegroundWindow().0 as isize };
    (foreground, TempClipboardOwner(None))
}

pub fn copy_to_clipboard(owner: isize, text: &str) -> Result<(), ClipboardError> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let (resolved_owner, _owner_guard) = ensure_copy_owner(owner);
    unsafe {
        open_clipboard_with_retry(resolved_owner)?;
        let result = (|| {
            let handle =
                GlobalAlloc(GMEM_MOVEABLE, wide.len() * size_of::<u16>()).map_err(|e| {
                    ClipboardError::AllocationFailed {
                        detail: Some(e.to_string()),
                    }
                })?;
            let ptr = GlobalLock(handle);
            if ptr.is_null() {
                let _ = GlobalFree(Some(handle));
                return Err(ClipboardError::LockFailed);
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr.cast::<u16>(), wide.len());
            let _ = GlobalUnlock(handle);
            const CF_UNICODETEXT: u32 = 13;
            if let Err(error) = EmptyClipboard()
                .and_then(|()| SetClipboardData(CF_UNICODETEXT, Some(HANDLE(handle.0))).map(|_| ()))
            {
                let _ = GlobalFree(Some(handle));
                return Err(ClipboardError::WriteFailed {
                    detail: Some(error.to_string()),
                });
            }
            Ok(())
        })();
        let close = CloseClipboard().map_err(|e| ClipboardError::CloseFailed {
            detail: Some(e.to_string()),
        });
        result.and(close)
    }
}

/// Captura todos os formatos memory-backed (HGLOBAL) da área de transferência do Windows até o
/// limite padrão de [`CLIPBOARD_SNAPSHOT_MAX_BYTES`] (32 MiB).
pub fn capture_clipboard_snapshot() -> SnapshotCapture {
    capture_clipboard_snapshot_with_limit(CLIPBOARD_SNAPSHOT_MAX_BYTES)
}

/// Captura um [`ClipboardSnapshot`] respeitando `max_bytes` no total entre todos os formatos.
pub fn capture_clipboard_snapshot_with_limit(max_bytes: usize) -> SnapshotCapture {
    unsafe {
        if open_clipboard_with_retry(0).is_err() {
            return SnapshotCapture::Unsafe(SnapshotSkipReason::ClipboardUnavailable);
        }
        let outcome = {
            let mut builder = ClipboardSnapshotBuilder::new(max_bytes);
            let mut format = 0u32;
            loop {
                format = EnumClipboardFormats(format);
                if format == 0 {
                    break;
                }
                match classify_clipboard_format(format) {
                    ClipboardFormatKind::SynthesizableNonHGlobal => {
                        builder.record_synthesizable_non_hglobal();
                        continue;
                    }
                    ClipboardFormatKind::UnsupportedNonHGlobal => {
                        builder.record_unsupported_non_hglobal();
                        continue;
                    }
                    ClipboardFormatKind::MemoryBacked => {}
                }
                let Ok(handle) = GetClipboardData(format) else {
                    builder.record_unreadable();
                    continue;
                };
                if handle.0.is_null() {
                    builder.record_unreadable();
                    continue;
                }
                let global = HGLOBAL(handle.0);
                let size = GlobalSize(global);
                if size == 0 {
                    builder.record_unreadable();
                    continue;
                }
                if !builder.can_fit(size) {
                    builder.record_budget_exceeded();
                    break;
                }
                let ptr = GlobalLock(global);
                if ptr.is_null() {
                    builder.record_unreadable();
                    continue;
                }
                let data = std::slice::from_raw_parts(ptr.cast::<u8>(), size).to_vec();
                let _ = GlobalUnlock(global);
                if !builder.push_entry(format, data) {
                    break;
                }
            }
            builder.finish()
        };
        let _ = CloseClipboard();
        outcome
    }
}

/// Restaura todos os formatos de `snapshot` em uma única transação `OpenClipboard`, somente se
/// `GetClipboardSequenceNumber()` ainda coincidir com `expected_sequence`.
/// Retorna `Ok(true)` quando restaurou, `Ok(false)` quando pulou por mudança concorrente.
pub fn restore_clipboard_snapshot_if_unchanged(
    owner: isize,
    snapshot: &ClipboardSnapshot,
    expected_sequence: u32,
) -> Result<bool, ClipboardError> {
    if !should_restore_clipboard(expected_sequence, clipboard_sequence_number()) {
        return Ok(false);
    }
    let (resolved_owner, _owner_guard) = ensure_copy_owner(owner);
    unsafe {
        open_clipboard_with_retry(resolved_owner)?;
        let result = (|| {
            // Revalida sob o lock do clipboard para eliminar corrida entre a leitura e o OpenClipboard.
            if !should_restore_clipboard(expected_sequence, GetClipboardSequenceNumber()) {
                return Ok(false);
            }
            EmptyClipboard().map_err(|e| ClipboardError::WriteFailed {
                detail: Some(format!("EmptyClipboard: {e}")),
            })?;
            for entry in snapshot.entries() {
                let handle = GlobalAlloc(GMEM_MOVEABLE, entry.data.len()).map_err(|e| {
                    ClipboardError::AllocationFailed {
                        detail: Some(e.to_string()),
                    }
                })?;
                let ptr = GlobalLock(handle);
                if ptr.is_null() {
                    let _ = GlobalFree(Some(handle));
                    return Err(ClipboardError::LockFailed);
                }
                std::ptr::copy_nonoverlapping(
                    entry.data.as_ptr(),
                    ptr.cast::<u8>(),
                    entry.data.len(),
                );
                let _ = GlobalUnlock(handle);
                if let Err(error) = SetClipboardData(entry.format, Some(HANDLE(handle.0))) {
                    let _ = GlobalFree(Some(handle));
                    return Err(ClipboardError::WriteFailed {
                        detail: Some(format!("SetClipboardData({}): {error}", entry.format)),
                    });
                }
            }
            Ok(true)
        })();
        let close = CloseClipboard().map_err(|e| ClipboardError::CloseFailed {
            detail: Some(e.to_string()),
        });
        match (result, close) {
            (Ok(restored), Ok(())) => Ok(restored),
            (Err(err), _) => Err(err),
            (Ok(_), Err(err)) => Err(err),
        }
    }
}

/// Texto atual da área de transferência (`CF_UNICODETEXT`), com algumas tentativas porque outro
/// programa pode estar com o clipboard aberto.
pub fn read_clipboard_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return None;
        }
        if open_clipboard_with_retry(0).is_err() {
            return None;
        }
        let text = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            if handle.0.is_null() {
                return None;
            }
            let global = HGLOBAL(handle.0);
            let size = GlobalSize(global);
            if size < size_of::<u16>() {
                return None;
            }
            let ptr = GlobalLock(global);
            if ptr.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), size);
            let text = decode_utf16le_clipboard_bytes(bytes);
            let _ = GlobalUnlock(global);
            text
        })();
        let _ = CloseClipboard();
        text
    }
}

pub fn paste_keys_released() -> bool {
    [
        VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_RETURN, VK_V,
    ]
    .into_iter()
    .all(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } >= 0)
}

/// Informações do monitor ativo: handle Win32 (`0` no fallback `SPI_GETWORKAREA`), área de
/// trabalho útil (`rcWork`, sem a barra de tarefas) em pixels físicos e DPI efetivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveMonitor {
    pub handle: isize,
    pub work_area: Rect,
    pub dpi: u32,
}

impl ActiveMonitor {
    pub fn display_id(&self) -> Option<u64> {
        (self.handle != 0).then_some(self.handle as usize as u64)
    }
}

fn monitor_from_valid_window(hwnd: isize) -> Option<HMONITOR> {
    if hwnd == 0 {
        return None;
    }
    let window = HWND(hwnd as *mut _);
    unsafe {
        if !IsWindow(Some(window)).as_bool() || IsIconic(window).as_bool() {
            return None;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        (!monitor.is_invalid()).then_some(monitor)
    }
}

fn monitor_from_cursor_point((x, y): (i32, i32)) -> Option<HMONITOR> {
    let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    (!monitor.is_invalid()).then_some(monitor)
}

fn monitor_work_area(monitor: HMONITOR) -> Option<Rect> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return None;
    }
    let rc = info.rcWork;
    Some(Rect::new(
        rc.left,
        rc.top,
        rc.right - rc.left,
        rc.bottom - rc.top,
    ))
}

fn monitor_dpi(monitor: HMONITOR, fallback_hwnd: isize) -> u32 {
    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok()
        && dpi_x > 0
    {
        return dpi_x;
    }
    fallback_window_dpi(fallback_hwnd)
}

fn fallback_window_dpi(hwnd: isize) -> u32 {
    if hwnd != 0 {
        let window = HWND(hwnd as *mut _);
        if unsafe { IsWindow(Some(window)) }.as_bool() {
            let dpi = unsafe { GetDpiForWindow(window) };
            if dpi > 0 {
                return dpi;
            }
        }
    }
    STANDARD_DPI
}

fn active_monitor_from_handle(
    resolved: Option<HMONITOR>,
    app_hwnd: isize,
) -> Result<ActiveMonitor, WindowError> {
    if let Some(monitor) = resolved
        && let Some(work_area) = monitor_work_area(monitor)
    {
        let dpi = monitor_dpi(monitor, app_hwnd);
        return Ok(ActiveMonitor {
            handle: monitor.0 as isize,
            work_area,
            dpi,
        });
    }
    let (x, y, w, h) = work_area_rect()?;
    Ok(ActiveMonitor {
        handle: 0,
        work_area: Rect::new(x, y, w, h),
        dpi: fallback_window_dpi(app_hwnd),
    })
}

/// Resolve o monitor ativo (janela anterior → cursor → janela do PromptLens → `SPI_GETWORKAREA`)
/// e devolve sua área de trabalho útil (`rcWork`) e DPI efetivo (`GetDpiForMonitor`).
pub fn active_monitor(previous_hwnd: isize, app_hwnd: isize) -> Result<ActiveMonitor, WindowError> {
    let resolved = resolve_active_monitor(
        (previous_hwnd != 0).then_some(previous_hwnd),
        cursor_pos(),
        (app_hwnd != 0).then_some(app_hwnd),
        monitor_from_valid_window,
        monitor_from_cursor_point,
    );
    active_monitor_from_handle(resolved, app_hwnd)
}

/// Resolve o monitor da janela atual (janela do PromptLens → janela anterior → cursor →
/// `SPI_GETWORKAREA`) e devolve sua área de trabalho útil (`rcWork`) e DPI efetivo
/// (`GetDpiForMonitor`).
pub fn window_monitor(app_hwnd: isize, previous_hwnd: isize) -> Result<ActiveMonitor, WindowError> {
    let resolved = resolve_window_monitor(
        (app_hwnd != 0).then_some(app_hwnd),
        (previous_hwnd != 0).then_some(previous_hwnd),
        cursor_pos(),
        monitor_from_valid_window,
        monitor_from_cursor_point,
    );
    active_monitor_from_handle(resolved, app_hwnd)
}

/// Área de trabalho útil do monitor principal (sem a barra de tarefas), em pixels físicos.
/// Devolve `(esquerda, topo, largura, altura)`; o app é DPI-aware, então é a mesma unidade de
/// `GetCursorPos`/`GetWindowRect`.
pub fn work_area_rect() -> Result<(i32, i32, i32, i32), WindowError> {
    let mut rect = RECT::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut _),
            Default::default(),
        )
        .map_err(|e| WindowError::WorkAreaUnavailable {
            detail: Some(e.to_string()),
        })?;
    }
    Ok((
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    ))
}

/// Converte o tamanho da área desenhável em tamanho externo para SetWindowPos.
fn outer_window_size(hwnd: HWND, width: i32, height: i32) -> Result<(i32, i32), WindowError> {
    let mut outer = RECT::default();
    let mut client = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut outer).and_then(|_| GetClientRect(hwnd, &mut client)) }
        .map_err(|error| WindowError::MeasureFailed {
            detail: Some(error.to_string()),
        })?;
    let insets_x = (outer.right - outer.left) - (client.right - client.left);
    let insets_y = (outer.bottom - outer.top) - (client.bottom - client.top);
    Ok((width + insets_x, height + insets_y))
}

/// Restaura uma janela maximizada para o estado normal antes de medir ou reposicionar,
/// garantindo que transições de Workbench maximizado para Flutuante/Mini não fiquem maximizadas.
fn restore_if_maximized(window: HWND) {
    unsafe {
        if IsZoomed(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
    }
}

/// Encaixa a janela `hwnd` no `corner` da área de trabalho `work_area` com área interna de
/// `width_px × height_px` físicos, `margin_px` de folga e z-order `HWND_TOPMOST` (Modo Mini) ou
/// `HWND_NOTOPMOST`. Não rouba o foco.
pub fn position_window_corner(
    hwnd: isize,
    work_area: Rect,
    corner: Corner,
    width_px: i32,
    height_px: i32,
    margin_px: i32,
    topmost: bool,
) -> Result<(), WindowError> {
    let window = HWND(hwnd as *mut _);
    restore_if_maximized(window);
    let (width, height) = outer_window_size(window, width_px, height_px)?;
    let rect = corner_rect(work_area, corner, width, height, margin_px);
    unsafe {
        SetWindowPos(
            window,
            Some(if topmost {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            }),
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            // Mini usa um tamanho calculado. A validacao padrao de WM_WINDOWPOSCHANGING
            // impõe a largura mínima da moldura e desloca a aba para fora do canto.
            SWP_NOACTIVATE | SWP_NOSENDCHANGING,
        )
        .map_err(|e| WindowError::PositionFailed {
            detail: Some(e.to_string()),
        })
    }
}

/// Encaixa a janela `hwnd` na ancoragem `anchor` (canto ou borda) da área de trabalho `work_area`
/// com área interna de `width_px × height_px` físicos, `ratio` (`0.0..=1.0`) ao longo do eixo
/// livre, `margin_px` de folga e z-order `HWND_TOPMOST` (Modo Mini) ou `HWND_NOTOPMOST`.
/// Não rouba o foco.
#[expect(
    clippy::too_many_arguments,
    reason = "matches Win32 SetWindowPos positioning parameters for dock anchors"
)]
pub fn position_window_dock(
    hwnd: isize,
    work_area: Rect,
    anchor: DockAnchor,
    ratio: f32,
    width_px: i32,
    height_px: i32,
    margin_px: i32,
    topmost: bool,
) -> Result<(), WindowError> {
    let window = HWND(hwnd as *mut _);
    restore_if_maximized(window);
    let (width, height) = outer_window_size(window, width_px, height_px)?;
    let rect = dock_rect(work_area, anchor, ratio, width, height, margin_px);
    unsafe {
        SetWindowPos(
            window,
            Some(if topmost {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            }),
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            SWP_NOACTIVATE | SWP_NOSENDCHANGING,
        )
        .map_err(|e| WindowError::PositionFailed {
            detail: Some(e.to_string()),
        })
    }
}

/// Centraliza a janela na área de trabalho `work_area` com área interna de `width_px × height_px`
/// (restaurando antes se estiver maximizada) e tira o "sempre por cima" (Flutuante/Workbench).
pub fn center_window(
    hwnd: isize,
    work_area: Rect,
    width_px: i32,
    height_px: i32,
) -> Result<(), WindowError> {
    let window = HWND(hwnd as *mut _);
    restore_if_maximized(window);
    let (width, height) = outer_window_size(window, width_px, height_px)?;
    let rect = centered_rect_clamped(work_area, width, height);
    unsafe {
        SetWindowPos(
            window,
            Some(HWND_NOTOPMOST),
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            SWP_NOACTIVATE,
        )
        .map_err(|e| WindowError::PositionFailed {
            detail: Some(e.to_string()),
        })
    }
}

const MIN_SIZE_SUBCLASS_ID: usize = 1;
const MINI_SNAP_SUBCLASS_ID: usize = 2;

static MINI_SNAP_ENABLED: AtomicBool = AtomicBool::new(false);
static PENDING_MINI_SNAP: Mutex<Option<(DockAnchor, u16)>> = Mutex::new(None);

/// Ativa ou desativa o snap magnético ao soltar a janela após arrastar (`WM_EXITSIZEMOVE`).
pub fn set_mini_drag_snap_enabled(hwnd: isize, enabled: bool) -> Result<(), WindowError> {
    MINI_SNAP_ENABLED.store(enabled, Ordering::Relaxed);
    if !enabled {
        *PENDING_MINI_SNAP.lock().unwrap() = None;
        return Ok(());
    }
    let installed = unsafe {
        SetWindowSubclass(
            HWND(hwnd as *mut _),
            Some(mini_snap_proc),
            MINI_SNAP_SUBCLASS_ID,
            0,
        )
    };
    if installed.as_bool() {
        Ok(())
    } else {
        Err(WindowError::PositionFailed {
            detail: Some("SetWindowSubclass(mini_snap) failed".into()),
        })
    }
}

/// Consome a última ancoragem gravada pelo snap magnético após arrastar o Modo Mini.
pub fn take_pending_mini_snap() -> Option<(DockAnchor, u16)> {
    PENDING_MINI_SNAP.lock().unwrap().take()
}

unsafe extern "system" fn mini_snap_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(mini_snap_proc), id) };
    }
    let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    if msg == WM_EXITSIZEMOVE
        && MINI_SNAP_ENABLED.load(Ordering::Relaxed)
        && !unsafe { IsIconic(hwnd) }.as_bool()
    {
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
            let win_rect = Rect::new(
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
            );
            let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
            let work = (!monitor.is_invalid())
                .then(|| monitor_work_area(monitor))
                .flatten()
                .or_else(|| {
                    work_area_rect()
                        .ok()
                        .map(|(x, y, w, h)| Rect::new(x, y, w, h))
                });
            if let Some(work_area) = work {
                let dpi = if !monitor.is_invalid() {
                    monitor_dpi(monitor, hwnd.0 as isize)
                } else {
                    fallback_window_dpi(hwnd.0 as isize)
                };
                let threshold = (MINI_CORNER_SNAP_THRESHOLD_LOGICAL * scale_factor_from_dpi(dpi))
                    .round() as i32;
                let (anchor, ratio) = snap_to_dock(work_area, win_rect, threshold);
                let target =
                    dock_rect(work_area, anchor, ratio, win_rect.width, win_rect.height, 0);
                let _ = unsafe {
                    SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        target.x,
                        target.y,
                        target.width,
                        target.height,
                        SWP_NOACTIVATE | SWP_NOSENDCHANGING,
                    )
                };
                *PENDING_MINI_SNAP.lock().unwrap() = Some((anchor, ratio_to_permille(ratio)));
            }
        }
    }
    result
}

/// Define o tamanho mínimo da área cliente (pixels lógicos) para o redimensionamento; `(0, 0)`
/// remove o piso. Pode ser chamada de novo a qualquer momento, na thread dona da janela.
pub fn set_window_min_size(hwnd: isize, width: u16, height: u16) -> Result<(), WindowError> {
    let data = (usize::from(width) << 16) | usize::from(height);
    let installed = unsafe {
        SetWindowSubclass(
            HWND(hwnd as *mut _),
            Some(min_size_proc),
            MIN_SIZE_SUBCLASS_ID,
            data,
        )
    };
    if installed.as_bool() {
        Ok(())
    } else {
        Err(WindowError::MinSizeFailed)
    }
}

/// Janela que recebeu `SIZE_MINIMIZED` por último e ainda não foi restaurada.
static MINIMIZED_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Diz se este `WM_SIZE` é o primeiro depois de a janela sair do estado minimizado.
fn is_restore_from_minimized(hwnd: isize, wparam: usize) -> bool {
    if wparam == SIZE_MINIMIZED as usize {
        MINIMIZED_WINDOW.store(hwnd, Ordering::Relaxed);
        return false;
    }
    MINIMIZED_WINDOW
        .compare_exchange(hwnd, 0, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
}

unsafe extern "system" fn min_size_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(min_size_proc), id) };
    }
    let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    if msg == WM_SIZE && is_restore_from_minimized(hwnd.0 as isize, wparam.0) {
        // No primeiro WM_SIZE após restaurar, o GPUI atualiza o layout mas não a área desenhada. Se o
        // tamanho mudou com a janela minimizada, parte dela ficaria preta; a repetição ajusta as duas.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    }
    let (width, height) = ((data >> 16) as i32, (data & 0xFFFF) as i32);
    if msg == WM_GETMINMAXINFO && width > 0 && !unsafe { IsIconic(hwnd) }.as_bool() {
        let dpi = unsafe { GetDpiForWindow(hwnd) } as i32;
        if let Ok((width, height)) = outer_window_size(hwnd, width * dpi / 96, height * dpi / 96) {
            // SAFETY: em WM_GETMINMAXINFO o lparam aponta para um MINMAXINFO válido.
            let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            info.ptMinTrackSize.x = width;
            info.ptMinTrackSize.y = height;
        }
    }
    result
}

/// Posição global do cursor em pixels físicos (funciona mesmo com a janela sem foco).
pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point).ok()? };
    Some((point.x, point.y))
}

/// Retângulo atual da janela em pixels físicos.
pub fn window_rect(hwnd: isize) -> Option<Rect> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut rect).ok()? };
    Some(Rect::new(
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    ))
}

pub fn trim_working_set() {
    unsafe {
        if !K32EmptyWorkingSet(GetCurrentProcess()).as_bool() {
            eprintln!(
                "PromptLens: trim do working set falhou: {}",
                windows::core::Error::from_thread()
            );
        }
    }
}

const PASTE_REWIND_SETTLE_DELAY: std::time::Duration = std::time::Duration::from_millis(50);
const CURSOR_REWIND_BATCH_STEPS: usize = 64;

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                ..Default::default()
            },
        },
    }
}

fn extended_key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let flags = if up {
        KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
    } else {
        KEYEVENTF_EXTENDEDKEY
    };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn cursor_rewind_inputs(steps: usize) -> Vec<INPUT> {
    let mut inputs = Vec::with_capacity(steps.saturating_mul(2));
    for _ in 0..steps {
        inputs.push(extended_key(VK_LEFT, false));
        inputs.push(extended_key(VK_LEFT, true));
    }
    inputs
}

fn backspace_inputs(steps: usize) -> Vec<INPUT> {
    let mut inputs = Vec::with_capacity(steps.saturating_mul(2));
    for _ in 0..steps {
        inputs.push(key(VK_BACK, false));
        inputs.push(key(VK_BACK, true));
    }
    inputs
}

fn forward_delete_inputs(steps: usize) -> Vec<INPUT> {
    let mut inputs = Vec::with_capacity(steps.saturating_mul(2));
    for _ in 0..steps {
        inputs.push(extended_key(VK_DELETE, false));
        inputs.push(extended_key(VK_DELETE, true));
    }
    inputs
}

// -------------------------------------------------------------------------------------------
// Hook de teclado de baixo nível (WH_KEYBOARD_LL) para expansão automática de gatilhos
// -------------------------------------------------------------------------------------------

const LLKHF_LOWER_IL_INJECTED_BIT: u32 = 0x0000_0002;
const KEY_HOOK_CHANNEL_CAPACITY: usize = 128;

/// Evento bruto capturado no callback de `WH_KEYBOARD_LL` (sem I/O nem tradução pesada).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RawKeyboardEvent {
    pub foreground_hwnd: isize,
    pub vk_code: u32,
    pub scan_code: u32,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub caps_lock: bool,
}

/// Resultado da tradução de um [`RawKeyboardEvent`] na thread de trabalho (fora do callback do hook).
#[derive(Clone, PartialEq, Eq)]
pub enum TranslatedKeyKind {
    Text(String),
    Backspace,
    Clear,
    Ignore,
}

/// Evento de teclado traduzido com a janela externa em foco.
#[derive(Clone)]
pub struct TranslatedKeyEvent {
    pub target: WindowsPasteBack,
    pub kind: TranslatedKeyKind,
}

static HOOK_EVENT_TX: Mutex<Option<std::sync::mpsc::SyncSender<RawKeyboardEvent>>> =
    Mutex::new(None);
// Bit 0: Caps Lock active toggle state. Bit 1: VK_CAPITAL currently held down.
const CAPS_BIT_ACTIVE: u8 = 0b01;
const CAPS_BIT_PRESSED: u8 = 0b10;
static HOOK_CAPS_STATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static DEAD_KEY_COMPOSER: Mutex<crate::key_translation::DeadKeyComposer> =
    Mutex::new(crate::key_translation::DeadKeyComposer::default_const());

fn hook_caps_on_keydown() -> bool {
    let mut cur = HOOK_CAPS_STATE.load(std::sync::atomic::Ordering::Relaxed);
    loop {
        let next = if (cur & CAPS_BIT_PRESSED) == 0 {
            (cur ^ CAPS_BIT_ACTIVE) | CAPS_BIT_PRESSED
        } else {
            cur
        };
        match HOOK_CAPS_STATE.compare_exchange_weak(
            cur,
            next,
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
        ) {
            Ok(_) => return (next & CAPS_BIT_ACTIVE) != 0,
            Err(observed) => cur = observed,
        }
    }
}

fn hook_caps_on_keyup() {
    HOOK_CAPS_STATE.fetch_and(!CAPS_BIT_PRESSED, std::sync::atomic::Ordering::Relaxed);
}

fn is_key_down_async(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(i32::from(vk.0)) < 0 }
}

unsafe extern "system" fn low_level_keyboard_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 {
        let msg = wparam.0 as u32;
        let is_keydown = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_keyup = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        if is_keydown || is_keyup {
            // SAFETY: When `code == HC_ACTION`, Windows guarantees `lparam` points to a valid
            // `KBDLLHOOKSTRUCT` for the duration of this callback.
            let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let caps_lock = if kb.vkCode == u32::from(VK_CAPITAL.0) {
                if is_keydown {
                    hook_caps_on_keydown()
                } else {
                    hook_caps_on_keyup();
                    (HOOK_CAPS_STATE.load(std::sync::atomic::Ordering::Relaxed) & CAPS_BIT_ACTIVE)
                        != 0
                }
            } else {
                (HOOK_CAPS_STATE.load(std::sync::atomic::Ordering::Relaxed) & CAPS_BIT_ACTIVE) != 0
            };
            let injected_mask = LLKHF_INJECTED.0 | LLKHF_LOWER_IL_INJECTED_BIT;
            if is_keydown && (kb.flags.0 & injected_mask) == 0 {
                let foreground_hwnd = unsafe { GetForegroundWindow() }.0 as isize;
                let event = RawKeyboardEvent {
                    foreground_hwnd,
                    vk_code: kb.vkCode,
                    scan_code: kb.scanCode,
                    ctrl: is_key_down_async(VK_CONTROL),
                    alt: is_key_down_async(VK_MENU),
                    shift: is_key_down_async(VK_SHIFT),
                    win: is_key_down_async(VK_LWIN) || is_key_down_async(VK_RWIN),
                    caps_lock,
                };
                if let Ok(guard) = HOOK_EVENT_TX.try_lock()
                    && let Some(tx) = guard.as_ref()
                {
                    let _ = tx.try_send(event);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Cliques observados enquanto o hook está ativo; só a contagem é guardada, nunca a posição.
static POINTER_PRESS_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static POINTER_HOOK_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn is_pointer_press_message(msg: u32) -> bool {
    matches!(
        msg,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
    )
}

unsafe extern "system" fn low_level_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 && is_pointer_press_message(wparam.0 as u32) {
        POINTER_PRESS_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Retorna `true` quando a tecla `Backspace` não está pressionada.
pub fn backspace_released() -> bool {
    !is_key_down_async(VK_BACK)
}

/// Contador de cliques do mouse, usado para saber se o cursor de texto pode ter mudado de lugar.
///
/// Retorna `None` quando o hook de mouse não está ativo e, portanto, cliques passariam despercebidos.
pub fn pointer_press_epoch() -> Option<u64> {
    POINTER_HOOK_ACTIVE
        .load(std::sync::atomic::Ordering::SeqCst)
        .then(|| POINTER_PRESS_EPOCH.load(std::sync::atomic::Ordering::SeqCst))
}

/// Gerencia uma thread dedicada com loop de mensagens Win32 para instalar e remover
/// `WH_KEYBOARD_LL` sob demanda (nunca instala o hook quando desativado ou pausado).
pub struct WindowsKeyboardHook {
    thread_id: u32,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

impl WindowsKeyboardHook {
    /// Instala o hook `WH_KEYBOARD_LL` em uma thread dedicada e devolve o canal de eventos brutos.
    pub fn start() -> Result<(Self, std::sync::mpsc::Receiver<RawKeyboardEvent>), KeyboardHookError>
    {
        let (event_tx, event_rx) = std::sync::mpsc::sync_channel(KEY_HOOK_CHANNEL_CAPACITY);
        let initial_caps = unsafe { (GetKeyState(i32::from(VK_CAPITAL.0)) & 0x0001) != 0 };
        let initial_pressed = is_key_down_async(VK_CAPITAL);
        let initial_bits = (if initial_caps { CAPS_BIT_ACTIVE } else { 0 })
            | (if initial_pressed { CAPS_BIT_PRESSED } else { 0 });
        HOOK_CAPS_STATE.store(initial_bits, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut composer) = DEAD_KEY_COMPOSER.lock() {
            composer.clear();
        }
        {
            let mut slot = HOOK_EVENT_TX.lock().unwrap();
            *slot = Some(event_tx);
        }

        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<u32, String>>(1);
        let join_handle = std::thread::Builder::new()
            .name("promptlens-kbd-hook".into())
            .spawn(move || {
                let thread_id = unsafe { GetCurrentThreadId() };
                let mut msg = MSG::default();
                // Garante que a fila de mensagens da thread exista antes de sinalizar prontidão
                // para que `PostThreadMessageW(WM_QUIT)` nunca falhe por corrida na inicialização.
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                }
                let hook = unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), None, 0)
                };
                let hook: HHOOK = match hook {
                    Ok(h) => h,
                    Err(err) => {
                        let _ = ready_tx.send(Err(err.to_string()));
                        return;
                    }
                };
                // Sem o hook de mouse a expansão continua funcionando, mas o undo fica indisponível.
                let mouse_hook =
                    unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0) }
                        .ok();
                POINTER_HOOK_ACTIVE
                    .store(mouse_hook.is_some(), std::sync::atomic::Ordering::SeqCst);
                let _ = ready_tx.send(Ok(thread_id));
                loop {
                    let status = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                    if status.0 <= 0 {
                        break;
                    }
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                POINTER_HOOK_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
                if let Some(mouse_hook) = mouse_hook {
                    let _ = unsafe { UnhookWindowsHookEx(mouse_hook) };
                }
                let _ = unsafe { UnhookWindowsHookEx(hook) };
            })
            .map_err(|err| {
                if let Ok(mut slot) = HOOK_EVENT_TX.lock() {
                    *slot = None;
                }
                KeyboardHookError::ThreadSpawnFailed {
                    detail: Some(err.to_string()),
                }
            })?;

        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok((
                Self {
                    thread_id,
                    join_handle: Some(join_handle),
                },
                event_rx,
            )),
            Ok(Err(detail)) => {
                if let Ok(mut slot) = HOOK_EVENT_TX.lock() {
                    *slot = None;
                }
                let _ = join_handle.join();
                Err(KeyboardHookError::InstallFailed {
                    detail: Some(detail),
                })
            }
            Err(_) => {
                if let Ok(mut slot) = HOOK_EVENT_TX.lock() {
                    *slot = None;
                }
                let _ = join_handle.join();
                Err(KeyboardHookError::InstallFailed { detail: None })
            }
        }
    }

    /// Remove imediatamente o hook `WH_KEYBOARD_LL` e encerra a thread dedicada.
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        if let Ok(mut slot) = HOOK_EVENT_TX.lock() {
            *slot = None;
        }
        if self.thread_id != 0 {
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            self.thread_id = 0;
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WindowsKeyboardHook {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

/// Traduz um [`RawKeyboardEvent`] na thread consumidora usando o layout de teclado da janela em
/// foco (`ToUnicodeEx` com flag `0x04` para nunca corromper teclas mortas).
///
/// Retorna `None` quando a janela em foco pertence ao próprio processo do PromptLens ou é nula.
pub fn translate_raw_key_event(event: RawKeyboardEvent) -> Option<TranslatedKeyEvent> {
    let Some(target) = WindowsPasteBack::from_external_hwnd(event.foreground_hwnd) else {
        if let Ok(mut composer) = DEAD_KEY_COMPOSER.lock() {
            composer.clear();
        }
        return None;
    };

    let vk = VIRTUAL_KEY(event.vk_code as u16);

    // Modificadores isolados não alteram nem limpam o buffer.
    if matches!(
        vk,
        VK_SHIFT
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_CONTROL
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_MENU
            | VK_LMENU
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
            | VK_CAPITAL
            | VK_NUMLOCK
            | VK_SCROLL
    ) {
        return Some(TranslatedKeyEvent {
            target,
            kind: TranslatedKeyKind::Ignore,
        });
    }

    // Atalhos com Win, Ctrl (sem AltGr) ou Alt (sem AltGr) limpam o buffer.
    let is_alt_gr = event.ctrl && event.alt;
    if event.win || ((event.ctrl || event.alt) && !is_alt_gr) {
        return Some(TranslatedKeyEvent {
            target,
            kind: TranslatedKeyKind::Clear,
        });
    }

    if vk == VK_BACK {
        return Some(TranslatedKeyEvent {
            target,
            kind: TranslatedKeyKind::Backspace,
        });
    }

    // Teclas de navegação / submissão limpam o buffer.
    if matches!(
        vk,
        VK_LEFT
            | VK_RIGHT
            | VK_UP
            | VK_DOWN
            | VK_HOME
            | VK_END
            | VK_PRIOR
            | VK_NEXT
            | VK_DELETE
            | VK_ESCAPE
            | VK_RETURN
    ) {
        return Some(TranslatedKeyEvent {
            target,
            kind: TranslatedKeyKind::Clear,
        });
    }

    let mut key_state = [0u8; 256];
    if event.shift {
        key_state[usize::from(VK_SHIFT.0)] = 0x80;
    }
    if event.ctrl {
        key_state[usize::from(VK_CONTROL.0)] = 0x80;
    }
    if event.alt {
        key_state[usize::from(VK_MENU.0)] = 0x80;
    }
    if event.caps_lock {
        key_state[usize::from(VK_CAPITAL.0)] = 0x01;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetKeyboardLayout(id_thread: u32) -> isize;
        fn ToUnicodeEx(
            w_virt_key: u32,
            w_scan_code: u32,
            lp_key_state: *const u8,
            pwsz_buff: *mut u16,
            cch_buff: i32,
            w_flags: u32,
            dwhkl: isize,
        ) -> i32;
    }

    let fg_thread = unsafe { GetWindowThreadProcessId(target.previous(), None) };
    let hkl = unsafe { GetKeyboardLayout(fg_thread) };
    let mut utf16 = [0u16; 8];
    // Flag `0x04` (Windows 10 1607+) evita alterar o estado de teclas mortas da janela ativa.
    const TO_UNICODE_PRESERVE_DEAD_KEYS: u32 = 0x04;
    let count = unsafe {
        ToUnicodeEx(
            event.vk_code,
            event.scan_code,
            key_state.as_ptr(),
            utf16.as_mut_ptr(),
            utf16.len() as i32,
            TO_UNICODE_PRESERVE_DEAD_KEYS,
            hkl,
        )
    };
    if count < 0 {
        let len = (-count) as usize;
        let slice_len = len.min(utf16.len());
        let action = if let Ok(mut composer) = DEAD_KEY_COMPOSER.lock() {
            composer.on_dead_key(event.foreground_hwnd, &utf16[..slice_len])
        } else {
            crate::key_translation::DecodedKeyAction::Ignore
        };
        let kind = match action {
            crate::key_translation::DecodedKeyAction::Text(t) => TranslatedKeyKind::Text(t),
            crate::key_translation::DecodedKeyAction::Clear => TranslatedKeyKind::Clear,
            crate::key_translation::DecodedKeyAction::Ignore => TranslatedKeyKind::Ignore,
        };
        return Some(TranslatedKeyEvent { target, kind });
    }
    if count == 0 {
        return Some(TranslatedKeyEvent {
            target,
            kind: TranslatedKeyKind::Ignore,
        });
    }
    let slice_len = (count as usize).min(utf16.len());
    let action = if let Ok(mut composer) = DEAD_KEY_COMPOSER.lock() {
        composer.on_unicode_output(event.foreground_hwnd, &utf16[..slice_len])
    } else {
        crate::key_translation::DecodedKeyAction::Clear
    };
    let kind = match action {
        crate::key_translation::DecodedKeyAction::Text(t) => TranslatedKeyKind::Text(t),
        crate::key_translation::DecodedKeyAction::Clear => TranslatedKeyKind::Clear,
        crate::key_translation::DecodedKeyAction::Ignore => TranslatedKeyKind::Ignore,
    };
    Some(TranslatedKeyEvent { target, kind })
}

// -------------------------------------------------------------------------------------------
// Terminal externo, abrir arquivo e iniciar com o Windows
// -------------------------------------------------------------------------------------------

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).exists()))
}

/// Abre o Windows Terminal (`wt.exe -d <pasta>`), com reserva para `pwsh.exe`/`powershell.exe`.
pub struct WindowsTerminalLauncher;

impl TerminalLauncher for WindowsTerminalLauncher {
    fn launch(&self, request: &LaunchRequest) -> Result<(), TerminalLaunchError> {
        use std::os::windows::process::CommandExt;
        if let Some(dir) = &request.dir
            && !dir.is_dir()
        {
            return Err(TerminalLaunchError::ProjectDirNotFound(dir.clone()));
        }
        let prompt_file = write_prompt_file(&request.prompt)?;
        let plans = plan_launch(request, &prompt_file, &on_path);
        let mut last = TerminalLaunchError::NoTerminalAvailable;
        for plan in plans {
            let mut cmd = std::process::Command::new(&plan.program);
            cmd.args(&plan.args);
            if let Some(cwd) = &plan.cwd {
                cmd.current_dir(cwd);
            }
            cmd.creation_flags(if plan.new_console {
                CREATE_NEW_CONSOLE
            } else {
                CREATE_NO_WINDOW
            });
            match cmd.spawn() {
                Ok(_) => return Ok(()),
                Err(e) => {
                    last = TerminalLaunchError::SpawnFailed {
                        program: plan.program,
                        detail: Some(e.to_string()),
                    };
                }
            }
        }
        let _ = std::fs::remove_file(&prompt_file);
        Err(last)
    }
}

/// Grava o prompt em `%TEMP%\promptlens-launch\` (o script do terminal lê e apaga o arquivo) e
/// remove restos com mais de uma hora.
fn write_prompt_file(prompt: &str) -> Result<PathBuf, TerminalLaunchError> {
    let dir = std::env::temp_dir().join("promptlens-launch");
    std::fs::create_dir_all(&dir).map_err(|e| TerminalLaunchError::TempDirFailed {
        detail: Some(e.to_string()),
    })?;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let stale = std::time::Duration::from_secs(3600);
        for entry in entries.flatten() {
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok());
            if old.is_some_and(|age| age > stale) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = dir.join(format!("prompt-{}-{nanos}.txt", std::process::id()));
    std::fs::write(&path, prompt).map_err(|e| TerminalLaunchError::PromptFileWriteFailed {
        detail: Some(e.to_string()),
    })?;
    Ok(path)
}

const NOTIFY_CLEANUP_DELAY: std::time::Duration = std::time::Duration::from_secs(8);
static NEXT_NOTIFY_ID: AtomicU32 = AtomicU32::new(1);

/// Codifica `text` em UTF-16 dentro de um buffer fixo terminado em NUL, sem cortar pares substitutos.
fn encode_wide_fixed<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0u16; N];
    if N <= 1 {
        return out;
    }
    let max_units = N - 1;
    let mut pos = 0;
    for ch in text.chars() {
        let mut buf = [0u16; 2];
        let encoded = ch.encode_utf16(&mut buf);
        if pos + encoded.len() > max_units {
            break;
        }
        out[pos..pos + encoded.len()].copy_from_slice(encoded);
        pos += encoded.len();
    }
    out
}

fn build_notify_icon_data(hwnd: HWND, id: u32, title: &str, body: &str) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: id,
        uFlags: NIF_INFO | NIF_TIP,
        szTip: encode_wide_fixed::<128>("PromptLens"),
        szInfo: encode_wide_fixed::<256>(body),
        szInfoTitle: encode_wide_fixed::<64>(title),
        dwInfoFlags: NIIF_WARNING,
        ..Default::default()
    }
}

/// Envia notificações do Windows via `Shell_NotifyIconW` sem bloquear a thread de UI.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsNotifier;

impl WindowsNotifier {
    fn notify_with_cleanup_delay(
        &self,
        title: &str,
        body: &str,
        cleanup_delay: std::time::Duration,
    ) -> Result<(), String> {
        let title = title.to_string();
        let body = body.to_string();
        let id = NEXT_NOTIFY_ID.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("promptlens-notify".into())
            .spawn(move || {
                let hwnd = unsafe {
                    CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        w!("STATIC"),
                        w!(""),
                        WINDOW_STYLE(0),
                        0,
                        0,
                        0,
                        0,
                        Some(HWND_MESSAGE),
                        None,
                        None,
                        None,
                    )
                };
                let hwnd = match hwnd {
                    Ok(hwnd) => hwnd,
                    Err(e) => {
                        let _ = tx.send(Err(format!("CreateWindowExW: {e}")));
                        return;
                    }
                };
                let data = build_notify_icon_data(hwnd, id, &title, &body);
                let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() };
                if !added {
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                    let _ = tx.send(Err("Shell_NotifyIconW(NIM_ADD) falhou".into()));
                    return;
                }
                let _ = tx.send(Ok(()));
                if !cleanup_delay.is_zero() {
                    std::thread::sleep(cleanup_delay);
                }
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &data);
                    let _ = DestroyWindow(hwnd);
                }
            })
            .map_err(|e| format!("não foi possível criar thread de notificação: {e}"))?;
        rx.recv()
            .map_err(|_| "thread de notificação encerrou inesperadamente".to_string())?
    }
}

impl Notifier for WindowsNotifier {
    fn notify(&self, title: &str, body: &str) -> Result<(), String> {
        self.notify_with_cleanup_delay(title, body, NOTIFY_CLEANUP_DELAY)
    }
}

/// Abre arquivos no VS Code/Cursor (`-g caminho:linha`) ou no editor padrão do Windows.
pub struct WindowsFileOpener;

impl FileOpener for WindowsFileOpener {
    fn open(&self, request: &OpenRequest) -> Result<(), FileOpenError> {
        use std::os::windows::process::CommandExt;
        if !request.path.exists() {
            return Err(FileOpenError::FileNotFound(request.path.clone()));
        }
        let mut last = None;
        for plan in plan_open(request) {
            match plan {
                OpenPlan::Program { program, args } => {
                    let mut cmd = std::process::Command::new(&program);
                    cmd.args(&args).creation_flags(CREATE_NO_WINDOW);
                    match cmd.spawn() {
                        Ok(_) => return Ok(()),
                        Err(e) => {
                            last = Some(FileOpenError::EditorLaunchFailed {
                                program,
                                detail: Some(e.to_string()),
                            });
                        }
                    }
                }
                OpenPlan::SystemDefault(path) => {
                    let wide: Vec<u16> = path
                        .as_os_str()
                        .to_string_lossy()
                        .encode_utf16()
                        .chain(Some(0))
                        .collect();
                    let result = unsafe {
                        ShellExecuteW(
                            None,
                            w!("open"),
                            PCWSTR(wide.as_ptr()),
                            PCWSTR::null(),
                            PCWSTR::null(),
                            SW_SHOWNORMAL,
                        )
                    };
                    // ShellExecute devolve um valor > 32 quando funciona.
                    if result.0 as usize > 32 {
                        return Ok(());
                    }
                    last = Some(FileOpenError::SystemDefaultFailed {
                        code: result.0 as usize,
                    });
                }
            }
        }
        Err(last.unwrap_or(FileOpenError::SystemDefaultFailed { code: 0 }))
    }
}

/// Lê um valor string do Registro do Windows (`REG_SZ` / `REG_EXPAND_SZ`).
/// Retorna `Ok(None)` quando a subchave ou o valor não existem (`ERROR_FILE_NOT_FOUND`).
fn query_registry_string(
    root: HKEY,
    subkey: &[u16],
    name: &str,
) -> Result<Option<String>, AutostartError> {
    let mut key = HKEY::default();
    let open_status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if open_status.0 == 2 {
        return Ok(None); // ERROR_FILE_NOT_FOUND
    }
    open_status
        .ok()
        .map_err(|e| AutostartError::RegistryOpenFailed {
            detail: Some(e.to_string()),
        })?;

    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let mut len = 0u32;
    let result = unsafe {
        let probe = RegQueryValueExW(key, PCWSTR(wide.as_ptr()), None, None, None, Some(&mut len));
        if probe.0 == 2 {
            let _ = RegCloseKey(key);
            return Ok(None);
        }
        if let Err(e) = probe.ok() {
            let _ = RegCloseKey(key);
            return Err(AutostartError::RegistryReadFailed {
                detail: Some(e.to_string()),
            });
        }
        if len == 0 {
            let _ = RegCloseKey(key);
            return Ok(Some(String::new()));
        }
        let mut buf = vec![0u16; (len as usize).div_ceil(2) + 1];
        let mut bytes = (buf.len() * 2) as u32;
        let status = RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        );
        status.ok().map(|()| {
            let units = (bytes as usize / 2).min(buf.len());
            String::from_utf16_lossy(&buf[..units])
                .trim_end_matches('\0')
                .to_string()
        })
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    result
        .map(Some)
        .map_err(|e| AutostartError::RegistryReadFailed {
            detail: Some(e.to_string()),
        })
}

/// Lê os valores brutos de `Path` do usuário (`HKCU\Environment`) e da máquina
/// (`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment`).
/// Chaves ausentes, vazias ou inacessíveis são omitidas sem falhar.
pub fn registry_path_values() -> Vec<String> {
    const SOURCES: &[(HKEY, &str)] = &[
        (HKEY_CURRENT_USER, "Environment"),
        (
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
    ];
    SOURCES
        .iter()
        .filter_map(|&(root, subkey)| {
            let wide_subkey: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
            query_registry_string(root, &wide_subkey, "Path")
                .ok()
                .flatten()
        })
        .filter(|v| !v.is_empty())
        .collect()
}

/// `RunKeyStore` sobre `HKCU\<subkey>` (por padrão a chave `Run` do Windows).
pub struct RegistryRunKey {
    subkey: Vec<u16>,
}

impl Default for RegistryRunKey {
    fn default() -> Self {
        Self::at(RUN_KEY_PATH)
    }
}

impl RegistryRunKey {
    /// Outra subchave de `HKCU` (testes manuais usam uma descartável).
    pub fn at(subkey: &str) -> Self {
        Self {
            subkey: subkey.encode_utf16().chain(Some(0)).collect(),
        }
    }

    fn open(
        &self,
        access: windows::Win32::System::Registry::REG_SAM_FLAGS,
        create: bool,
    ) -> Result<Option<HKEY>, AutostartError> {
        let mut key = HKEY::default();
        let status = unsafe {
            if create {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(self.subkey.as_ptr()),
                    None,
                    PCWSTR::null(),
                    REG_OPTION_NON_VOLATILE,
                    access,
                    None,
                    &mut key,
                    None,
                )
            } else {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(self.subkey.as_ptr()),
                    None,
                    access,
                    &mut key,
                )
            }
        };
        if status.0 == 2 {
            return Ok(None); // ERROR_FILE_NOT_FOUND
        }
        status
            .ok()
            .map_err(|e| AutostartError::RegistryOpenFailed {
                detail: Some(e.to_string()),
            })?;
        Ok(Some(key))
    }
}

impl RunKeyStore for RegistryRunKey {
    fn get(&self, name: &str) -> Result<Option<String>, AutostartError> {
        query_registry_string(HKEY_CURRENT_USER, &self.subkey, name)
    }

    fn set(&self, name: &str, value: &str) -> Result<(), AutostartError> {
        let key = self
            .open(KEY_SET_VALUE, true)?
            .ok_or(AutostartError::RegistryKeyUnavailable)?;
        let wide_name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let data: Vec<u8> = value
            .encode_utf16()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        let status =
            unsafe { RegSetValueExW(key, PCWSTR(wide_name.as_ptr()), None, REG_SZ, Some(&data)) };
        unsafe {
            let _ = RegCloseKey(key);
        }
        status
            .ok()
            .map_err(|e| AutostartError::RegistryWriteFailed {
                detail: Some(e.to_string()),
            })
    }

    fn remove(&self, name: &str) -> Result<(), AutostartError> {
        let Some(key) = self.open(KEY_SET_VALUE, false)? else {
            return Ok(());
        };
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let status = unsafe { RegDeleteValueW(key, PCWSTR(wide.as_ptr())) };
        unsafe {
            let _ = RegCloseKey(key);
        }
        if status.0 == 2 {
            return Ok(());
        }
        status
            .ok()
            .map_err(|e| AutostartError::RegistryDeleteFailed {
                detail: Some(e.to_string()),
            })
    }
}

// ---------------------------------------------------------------------------
// Instância única (mutex nomeado + evento de ativação)
// ---------------------------------------------------------------------------

/// A compilação de desenvolvimento roda ao lado do app instalado, sem ativá-lo nem ser barrada por ele.
const SINGLE_INSTANCE_BASE: &str = if cfg!(debug_assertions) {
    "Local\\PromptLens.SingleInstance.Dev"
} else {
    "Local\\PromptLens.SingleInstance"
};

fn encode_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Resultado da tentativa de adquirir a trava de instância única no Windows.
pub enum SingleInstanceStatus {
    /// Esta é a primeira instância; mantenha o guarda vivo até o encerramento.
    Primary(SingleInstance),
    /// Outra instância já está em execução (e foi sinalizada para abrir a janela, se pedido).
    AlreadyRunning,
}

/// Guarda de instância única baseado em mutex nomeado + evento auto-reset do Windows.
pub struct SingleInstance {
    mutex: isize,
    activate_event: isize,
    shutdown_event: isize,
    listener: Option<std::thread::JoinHandle<()>>,
}

impl SingleInstance {
    /// Garante apenas uma instância do PromptLens na sessão atual do Windows.
    ///
    /// Se outra instância já existir e `signal_existing` for `true`, sinaliza o evento de ativação
    /// para trazer a janela existente à frente.
    pub fn acquire(signal_existing: bool) -> Result<SingleInstanceStatus, String> {
        Self::acquire_named(SINGLE_INSTANCE_BASE, signal_existing)
    }

    fn acquire_named(
        base_name: &str,
        signal_existing: bool,
    ) -> Result<SingleInstanceStatus, String> {
        let mutex_name = encode_wide_nul(base_name);
        let event_name = encode_wide_nul(&format!("{base_name}.Activate"));
        // SAFETY: `mutex_name` e `event_name` são buffers UTF-16 terminados em NUL válidos durante
        // as chamadas Win32; todos os handles abertos são fechados em erro ou em `Drop`.
        unsafe {
            let mutex = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr()))
                .map_err(|e| format!("CreateMutexW failed: {e}"))?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(mutex);
                if signal_existing
                    && let Ok(event) =
                        OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_name.as_ptr()))
                {
                    let _ = SetEvent(event);
                    let _ = CloseHandle(event);
                }
                return Ok(SingleInstanceStatus::AlreadyRunning);
            }
            let activate_event = match CreateEventW(None, false, false, PCWSTR(event_name.as_ptr()))
            {
                Ok(h) => h,
                Err(e) => {
                    let _ = CloseHandle(mutex);
                    return Err(format!("CreateEventW(activate) failed: {e}"));
                }
            };
            let shutdown_event = match CreateEventW(None, true, false, PCWSTR::null()) {
                Ok(h) => h,
                Err(e) => {
                    let _ = CloseHandle(activate_event);
                    let _ = CloseHandle(mutex);
                    return Err(format!("CreateEventW(shutdown) failed: {e}"));
                }
            };
            Ok(SingleInstanceStatus::Primary(Self {
                mutex: mutex.0 as isize,
                activate_event: activate_event.0 as isize,
                shutdown_event: shutdown_event.0 as isize,
                listener: None,
            }))
        }
    }

    /// Inicia a thread que escuta sinais de ativação enviados por novas tentativas de abrir o app.
    pub fn on_activate(&mut self, emit: impl Fn(DesktopEvent) + Send + 'static) {
        if self.listener.is_some() {
            return;
        }
        let activate_raw = self.activate_event;
        let shutdown_raw = self.shutdown_event;
        let handle = std::thread::Builder::new()
            .name("promptlens-single-instance".into())
            .spawn(move || {
                let handles = [
                    HANDLE(activate_raw as *mut _),
                    HANDLE(shutdown_raw as *mut _),
                ];
                loop {
                    // SAFETY: os handles pertencem a `SingleInstance`, que sinaliza `shutdown_event`
                    // e faz `join()` nesta thread antes de fechá-los no `Drop`.
                    let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                    if wait == WAIT_OBJECT_0 {
                        emit(DesktopEvent::Open(WindowsPasteBack::capture()));
                    } else {
                        break;
                    }
                }
            })
            .ok();
        self.listener = handle;
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: sinaliza o encerramento, aguarda a thread terminar e só então fecha os handles.
        unsafe {
            let _ = SetEvent(HANDLE(self.shutdown_event as *mut _));
        }
        if let Some(listener) = self.listener.take() {
            let _ = listener.join();
        }
        unsafe {
            let _ = CloseHandle(HANDLE(self.shutdown_event as *mut _));
            let _ = CloseHandle(HANDLE(self.activate_event as *mut _));
            let _ = CloseHandle(HANDLE(self.mutex as *mut _));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn min_size_floor_follows_the_latest_call_and_can_be_removed() {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SWP_NOMOVE, SWP_NOZORDER, WINDOW_EX_STYLE,
            WS_OVERLAPPEDWINDOW,
        };

        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!(""),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                800,
                600,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let hwnd = window.0 as isize;
        let shrunk_width = || {
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            unsafe { SetWindowPos(window, None, 0, 0, 200, 100, flags) }.unwrap();
            window_rect(hwnd).unwrap().width
        };

        set_window_min_size(hwnd, 640, 400).unwrap();
        assert!(shrunk_width() >= 640);
        set_window_min_size(hwnd, 0, 0).unwrap();
        assert_eq!(shrunk_width(), 200);
        unsafe { DestroyWindow(window) }.unwrap();
    }

    #[test]
    fn only_the_first_size_after_minimizing_counts_as_a_restore() {
        use windows::Win32::UI::WindowsAndMessaging::SIZE_RESTORED;
        let (min, normal) = (SIZE_MINIMIZED as usize, SIZE_RESTORED as usize);
        assert!(!is_restore_from_minimized(7, normal));
        assert!(!is_restore_from_minimized(7, min));
        assert!(!is_restore_from_minimized(8, normal), "outra janela");
        assert!(is_restore_from_minimized(7, normal));
        assert!(!is_restore_from_minimized(7, normal));
    }

    #[test]
    fn work_area_and_cursor_are_readable() {
        if let Ok((_, _, w, h)) = work_area_rect() {
            assert!(w > 0 && h > 0);
        }
        if let Ok(monitor) = active_monitor(0, 0) {
            assert!(monitor.work_area.width > 0 && monitor.work_area.height > 0);
            assert!(monitor.dpi >= STANDARD_DPI);
        }
        // Sem sessão interativa o cursor pode faltar; quando existe, cai numa coordenada finita.
        let _ = cursor_pos();
    }

    use super::*;

    /// Registro real, mas numa subchave descartável (nunca na `Run` do usuário). Rode com
    /// `cargo test -p promptlens-platform -- --ignored registry`.
    #[test]
    #[ignore = "toca no registro (subchave descartável em HKCU)"]
    fn registry_run_key_round_trips_in_a_scratch_key() {
        let store = RegistryRunKey::at(&format!(r"Software\PromptLensTest\{}", std::process::id()));
        assert_eq!(store.get("PromptLens").unwrap(), None);
        store
            .set("PromptLens", r#""C:\x y\promptlens.exe" --tray"#)
            .unwrap();
        assert_eq!(
            store.get("PromptLens").unwrap().as_deref(),
            Some(r#""C:\x y\promptlens.exe" --tray"#)
        );
        store.remove("PromptLens").unwrap();
        store.remove("PromptLens").unwrap();
        assert_eq!(store.get("PromptLens").unwrap(), None);
        // Limpa a subchave descartável.
        let _ = std::process::Command::new("reg")
            .args([
                "delete",
                &format!(r"HKCU\Software\PromptLensTest\{}", std::process::id()),
                "/f",
            ])
            .output();
    }

    #[test]
    #[ignore = "lê as chaves de Path do Registro do Windows"]
    fn registry_path_values_reads_non_empty_entries() {
        let values = registry_path_values();
        assert!(
            !values.is_empty(),
            "esperava ao menos um Path no Registro (HKCU ou HKLM)"
        );
        assert!(values.iter().all(|v| !v.is_empty()));
    }

    #[test]
    fn hotkey_specs_map_to_global_hotkey_codes() {
        for text in [
            "Ctrl+Shift+Space",
            "Ctrl+Alt+P",
            "Alt+Space",
            "Ctrl+Shift+P",
            "Win+Shift+K",
            "Ctrl+1",
            "Ctrl+F5",
            "Ctrl+Up",
            "Alt+Enter",
        ] {
            let spec = HotkeySpec::parse(text).unwrap();
            assert!(to_hotkey(&spec).is_ok(), "{text}");
        }
        assert_ne!(
            to_hotkey(&HotkeySpec::parse("Ctrl+Alt+P").unwrap())
                .unwrap()
                .id(),
            to_hotkey(&HotkeySpec::parse("Ctrl+Shift+P").unwrap())
                .unwrap()
                .id()
        );
    }

    #[test]
    fn every_recorder_key_and_preset_maps_to_a_global_hotkey() {
        let mut keys: Vec<String> = ('A'..='Z').map(String::from).collect();
        keys.extend(('0'..='9').map(String::from));
        keys.extend((1..=12).map(|n| format!("F{n}")));
        keys.push("Space".into());
        let mut ids = std::collections::HashSet::new();
        for key in keys {
            let spec = HotkeySpec::parse(&format!("Ctrl+Alt+{key}")).unwrap();
            let hotkey = to_hotkey(&spec).unwrap_or_else(|e| panic!("{key}: {e}"));
            assert!(ids.insert(hotkey.id()), "id repetido para {key}");
        }
        for preset in crate::traits::PRESET_HOTKEYS {
            assert!(
                to_hotkey(&HotkeySpec::parse(preset).unwrap()).is_ok(),
                "{preset}"
            );
        }
    }

    #[test]
    fn rebind_swaps_live_and_keeps_the_previous_when_the_new_one_is_taken() {
        let spec = |t: &str| HotkeySpec::parse(t).unwrap();
        let (a, b, c) = (
            spec("Ctrl+Alt+Shift+F10"),
            spec("Ctrl+Alt+Shift+F11"),
            spec("Ctrl+Alt+Shift+F12"),
        );
        let first = WindowsHotkey::new().unwrap();
        let other = WindowsHotkey::new().unwrap();
        first.register(&a).unwrap();
        // outro "programa" segura B
        other.register(&b).unwrap();

        // B está ocupado: erro, e A continua ativo.
        assert!(first.rebind(&b).is_err());
        assert_eq!(
            first.active_id.load(Ordering::Relaxed),
            to_hotkey(&a).unwrap().id()
        );
        assert!(
            other.rebind(&b).is_ok(),
            "re-registrar o mesmo atalho funciona"
        );

        // C está livre: A é liberado (outro gerenciador consegue pegá-lo) e C fica ativo.
        assert_eq!(first.rebind(&c).unwrap(), c);
        assert_eq!(
            first.active_id.load(Ordering::Relaxed),
            to_hotkey(&c).unwrap().id()
        );
        let probe = WindowsHotkey::new().unwrap();
        assert!(probe.rebind(&a).is_ok(), "A foi desregistrado");
        assert!(probe.rebind(&c).is_err(), "C está registrado por `first`");
    }

    #[test]
    fn the_test_process_is_not_elevated_unless_the_runner_is() {
        // Só garante que a consulta funciona (não trava nem entra em pânico) para este processo.
        let _ = is_current_process_elevated();
        assert!(!is_window_elevated(HWND::default()));
    }

    #[test]
    fn rejects_null_window_handle_before_touching_clipboard() {
        let err = WindowsPasteBack::default()
            .paste_clipboard_with(PasteMode::CtrlV)
            .unwrap_err();
        assert_eq!(err, PasteError::NoPreviousWindow);
    }

    #[test]
    fn rejects_invalid_window_handle_before_touching_clipboard() {
        let err = WindowsPasteBack::from_hwnd(HWND(std::ptr::dangling_mut()))
            .paste_clipboard_with(PasteMode::CtrlV)
            .unwrap_err();
        assert_eq!(err, PasteError::PreviousWindowClosed);
    }

    #[test]
    fn paste_clipboard_with_rewind_rejects_invalid_targets_before_rewind() {
        let err = WindowsPasteBack::default()
            .paste_clipboard_with_rewind(PasteMode::CtrlV, 4)
            .unwrap_err();
        assert_eq!(err, PasteError::NoPreviousWindow);

        let err = WindowsPasteBack::from_hwnd(HWND(std::ptr::dangling_mut()))
            .paste_clipboard_with_rewind(PasteMode::CtrlShiftV, 4)
            .unwrap_err();
        assert_eq!(err, PasteError::PreviousWindowClosed);
    }

    #[test]
    fn cursor_rewind_inputs_emits_extended_left_arrow_pairs() {
        assert!(cursor_rewind_inputs(0).is_empty());

        let inputs = cursor_rewind_inputs(3);
        assert_eq!(inputs.len(), 6);
        for pair in inputs.as_chunks::<2>().0 {
            assert_eq!(pair[0].r#type, INPUT_KEYBOARD);
            assert_eq!(pair[1].r#type, INPUT_KEYBOARD);
            let down = unsafe { pair[0].Anonymous.ki };
            let up = unsafe { pair[1].Anonymous.ki };
            assert_eq!(down.wVk, VK_LEFT);
            assert_eq!(down.dwFlags, KEYEVENTF_EXTENDEDKEY);
            assert_eq!(up.wVk, VK_LEFT);
            assert_eq!(up.dwFlags, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP);
        }
    }

    #[test]
    fn clipboard_owner_maps_zero_to_none_and_nonzero_to_hwnd() {
        assert_eq!(clipboard_owner(0), None);
        assert_eq!(clipboard_owner(42), Some(HWND(42isize as *mut _)));
    }

    #[test]
    fn ensure_copy_owner_creates_valid_hwnd_when_zero() {
        let (nonzero, guard) = ensure_copy_owner(42);
        assert_eq!(nonzero, 42);
        assert_eq!(guard.0, None);

        let (resolved, guard) = ensure_copy_owner(0);
        assert_ne!(resolved, 0);
        assert!(unsafe { IsWindow(Some(HWND(resolved as *mut _))).as_bool() });
        drop(guard);
        assert!(!unsafe { IsWindow(Some(HWND(resolved as *mut _))).as_bool() });
    }

    #[test]
    fn retry_open_clipboard_succeeds_after_transient_contention() {
        let mut attempts = 0;
        let mut sleeps = 0;
        let result = retry_open_clipboard(
            OPEN_CLIPBOARD_ATTEMPTS,
            || {
                attempts += 1;
                if attempts < 4 { Err("busy") } else { Ok(()) }
            },
            || sleeps += 1,
        );
        assert_eq!(result, Ok(()));
        assert_eq!(attempts, 4);
        assert_eq!(sleeps, 3);
    }

    #[test]
    fn retry_open_clipboard_returns_last_error_after_exhaustion() {
        let mut attempts = 0;
        let mut sleeps = 0;
        let result: Result<(), usize> = retry_open_clipboard(
            OPEN_CLIPBOARD_ATTEMPTS,
            || {
                attempts += 1;
                Err(attempts)
            },
            || sleeps += 1,
        );
        assert_eq!(result, Err(OPEN_CLIPBOARD_ATTEMPTS));
        assert_eq!(attempts, OPEN_CLIPBOARD_ATTEMPTS);
        assert_eq!(sleeps, OPEN_CLIPBOARD_ATTEMPTS - 1);
    }

    #[test]
    fn encode_wide_fixed_preserves_nul_and_surrogate_boundaries() {
        let empty = encode_wide_fixed::<4>("");
        assert_eq!(empty, [0, 0, 0, 0]);

        let ascii = encode_wide_fixed::<6>("hello world");
        assert_eq!(String::from_utf16_lossy(&ascii[..5]), "hello");
        assert_eq!(ascii[5], 0);

        // Emoji ocupa 2 unidades UTF-16: com limite de 3 unidades úteis (N = 4), cabe "a" + emoji
        // (3 unidades), e não deve incluir um segundo emoji pela metade.
        let with_emoji = encode_wide_fixed::<4>("a🚀🔥");
        assert_eq!(String::from_utf16_lossy(&with_emoji[..3]), "a🚀");
        assert_eq!(with_emoji[3], 0);

        // Com N = 3 (2 unidades úteis), "a" ocupa 1 e "🚀" (2 unidades) não cabe sem cortar.
        let boundary = encode_wide_fixed::<3>("a🚀");
        assert_eq!(String::from_utf16_lossy(&boundary[..1]), "a");
        assert_eq!(boundary[1], 0);
        assert_eq!(boundary[2], 0);
    }

    #[test]
    fn build_notify_icon_data_populates_shell_fields() {
        let data = build_notify_icon_data(
            HWND(42isize as *mut _),
            7,
            "PromptLens — Falha ao colar",
            "Seu prompt está na área de transferência.",
        );
        assert_eq!(data.cbSize, size_of::<NOTIFYICONDATAW>() as u32);
        assert_eq!(data.uID, 7);
        assert_eq!(data.uFlags, NIF_INFO | NIF_TIP);
        assert_eq!(data.dwInfoFlags, NIIF_WARNING);
        let tip_len = data.szTip.iter().position(|&c| c == 0).unwrap();
        assert_eq!(
            String::from_utf16_lossy(&data.szTip[..tip_len]),
            "PromptLens"
        );
        let title_len = data.szInfoTitle.iter().position(|&c| c == 0).unwrap();
        assert_eq!(
            String::from_utf16_lossy(&data.szInfoTitle[..title_len]),
            "PromptLens — Falha ao colar"
        );
        let body_len = data.szInfo.iter().position(|&c| c == 0).unwrap();
        assert_eq!(
            String::from_utf16_lossy(&data.szInfo[..body_len]),
            "Seu prompt está na área de transferência."
        );
    }

    #[test]
    fn capture_selected_text_returns_none_immediately_for_null_or_cancelled() {
        let before_seq = clipboard_sequence_number();
        let started = std::time::Instant::now();
        assert_eq!(WindowsPasteBack::default().capture_selected_text(), None);
        assert!(started.elapsed() < std::time::Duration::from_millis(50));

        let cancelled = AtomicBool::new(true);
        let started_cancel = std::time::Instant::now();
        assert_eq!(
            WindowsPasteBack::capture().capture_selected_text_cancelable(&cancelled),
            None
        );
        assert!(started_cancel.elapsed() < std::time::Duration::from_millis(50));
        assert_eq!(clipboard_sequence_number(), before_seq);
    }

    #[test]
    fn fallback_tray_icon_builds_valid_icon() {
        assert!(build_fallback_tray_icon().is_ok());
    }

    #[test]
    fn backspace_inputs_emits_vk_back_down_up_pairs_without_enter() {
        let inputs = backspace_inputs(3);
        assert_eq!(inputs.len(), 6);
        for pair in inputs.as_chunks::<2>().0 {
            let down = unsafe { pair[0].Anonymous.ki };
            let up = unsafe { pair[1].Anonymous.ki };
            assert_eq!(down.wVk, VK_BACK);
            assert_eq!(down.dwFlags, Default::default());
            assert_eq!(up.wVk, VK_BACK);
            assert_eq!(up.dwFlags, KEYEVENTF_KEYUP);
        }
    }

    #[test]
    fn pointer_press_messages_cover_every_button_and_ignore_movement() {
        for msg in [
            WM_LBUTTONDOWN,
            WM_RBUTTONDOWN,
            WM_MBUTTONDOWN,
            WM_XBUTTONDOWN,
        ] {
            assert!(is_pointer_press_message(msg));
        }
        // WM_MOUSEMOVE, WM_LBUTTONUP e WM_MOUSEWHEEL não movem o cursor de texto.
        for msg in [0x0200, 0x0202, 0x020A] {
            assert!(!is_pointer_press_message(msg));
        }
    }

    #[test]
    fn forward_delete_inputs_emits_extended_vk_delete_pairs_without_enter() {
        assert!(forward_delete_inputs(0).is_empty());

        let inputs = forward_delete_inputs(3);
        assert_eq!(inputs.len(), 6);
        for pair in inputs.as_chunks::<2>().0 {
            assert_eq!(pair[0].r#type, INPUT_KEYBOARD);
            assert_eq!(pair[1].r#type, INPUT_KEYBOARD);
            let down = unsafe { pair[0].Anonymous.ki };
            let up = unsafe { pair[1].Anonymous.ki };
            assert_eq!(down.wVk, VK_DELETE);
            assert_eq!(down.dwFlags, KEYEVENTF_EXTENDEDKEY);
            assert_eq!(up.wVk, VK_DELETE);
            assert_eq!(up.dwFlags, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP);
        }
    }

    #[test]
    fn single_instance_blocks_second_launch_and_signals_primary() {
        let unique = format!(
            "Local\\PromptLens.TestSingleInstance.{}.{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let primary = SingleInstance::acquire_named(&unique, true).expect("primary acquire");
        let mut primary = match primary {
            SingleInstanceStatus::Primary(guard) => guard,
            SingleInstanceStatus::AlreadyRunning => panic!("expected Primary"),
        };

        let (tx, rx) = std::sync::mpsc::channel();
        primary.on_activate(move |_event| {
            let _ = tx.send(());
        });

        let second = SingleInstance::acquire_named(&unique, true).expect("second acquire");
        assert!(matches!(second, SingleInstanceStatus::AlreadyRunning));

        rx.recv_timeout(std::time::Duration::from_secs(2))
            .expect("primary should receive activation signal from second instance");

        drop(primary);

        let reacquired =
            SingleInstance::acquire_named(&unique, true).expect("reacquire after drop");
        assert!(matches!(reacquired, SingleInstanceStatus::Primary(_)));
    }
}
