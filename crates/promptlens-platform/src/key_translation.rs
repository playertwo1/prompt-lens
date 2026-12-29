//! Pure key translation helpers shared by the Windows low-level keyboard hook consumer:
//! - Safe Caps Lock toggle tracking without relying on stale thread-local `GetKeyState`.
//! - Dead-key diacritic composition (e.g. ABNT2 acute/grave/circumflex/tilde/diaeresis)
//!   while keeping `TO_UNICODE_PRESERVE_DEAD_KEYS` (`0x04`) so the target window keyboard
//!   state is never mutated.
//! - Multi-character `ToUnicodeEx` output preservation so `TriggerRollingBuffer` stays
//!   synchronized with the target editor's `backspace_count`.

/// Result of translating a raw keystroke (portable representation for unit tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodedKeyAction {
    /// One or more printable characters (including multi-character dead-key or ligature output).
    Text(String),
    /// Clear the rolling trigger buffer (e.g. control character or uncomposable dead-key state).
    Clear,
    /// Ignore without altering the rolling buffer (e.g. initial dead-key press).
    Ignore,
}

/// Tracks Caps Lock toggle state safely across a windowless hook thread.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CapsLockTracker {
    active: bool,
    pressed: bool,
}

impl CapsLockTracker {
    pub const fn new(initial_active: bool) -> Self {
        Self::new_with_pressed(initial_active, false)
    }

    pub const fn new_with_pressed(initial_active: bool, initial_pressed: bool) -> Self {
        Self {
            active: initial_active,
            pressed: initial_pressed,
        }
    }

    pub const fn is_active(self) -> bool {
        self.active
    }

    pub const fn is_pressed(self) -> bool {
        self.pressed
    }

    /// Updates state when a `VK_CAPITAL` keydown arrives (toggling only on a fresh press edge)
    /// and returns the resulting toggle state.
    pub fn on_caps_lock_keydown(&mut self) -> bool {
        if !self.pressed {
            self.pressed = true;
            self.active = !self.active;
        }
        self.active
    }

    /// Clears the held-down flag when a `VK_CAPITAL` keyup arrives so the next press can toggle.
    pub fn on_caps_lock_keyup(&mut self) {
        self.pressed = false;
    }
}

/// Tracks a pending dead-key diacritic per foreground `HWND` on the consumer thread.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DeadKeyComposer {
    pending: Option<(isize, char)>,
}

impl DeadKeyComposer {
    pub const fn default_const() -> Self {
        Self { pending: None }
    }

    pub fn clear(&mut self) {
        self.pending = None;
    }

    /// Records a dead-key press (`ToUnicodeEx` returned `< 0`) for `hwnd`.
    pub fn on_dead_key(&mut self, hwnd: isize, utf16: &[u16]) -> DecodedKeyAction {
        let decoded = String::from_utf16_lossy(utf16);
        if let Some(diacritic) = decoded.chars().next() {
            self.pending = Some((hwnd, diacritic));
        } else {
            self.pending = None;
        }
        DecodedKeyAction::Ignore
    }

    /// Resolves a normal `ToUnicodeEx` output (`count > 0`) for `hwnd`, composing any
    /// pending dead-key diacritic from the same window.
    pub fn on_unicode_output(&mut self, hwnd: isize, utf16: &[u16]) -> DecodedKeyAction {
        let decoded = String::from_utf16_lossy(utf16);
        let mut chars = decoded.chars();
        let Some(first) = chars.next() else {
            self.pending = None;
            return DecodedKeyAction::Ignore;
        };

        let pending_for_hwnd = self
            .pending
            .take()
            .and_then(|(pending_hwnd, diacritic)| (pending_hwnd == hwnd).then_some(diacritic));

        if let Some(dead) = pending_for_hwnd {
            if let Some(composed) = compose_dead_key(dead, first) {
                let mut out = String::new();
                out.push(composed);
                for ch in chars {
                    if is_printable_or_whitespace(ch) {
                        out.push(ch);
                    } else {
                        return DecodedKeyAction::Clear;
                    }
                }
                return DecodedKeyAction::Text(out);
            }
            // Uncomposable dead key + base key: clear the rolling buffer so backspace_count
            // never diverges from what the target application actually inserted.
            return DecodedKeyAction::Clear;
        }

        let mut out = String::with_capacity(decoded.len());
        for ch in decoded.chars() {
            if is_printable_or_whitespace(ch) {
                out.push(ch);
            } else {
                return DecodedKeyAction::Clear;
            }
        }
        if out.is_empty() {
            DecodedKeyAction::Ignore
        } else {
            DecodedKeyAction::Text(out)
        }
    }
}

fn is_printable_or_whitespace(ch: char) -> bool {
    ch == '\t' || ch == ' ' || !ch.is_control()
}

