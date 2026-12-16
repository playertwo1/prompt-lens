//! Portable multi-format clipboard snapshot types, format classification, byte-budget policy,
//! and sequence-number restore guards (testable on any OS).

/// Maximum total byte budget across all formats captured in a single [`ClipboardSnapshot`] (32 MiB),
/// used for paste-back clipboard preservation.
pub const CLIPBOARD_SNAPSHOT_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Maximum total byte budget for open-path `Ctrl+C` selection capture snapshots (2 MiB).
/// Payloads above this ceiling skip destructive `Ctrl+C` fallback to stay within the floating bar
/// open latency budget while keeping the user's clipboard untouched.
pub const CLIPBOARD_OPEN_CAPTURE_MAX_BYTES: usize = 2 * 1024 * 1024;

// Standard Win32 clipboard format IDs (from WinUser.h).
pub const CF_BITMAP: u32 = 2;
pub const CF_METAFILEPICT: u32 = 3;
pub const CF_DIB: u32 = 8;
pub const CF_PALETTE: u32 = 9;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_ENHMETAFILE: u32 = 14;
pub const CF_HDROP: u32 = 15;
pub const CF_DIBV5: u32 = 17;
pub const CF_OWNERDISPLAY: u32 = 0x0080;
pub const CF_DSPBITMAP: u32 = 0x0082;
pub const CF_DSPMETAFILEPICT: u32 = 0x0083;
pub const CF_DSPENHMETAFILE: u32 = 0x008E;
pub const CF_PRIVATEFIRST: u32 = 0x0200;
pub const CF_PRIVATELAST: u32 = 0x02FF;
pub const CF_GDIOBJFIRST: u32 = 0x0300;
pub const CF_GDIOBJLAST: u32 = 0x03FF;

/// Classification of a Win32 clipboard format for safe HGLOBAL snapshotting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardFormatKind {
    /// Standard or registered HGLOBAL memory-backed format (e.g. `CF_UNICODETEXT`, `CF_HDROP`,
    /// `CF_DIB`, `CF_DIBV5`, `HTML Format`, `Rich Text Format`, `PNG`).
    MemoryBacked,
    /// Non-HGLOBAL GDI handle (`CF_BITMAP`, `CF_PALETTE`) that Windows automatically synthesizes
    /// whenever `CF_DIB` or `CF_DIBV5` is present on the clipboard.
    SynthesizableNonHGlobal,
    /// Non-HGLOBAL handle or private/GDI-object format that cannot be serialized safely via
    /// `GlobalSize`/`GlobalLock`.
    UnsupportedNonHGlobal,
}

/// Classifies a Win32 clipboard format ID into memory-backed, synthesizable non-HGLOBAL, or
/// unsupported non-HGLOBAL.
pub fn classify_clipboard_format(format: u32) -> ClipboardFormatKind {
    match format {
        CF_BITMAP | CF_PALETTE => ClipboardFormatKind::SynthesizableNonHGlobal,
        CF_METAFILEPICT
        | CF_ENHMETAFILE
        | CF_OWNERDISPLAY
        | CF_DSPBITMAP
        | CF_DSPMETAFILEPICT
        | CF_DSPENHMETAFILE
        | CF_PRIVATEFIRST..=CF_PRIVATELAST
        | CF_GDIOBJFIRST..=CF_GDIOBJLAST => ClipboardFormatKind::UnsupportedNonHGlobal,
        _ => ClipboardFormatKind::MemoryBacked,
    }
}

/// Single captured clipboard format and its owned raw HGLOBAL payload bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardFormatEntry {
    pub format: u32,
    pub data: Vec<u8>,
}

/// Bounded multi-format snapshot of the Windows clipboard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardSnapshot {
    entries: Vec<ClipboardFormatEntry>,
    total_bytes: usize,
}

impl ClipboardSnapshot {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn entries(&self) -> &[ClipboardFormatEntry] {
        &self.entries
    }

    pub fn has_format(&self, format: u32) -> bool {
        self.entries.iter().any(|entry| entry.format == format)
    }
}

/// Reason a clipboard could not be safely snapshotted for lossless restoration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotSkipReason {
    /// Total clipboard payload exceeded the configured byte budget.
    BudgetExceeded,
    /// Clipboard contained a non-HGLOBAL handle format without a memory-backed equivalent.
    UnsupportedFormat,
    /// A format was delayed-rendered or its HGLOBAL size/memory could not be read safely.
    DelayedOrUnreadable,
    /// Opening the Windows clipboard failed after retries.
    ClipboardUnavailable,
}

