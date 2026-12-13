//! Primitivas de streaming para provedores HTTP (SSE) e runners de CLI.
//!
//! Mantém eventos leves (`StreamEvent`), decodificação incremental de UTF-8 entre
//! fronteiras de pacotes (`Utf8Decoder`) e supressão incremental de blocos `<think>…</think>`
//! (`ThinkFilter`) sem dependências externas.

pub use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Eventos emitidos durante uma execução de melhoria (HTTP SSE ou stdout de CLI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// Um provedor da cadeia iniciou a geração.
    Started { profile_id: String, model: String },
    /// Novo fragmento de texto visível (já decodificado em UTF-8 e sem `<think>…</think>`).
    Delta(String),
    /// Limpa o buffer parcial antes de tentar o próximo provedor da cadeia de fallback.
    Reset,
    /// O provedor encerrou por limite de tokens (`length` / `max_tokens`), preservando o texto.
    Truncated,
}

/// Canal não-bloqueante para produtores de streaming (HTTP/CLI) notificarem a UI.
pub type StreamSender = UnboundedSender<StreamEvent>;
pub type StreamReceiver = UnboundedReceiver<StreamEvent>;

pub fn stream_channel() -> (StreamSender, StreamReceiver) {
    unbounded_channel()
}

/// Resultado final de uma chamada de completude, preservando texto parcial se truncado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionOutput {
    pub text: String,
    pub truncated: bool,
}

impl CompletionOutput {
    pub fn complete(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            truncated: false,
        }
    }

    pub fn truncated(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            truncated: true,
        }
    }
}

/// Decodificador incremental de UTF-8 para chunks arbitrários de rede ou pipe.
#[derive(Debug, Default)]
pub struct Utf8Decoder {
    buf: Vec<u8>,
}

impl Utf8Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Consome novos bytes e devolve todos os caracteres UTF-8 completos já disponíveis,
    /// retendo apenas eventual sequência multibyte incompleta no final.
    pub fn push(&mut self, bytes: &[u8]) -> String {
        if bytes.is_empty() {
            return String::new();
        }
        self.buf.extend_from_slice(bytes);
        let mut out = String::new();
        loop {
            match std::str::from_utf8(&self.buf) {
                Ok(s) => {
                    out.push_str(s);
                    self.buf.clear();
                    break;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    if valid > 0 {
                        // SAFETY: `from_utf8` garantiu que `..valid` é UTF-8 válido.
                        let prefix = std::str::from_utf8(&self.buf[..valid]).unwrap_or_default();
                        out.push_str(prefix);
                    }
                    if let Some(invalid_len) = e.error_len() {
                        out.push('\u{FFFD}');
                        self.buf.drain(..valid + invalid_len);
                        if self.buf.is_empty() {
                            break;
                        }
                    } else {
                        // Sequência multibyte incompleta no fim do chunk: aguarda o próximo.
                        self.buf.drain(..valid);
                        break;
                    }
                }
            }
        }
        out
    }

    /// Libera quaisquer bytes incompletos restantes no EOF como `\u{FFFD}`.
    pub fn finish(&mut self) -> String {
        if self.buf.is_empty() {
            return String::new();
        }
        let out = String::from_utf8_lossy(&self.buf).into_owned();
        self.buf.clear();
        out
    }
}

const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

/// Filtro incremental que suprime blocos `<think>…</think>` sem deixar tags piscarem na UI.
#[derive(Debug, Default)]
pub struct ThinkFilter {
    in_think: bool,
    pending: String,
    seen_visible: bool,
}

impl ThinkFilter {
    pub fn new() -> Self {
        Self::default()
    }

    fn emit_visible(&mut self, slice: &str, out: &mut String) {
        if slice.is_empty() {
            return;
        }
        if self.seen_visible {
            out.push_str(slice);
        } else {
            let trimmed = slice.trim_start();
            if !trimmed.is_empty() {
                self.seen_visible = true;
                out.push_str(trimmed);
            }
        }
    }

    /// Retorna o tamanho (em bytes) do maior sufixo de `s` que é prefixo estrito de `tag`.
    fn partial_tag_suffix(s: &str, tag: &str) -> usize {
        let max = (tag.len() - 1).min(s.len());
        for len in (1..=max).rev() {
            if s.ends_with(&tag[..len]) {
                return len;
            }
        }
        0
    }

