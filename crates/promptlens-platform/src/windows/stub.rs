//! Non-Windows stub for `promptlens_platform::windows` so workspace unit tests compile and run on Linux/macOS.

use crate::autostart::RunKeyStore;
use crate::geometry::Corner;
use crate::opener::OpenRequest;
use crate::terminal::LaunchRequest;
use crate::traits::{
    FileOpener, GlobalHotkey, HotkeyOutcome, HotkeySpec, PasteMode, TerminalLauncher,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLabels {
    pub open: String,
    pub toggle: String,
    pub mini: String,
    pub exit: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsPasteBack;

impl WindowsPasteBack {
    pub fn capture() -> Self {
        Self
    }

    pub fn validate_target(self) -> Result<(), String> {
        Err("unsupported on non-Windows".into())
    }

    pub fn is_target_elevated(self) -> bool {
        false
    }

    pub fn restore_focus(self) -> Result<(), String> {
        Err("unsupported on non-Windows".into())
    }

    pub fn is_foreground(self) -> bool {
        false
    }

    pub fn paste_clipboard_with(self, _mode: PasteMode) -> Result<(), String> {
        Err("unsupported on non-Windows".into())
    }

    pub fn capture_selected_text(self) -> Option<String> {
        None
    }
}

#[derive(Debug, Clone, Copy)]
pub enum DesktopEvent {
    Open(WindowsPasteBack),
    ToggleMode(WindowsPasteBack),
    Mini(WindowsPasteBack),
    Exit,
}

pub struct WindowsHotkey;

impl WindowsHotkey {
    pub fn new() -> Result<Self, String> {
        Err("unsupported on non-Windows".into())
    }

    pub fn on_open(&self, _emit: impl Fn(DesktopEvent) + Send + Sync + 'static) {}

    pub fn register(&self, _requested: &HotkeySpec) -> Result<HotkeyOutcome, String> {
        Err("unsupported on non-Windows".into())
    }

    pub fn rebind(&self, _requested: &HotkeySpec) -> Result<HotkeySpec, String> {
        Err("unsupported on non-Windows".into())
    }
}

impl GlobalHotkey for WindowsHotkey {
    fn register_prompt_lens(&self) -> Result<(), String> {
        Err("unsupported on non-Windows".into())
    }
}

pub struct WindowsTray;

impl WindowsTray {
    pub fn new(_labels: &TrayLabels) -> Result<Self, String> {
        Err("unsupported on non-Windows".into())
    }

    pub fn set_labels(&self, _labels: &TrayLabels) {}

    pub fn on_event(&self, _emit: impl Fn(DesktopEvent) + Clone + Send + Sync + 'static) {}
}

pub struct WindowsTerminalLauncher;

impl TerminalLauncher for WindowsTerminalLauncher {
    fn launch(&self, _request: &LaunchRequest) -> Result<(), String> {
        Err("unsupported on non-Windows".into())
    }
}

pub struct WindowsFileOpener;

impl FileOpener for WindowsFileOpener {
    fn open(&self, _request: &OpenRequest) -> Result<(), String> {
        Err("unsupported on non-Windows".into())
    }
}

#[derive(Default)]
pub struct RegistryRunKey(());

impl RunKeyStore for RegistryRunKey {
    fn get(&self, _name: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    fn set(&self, _name: &str, _value: &str) -> Result<(), String> {
        Err("unsupported on non-Windows".into())
    }

    fn remove(&self, _name: &str) -> Result<(), String> {
        Ok(())
    }
}

pub fn activate_editor(_hwnd: isize) -> Result<(), String> {
    Ok(())
}

pub fn copy_to_clipboard(_hwnd: isize, _text: &str) -> Result<(), String> {
    Err("unsupported on non-Windows".into())
}

pub fn paste_keys_released() -> bool {
    true
}

pub fn trim_working_set() {}

pub fn cursor_pos() -> Option<(i32, i32)> {
    None
}

pub fn window_rect(_hwnd: isize) -> Option<crate::geometry::Rect> {
    None
}

pub fn position_window_corner(
    _hwnd: isize,
    _corner: Corner,
    _width: i32,
    _height: i32,
    _margin: i32,
    _topmost: bool,
) -> Result<(), String> {
    Ok(())
}

pub fn center_window(_hwnd: isize, _width: i32, _height: i32) -> Result<(), String> {
    Ok(())
}