/// Outcome of attempting to snapshot the current clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotCapture {
    /// All relevant clipboard formats were captured within budget (may be empty if the clipboard
    /// itself was empty).
    Captured(ClipboardSnapshot),
    /// The clipboard could not be snapshotted safely; callers must skip destructive capture.
    Unsafe(SnapshotSkipReason),
}

/// Incremental builder that enforces the byte budget before copying and tracks whether skipped
/// formats compromise lossless restoration.
#[derive(Debug)]
pub struct ClipboardSnapshotBuilder {
    max_bytes: usize,
    entries: Vec<ClipboardFormatEntry>,
    total_bytes: usize,
    saw_synthesizable_non_hglobal: bool,
    saw_unsupported_non_hglobal: bool,
    saw_unreadable: bool,
    budget_exceeded: bool,
}

impl ClipboardSnapshotBuilder {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            entries: Vec::new(),
            total_bytes: 0,
            saw_synthesizable_non_hglobal: false,
            saw_unsupported_non_hglobal: false,
            saw_unreadable: false,
            budget_exceeded: false,
        }
    }

    pub fn can_fit(&self, bytes: usize) -> bool {
        self.total_bytes
            .checked_add(bytes)
            .is_some_and(|next| next <= self.max_bytes)
    }

    pub fn record_synthesizable_non_hglobal(&mut self) {
        self.saw_synthesizable_non_hglobal = true;
    }

    pub fn record_unsupported_non_hglobal(&mut self) {
        self.saw_unsupported_non_hglobal = true;
    }

    pub fn record_unreadable(&mut self) {
        self.saw_unreadable = true;
    }

    pub fn record_budget_exceeded(&mut self) {
        self.budget_exceeded = true;
    }

    /// Appends `data` for `format` if within the byte budget; otherwise marks `budget_exceeded`
    /// and returns `false`.
    pub fn push_entry(&mut self, format: u32, data: Vec<u8>) -> bool {
        if !self.can_fit(data.len()) {
            self.budget_exceeded = true;
            return false;
        }
        self.total_bytes += data.len();
        self.entries.push(ClipboardFormatEntry { format, data });
        true
    }

    pub fn finish(self) -> SnapshotCapture {
        if self.budget_exceeded {
            return SnapshotCapture::Unsafe(SnapshotSkipReason::BudgetExceeded);
        }
        let has_dib = self
            .entries
            .iter()
            .any(|e| e.format == CF_DIB || e.format == CF_DIBV5);
        if self.saw_unsupported_non_hglobal || (self.saw_synthesizable_non_hglobal && !has_dib) {
            return SnapshotCapture::Unsafe(SnapshotSkipReason::UnsupportedFormat);
        }
        if self.saw_unreadable {
            return SnapshotCapture::Unsafe(SnapshotSkipReason::DelayedOrUnreadable);
        }
        SnapshotCapture::Captured(ClipboardSnapshot {
            entries: self.entries,
            total_bytes: self.total_bytes,
        })
    }
}

/// Returns `true` only when the clipboard sequence number still matches `expected_sequence`,
/// ensuring PromptLens never overwrites data written by the user or another application.
pub fn should_restore_clipboard(expected_sequence: u32, current_sequence: u32) -> bool {
    current_sequence == expected_sequence
}