    /// Processa um fragmento de texto e devolve apenas o conteúdo visível seguro para exibir.
    pub fn push(&mut self, chunk: &str) -> String {
        if chunk.is_empty() {
            return String::new();
        }
        self.pending.push_str(chunk);
        let mut out = String::new();
        loop {
            if !self.in_think {
                if let Some(pos) = self.pending.find(THINK_OPEN) {
                    let visible = self.pending[..pos].to_string();
                    self.emit_visible(&visible, &mut out);
                    self.pending.drain(..pos + THINK_OPEN.len());
                    self.in_think = true;
                    continue;
                }
                let keep = Self::partial_tag_suffix(&self.pending, THINK_OPEN);
                let emit_end = self.pending.len() - keep;
                if emit_end > 0 {
                    let visible = self.pending[..emit_end].to_string();
                    self.emit_visible(&visible, &mut out);
                    self.pending.drain(..emit_end);
                }
                break;
            } else {
                if let Some(pos) = self.pending.find(THINK_CLOSE) {
                    self.pending.drain(..pos + THINK_CLOSE.len());
                    self.in_think = false;
                    continue;
                }
                let keep = Self::partial_tag_suffix(&self.pending, THINK_CLOSE);
                let drop_end = self.pending.len() - keep;
                if drop_end > 0 {
                    self.pending.drain(..drop_end);
                }
                break;
            }
        }
        out
    }

    /// Libera qualquer prefixo pendente que não chegou a formar `<think>` no EOF.
    /// Se o stream terminou ainda dentro de `<think>`, o raciocínio não fechado é descartado.
    pub fn finish(&mut self) -> String {
        if self.in_think {
            self.pending.clear();
            return String::new();
        }
        let rest = std::mem::take(&mut self.pending);
        let mut out = String::new();
        self.emit_visible(&rest, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_decoder_reassembles_split_multibyte_chars() {
        let text = "Olá, ação — 🚀!";
        let bytes = text.as_bytes();
        let mut dec = Utf8Decoder::new();
        let mut out = String::new();
        // Alimenta 1 byte por vez para forçar cortes no meio de todos os caracteres multibyte.
        for b in bytes {
            out.push_str(&dec.push(&[*b]));
        }
        out.push_str(&dec.finish());
        assert_eq!(out, text);
    }

    #[test]
    fn utf8_decoder_replaces_invalid_bytes_and_trailing_incomplete_sequence() {
        let mut dec = Utf8Decoder::new();
        let mut out = dec.push(&[b'A', 0xFF, b'B', 0xE2, 0x80]);
        assert_eq!(out, "A\u{FFFD}B");
        out.push_str(&dec.finish());
        assert_eq!(out, "A\u{FFFD}B\u{FFFD}");
    }

    #[test]
    fn think_filter_strips_split_tags_without_flashing() {
        let chunks = [
            "<thi",
            "nk>raciocínio ",
            "interno</th",
            "ink>\n\nOlá ",
            "<th",
            "ere> mundo!",
        ];
        let mut filter = ThinkFilter::new();
        let mut emitted = Vec::new();
        for c in chunks {
            let d = filter.push(c);
            assert!(
                !d.contains("<think>") && !d.contains("</think>") && !d.contains("raciocínio"),
                "vazou raciocínio em: {d:?}"
            );
            if !d.is_empty() {
                emitted.push(d);
            }
        }
        let tail = filter.finish();
        if !tail.is_empty() {
            emitted.push(tail);
        }
        assert_eq!(emitted.concat(), "Olá <there> mundo!");
    }

    #[test]
    fn think_filter_handles_multiple_blocks_and_unclosed_think() {
        let mut f = ThinkFilter::new();
        let mut out = String::new();
        out.push_str(&f.push("<think>a</think>Um "));
        out.push_str(&f.push("<think>b</think>Dois "));
        out.push_str(&f.push("<think>sem fechar"));
        out.push_str(&f.finish());
        assert_eq!(out, "Um Dois ");
    }

    #[test]
    fn think_filter_flushes_trailing_partial_open_tag_at_eof() {
        let mut f = ThinkFilter::new();
        let mut out = f.push("a <t");
        assert_eq!(out, "a ");
        out.push_str(&f.finish());
        assert_eq!(out, "a <t");
    }
}