/// Composes common dead-key diacritics (including Brazilian ABNT2 & US-International layouts)
/// with the following base character.
pub fn compose_dead_key(dead: char, base: char) -> Option<char> {
    if base == ' ' {
        return Some(match dead {
            '\u{0301}' => '´',
            '\u{0300}' => '`',
            '\u{0302}' => '^',
            '\u{0303}' => '~',
            '\u{0308}' => '¨',
            other => other,
        });
    }
    match dead {
        '´' | '\'' | '\u{0301}' => match base {
            'a' => Some('á'),
            'e' => Some('é'),
            'i' => Some('í'),
            'o' => Some('ó'),
            'u' => Some('ú'),
            'y' => Some('ý'),
            'c' => Some('ç'),
            'A' => Some('Á'),
            'E' => Some('É'),
            'I' => Some('Í'),
            'O' => Some('Ó'),
            'U' => Some('Ú'),
            'Y' => Some('Ý'),
            'C' => Some('Ç'),
            _ => None,
        },
        '`' | '\u{0300}' => match base {
            'a' => Some('à'),
            'e' => Some('è'),
            'i' => Some('ì'),
            'o' => Some('ò'),
            'u' => Some('ù'),
            'A' => Some('À'),
            'E' => Some('È'),
            'I' => Some('Ì'),
            'O' => Some('Ò'),
            'U' => Some('Ù'),
            _ => None,
        },
        '^' | '\u{0302}' => match base {
            'a' => Some('â'),
            'e' => Some('ê'),
            'i' => Some('î'),
            'o' => Some('ô'),
            'u' => Some('û'),
            'A' => Some('Â'),
            'E' => Some('Ê'),
            'I' => Some('Î'),
            'O' => Some('Ô'),
            'U' => Some('Û'),
            _ => None,
        },
        '~' | '\u{0303}' => match base {
            'a' => Some('ã'),
            'o' => Some('õ'),
            'n' => Some('ñ'),
            'A' => Some('Ã'),
            'O' => Some('Õ'),
            'N' => Some('Ñ'),
            _ => None,
        },
        '¨' | '"' | '\u{0308}' => match base {
            'a' => Some('ä'),
            'e' => Some('ë'),
            'i' => Some('ï'),
            'o' => Some('ö'),
            'u' => Some('ü'),
            'y' => Some('ÿ'),
            'A' => Some('Ä'),
            'E' => Some('Ë'),
            'I' => Some('Ï'),
            'O' => Some('Ö'),
            'U' => Some('Ü'),
            _ => None,
        },
        '¸' | '\u{0327}' => match base {
            'c' => Some('ç'),
            'C' => Some('Ç'),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_lock_tracker_toggles_cleanly_from_initial_state() {
        let mut tracker = CapsLockTracker::new(false);
        assert!(!tracker.is_active());
        assert!(!tracker.is_pressed());
        assert!(tracker.on_caps_lock_keydown());
        assert!(tracker.is_active());
        assert!(tracker.is_pressed());
        // Held auto-repeats must not flip the toggle state.
        assert!(tracker.on_caps_lock_keydown());
        assert!(tracker.on_caps_lock_keydown());
        assert!(tracker.is_active());
        // Release re-arms the edge for the next toggle.
        tracker.on_caps_lock_keyup();
        assert!(!tracker.is_pressed());
        assert!(!tracker.on_caps_lock_keydown());
        assert!(!tracker.is_active());

        let mut initially_on = CapsLockTracker::new(true);
        assert!(initially_on.is_active());
        assert!(!initially_on.on_caps_lock_keydown());

        // Starting with Caps Lock already held down must not double-toggle until released.
        let mut held_at_start = CapsLockTracker::new_with_pressed(true, true);
        assert!(held_at_start.is_active());
        assert!(held_at_start.is_pressed());
        assert!(held_at_start.on_caps_lock_keydown());
        assert!(held_at_start.is_active());
        held_at_start.on_caps_lock_keyup();
        assert!(!held_at_start.on_caps_lock_keydown());
        assert!(!held_at_start.is_active());
    }

    #[test]
    fn dead_key_composer_composes_abnt2_accents_and_handles_focus_change() {
        let mut composer = DeadKeyComposer::default();
        let acute: Vec<u16> = "´".encode_utf16().collect();
        let a: Vec<u16> = "a".encode_utf16().collect();
        assert_eq!(composer.on_dead_key(10, &acute), DecodedKeyAction::Ignore);
        assert_eq!(
            composer.on_unicode_output(10, &a),
            DecodedKeyAction::Text("á".into())
        );

        // Tilde + o -> õ
        let tilde: Vec<u16> = "~".encode_utf16().collect();
        let o: Vec<u16> = "o".encode_utf16().collect();
        assert_eq!(composer.on_dead_key(10, &tilde), DecodedKeyAction::Ignore);
        assert_eq!(
            composer.on_unicode_output(10, &o),
            DecodedKeyAction::Text("õ".into())
        );

        // Focus change drops pending dead key from previous window.
        assert_eq!(composer.on_dead_key(10, &acute), DecodedKeyAction::Ignore);
        assert_eq!(
            composer.on_unicode_output(20, &a),
            DecodedKeyAction::Text("a".into())
        );
    }

    #[test]
    fn uncomposable_dead_key_clears_buffer_and_multi_char_output_preserves_all_chars() {
        let mut composer = DeadKeyComposer::default();
        let acute: Vec<u16> = "´".encode_utf16().collect();
        let k: Vec<u16> = "k".encode_utf16().collect();
        assert_eq!(composer.on_dead_key(10, &acute), DecodedKeyAction::Ignore);
        assert_eq!(composer.on_unicode_output(10, &k), DecodedKeyAction::Clear);

        // Multi-character output from ToUnicodeEx preserves every character.
        let multi: Vec<u16> = "´k".encode_utf16().collect();
        assert_eq!(
            composer.on_unicode_output(10, &multi),
            DecodedKeyAction::Text("´k".into())
        );
    }
}