/// Decodes a bounded `CF_UNICODETEXT` (UTF-16LE) clipboard byte slice up to the first NUL
/// code unit or the end of the slice.
///
/// Returns `None` when fewer than 2 bytes are available (no complete UTF-16 code unit).
/// Any trailing odd byte is ignored, and unpaired UTF-16 surrogates are replaced lossily.
pub fn decode_utf16le_clipboard_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.len() < size_of::<u16>() {
        return None;
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .take_while(|&unit| unit != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_standard_and_registered_formats() {
        assert_eq!(
            classify_clipboard_format(CF_UNICODETEXT),
            ClipboardFormatKind::MemoryBacked
        );
        assert_eq!(
            classify_clipboard_format(CF_HDROP),
            ClipboardFormatKind::MemoryBacked
        );
        assert_eq!(
            classify_clipboard_format(CF_DIB),
            ClipboardFormatKind::MemoryBacked
        );
        assert_eq!(
            classify_clipboard_format(CF_DIBV5),
            ClipboardFormatKind::MemoryBacked
        );
        // Registered formats such as "HTML Format", "Rich Text Format", and "PNG" live in 0xC000..=0xFFFF.
        assert_eq!(
            classify_clipboard_format(0xC012),
            ClipboardFormatKind::MemoryBacked
        );
        assert_eq!(
            classify_clipboard_format(CF_BITMAP),
            ClipboardFormatKind::SynthesizableNonHGlobal
        );
        assert_eq!(
            classify_clipboard_format(CF_PALETTE),
            ClipboardFormatKind::SynthesizableNonHGlobal
        );
        assert_eq!(
            classify_clipboard_format(CF_ENHMETAFILE),
            ClipboardFormatKind::UnsupportedNonHGlobal
        );
        assert_eq!(
            classify_clipboard_format(CF_METAFILEPICT),
            ClipboardFormatKind::UnsupportedNonHGlobal
        );
        assert_eq!(
            classify_clipboard_format(CF_OWNERDISPLAY),
            ClipboardFormatKind::UnsupportedNonHGlobal
        );
        assert_eq!(
            classify_clipboard_format(CF_PRIVATEFIRST),
            ClipboardFormatKind::UnsupportedNonHGlobal
        );
        assert_eq!(
            classify_clipboard_format(CF_GDIOBJFIRST + 1),
            ClipboardFormatKind::UnsupportedNonHGlobal
        );
    }

    #[test]
    fn builder_enforces_byte_budget_strictly() {
        let mut builder = ClipboardSnapshotBuilder::new(16);
        assert!(builder.can_fit(10));
        assert!(builder.push_entry(CF_UNICODETEXT, vec![1; 10]));
        assert!(builder.can_fit(6));
        assert!(!builder.can_fit(7));
        assert!(builder.push_entry(0xC001, vec![2; 6]));
        assert_eq!(
            builder.finish(),
            SnapshotCapture::Captured(ClipboardSnapshot {
                entries: vec![
                    ClipboardFormatEntry {
                        format: CF_UNICODETEXT,
                        data: vec![1; 10],
                    },
                    ClipboardFormatEntry {
                        format: 0xC001,
                        data: vec![2; 6],
                    },
                ],
                total_bytes: 16,
            })
        );

        // Overflowing by even 1 byte marks the snapshot unsafe.
        let mut overflow = ClipboardSnapshotBuilder::new(16);
        assert!(overflow.push_entry(CF_UNICODETEXT, vec![1; 10]));
        assert!(!overflow.push_entry(CF_DIB, vec![2; 7]));
        assert_eq!(
            overflow.finish(),
            SnapshotCapture::Unsafe(SnapshotSkipReason::BudgetExceeded)
        );
    }

    #[test]
    fn builder_handles_screenshot_with_synthesized_bitmap_and_rejects_bitmap_only() {
        // Screenshot: CF_DIB + synthesized CF_BITMAP + registered PNG -> safe!
        let mut screenshot = ClipboardSnapshotBuilder::new(CLIPBOARD_SNAPSHOT_MAX_BYTES);
        screenshot.record_synthesizable_non_hglobal();
        assert!(screenshot.push_entry(CF_DIB, vec![0xAA; 64]));
        assert!(screenshot.push_entry(0xC100, vec![0x89, b'P', b'N', b'G']));
        let SnapshotCapture::Captured(snap) = screenshot.finish() else {
            panic!("expected safe screenshot snapshot");
        };
        assert!(snap.has_format(CF_DIB));
        assert!(snap.has_format(0xC100));
        assert_eq!(snap.total_bytes(), 68);

        // CF_BITMAP alone without CF_DIB/CF_DIBV5 -> unsafe (cannot restore losslessly).
        let mut bitmap_only = ClipboardSnapshotBuilder::new(CLIPBOARD_SNAPSHOT_MAX_BYTES);
        bitmap_only.record_synthesizable_non_hglobal();
        assert_eq!(
            bitmap_only.finish(),
            SnapshotCapture::Unsafe(SnapshotSkipReason::UnsupportedFormat)
        );
    }

    #[test]
    fn builder_rejects_unsupported_and_delayed_formats() {
        let mut enh = ClipboardSnapshotBuilder::new(CLIPBOARD_SNAPSHOT_MAX_BYTES);
        enh.record_unsupported_non_hglobal();
        assert!(enh.push_entry(CF_UNICODETEXT, vec![b'a', 0, 0, 0]));
        assert_eq!(
            enh.finish(),
            SnapshotCapture::Unsafe(SnapshotSkipReason::UnsupportedFormat)
        );

        let mut delayed = ClipboardSnapshotBuilder::new(CLIPBOARD_SNAPSHOT_MAX_BYTES);
        assert!(delayed.push_entry(CF_UNICODETEXT, vec![b'a', 0, 0, 0]));
        delayed.record_unreadable();
        assert_eq!(
            delayed.finish(),
            SnapshotCapture::Unsafe(SnapshotSkipReason::DelayedOrUnreadable)
        );
    }

    #[test]
    fn empty_clipboard_is_captured_safely() {
        let builder = ClipboardSnapshotBuilder::new(CLIPBOARD_SNAPSHOT_MAX_BYTES);
        assert_eq!(
            builder.finish(),
            SnapshotCapture::Captured(ClipboardSnapshot::empty())
        );
    }

    #[test]
    fn open_path_byte_limit_rejects_large_payload_while_paste_back_retains_32mib() {
        let payload_len = CLIPBOARD_OPEN_CAPTURE_MAX_BYTES + 1;

        let mut open_builder = ClipboardSnapshotBuilder::new(CLIPBOARD_OPEN_CAPTURE_MAX_BYTES);
        assert!(!open_builder.can_fit(payload_len));
        assert!(!open_builder.push_entry(CF_DIB, vec![0xAB; payload_len]));
        assert_eq!(
            open_builder.finish(),
            SnapshotCapture::Unsafe(SnapshotSkipReason::BudgetExceeded)
        );

        let mut paste_back_builder = ClipboardSnapshotBuilder::new(CLIPBOARD_SNAPSHOT_MAX_BYTES);
        assert!(paste_back_builder.can_fit(payload_len));
        assert!(paste_back_builder.push_entry(CF_DIB, vec![0xAB; payload_len]));
        let SnapshotCapture::Captured(snap) = paste_back_builder.finish() else {
            panic!("paste-back snapshot should retain the 32 MiB budget");
        };
        assert_eq!(snap.total_bytes(), payload_len);
    }

    #[test]
    fn sequence_number_guard_requires_exact_match() {
        assert!(should_restore_clipboard(42, 42));
        assert!(!should_restore_clipboard(42, 43));
        assert!(!should_restore_clipboard(42, 41));
    }

    fn to_utf16le_bytes(units: &[u16]) -> Vec<u8> {
        units.iter().flat_map(|unit| unit.to_le_bytes()).collect()
    }

    #[test]
    fn decode_utf16le_handles_nul_terminated_text() {
        let mut units: Vec<u16> = "Olá, PromptLens! 😀".encode_utf16().collect();
        units.push(0);
        let bytes = to_utf16le_bytes(&units);
        assert_eq!(
            decode_utf16le_clipboard_bytes(&bytes),
            Some("Olá, PromptLens! 😀".to_string())
        );

        // NUL-terminated empty string still decodes to an empty String.
        assert_eq!(
            decode_utf16le_clipboard_bytes(&[0x00, 0x00]),
            Some(String::new())
        );
    }

    #[test]
    fn decode_utf16le_handles_missing_terminator() {
        let units: Vec<u16> = "no terminator".encode_utf16().collect();
        let bytes = to_utf16le_bytes(&units);
        assert_eq!(
            decode_utf16le_clipboard_bytes(&bytes),
            Some("no terminator".to_string())
        );
    }

    #[test]
    fn decode_utf16le_rejects_empty_and_single_byte_buffers() {
        assert_eq!(decode_utf16le_clipboard_bytes(&[]), None);
        assert_eq!(decode_utf16le_clipboard_bytes(&[0x00]), None);
        assert_eq!(decode_utf16le_clipboard_bytes(b"A"), None);
    }

    #[test]
    fn decode_utf16le_ignores_odd_trailing_byte() {
        let units: Vec<u16> = "abc".encode_utf16().collect();
        let mut bytes = to_utf16le_bytes(&units);
        bytes.push(0xFF);
        assert_eq!(
            decode_utf16le_clipboard_bytes(&bytes),
            Some("abc".to_string())
        );
    }

    #[test]
    fn decode_utf16le_stops_at_embedded_nul() {
        let bytes = to_utf16le_bytes(&[b'h' as u16, b'i' as u16, 0, b'x' as u16, b'y' as u16, 0]);
        assert_eq!(
            decode_utf16le_clipboard_bytes(&bytes),
            Some("hi".to_string())
        );
    }

    #[test]
    fn decode_utf16le_replaces_unpaired_surrogates_lossily() {
        // Lone high surrogate (0xD800) and lone low surrogate (0xDC00).
        let bytes = to_utf16le_bytes(&[b'a' as u16, 0xD800, b'b' as u16, 0xDC00, b'c' as u16, 0]);
        assert_eq!(
            decode_utf16le_clipboard_bytes(&bytes),
            Some("a\u{FFFD}b\u{FFFD}c".to_string())
        );
    }
}
