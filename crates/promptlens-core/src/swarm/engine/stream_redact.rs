//! Redação incremental por janela deslizante para texto em streaming.
//!
//! Mantém um prefixo já redigido e estável (`settled`) e só reexamina uma janela final limitada
//! (`pending`) a cada atualização parcial, mantendo o custo total linear `O(L)` em vez de `O(L^2)`.
//! Blocos PEM de chave privada abertos (`-----BEGIN ... PRIVATE KEY-----` sem o respectivo `END`)
//! ficam retidos na janela ativa até fecharem para que nenhuma linha do corpo vaze durante o stream.

use super::Redact;
use regex::Regex;
use std::sync::LazyLock;

/// Margem mantida na janela ativa para cobrir segredos partidos entre pedaços do stream.
pub(super) const WINDOW_OVERLAP: usize = 512;
/// Quando a janela ativa atinge este tamanho, o prefixo seguro é fixado em `settled`.
pub(super) const SETTLE_THRESHOLD: usize = 768;

static PEM_BEGIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"-----BEGIN [A-Z ]*PRIVATE KEY-----")
        .unwrap_or_else(|e| panic!("regex PEM_BEGIN inválida: {e}"))
});
static PEM_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"-----END [A-Z ]*PRIVATE KEY-----")
        .unwrap_or_else(|e| panic!("regex PEM_END inválida: {e}"))
});

pub(super) struct StreamingRedactor {
    settled: String,
    pending: String,
    total_len: usize,
}

impl StreamingRedactor {
    pub(super) fn new() -> Self {
        Self {
            settled: String::new(),
            pending: String::new(),
            total_len: 0,
        }
    }

    pub(super) fn push(&mut self, piece: &str) {
        self.pending.push_str(piece);
        self.total_len += piece.len();
    }

    pub(super) fn total_len(&self) -> usize {
        self.total_len
    }

    /// Atualiza a janela deslizante e devolve a prévia completa mascarada.
    /// Se `redact` falhar (`None`), não avança `settled` e devolve `None` (fail-closed).
    pub(super) fn redact_preview(&mut self, redact: &Redact) -> Option<String> {
        if self.pending.len() >= SETTLE_THRESHOLD {
            let mut max_split = self.pending.len().saturating_sub(WINDOW_OVERLAP);
            if let Some(pem_start) = open_pem_start(&self.pending) {
                max_split = max_split.min(pem_start);
            }
            if let Some(split) = find_safe_split(&self.pending, max_split)
                && split > 0
            {
                let masked_prefix = redact(&self.pending[..split])?;
                self.settled.push_str(&masked_prefix);
                self.pending.drain(..split);
            }
        }
        let masked_tail = redact(&self.pending)?;
        let mut preview = String::with_capacity(self.settled.len() + masked_tail.len());
        preview.push_str(&self.settled);
        preview.push_str(&masked_tail);
        Some(preview)
    }
}

/// Se houver um bloco `-----BEGIN ... PRIVATE KEY-----` ainda sem fechamento em `text`,
/// devolve o índice do início da linha onde ele começa.
fn open_pem_start(text: &str) -> Option<usize> {
    let last_begin = PEM_BEGIN.find_iter(text).last()?;
    if PEM_END.find(&text[last_begin.end()..]).is_some() {
        return None;
    }
    let line_start = text[..last_begin.start()]
        .rfind('\n')
        .map_or(0, |idx| idx + 1);
    Some(line_start)
}

/// Escolhe um ponto de corte `<= max_split` em fronteira UTF-8 segura, preferindo fim de linha
/// que não encerre uma atribuição (`:` ou `=`), depois espaço em branco, e por último `max_split`.
fn find_safe_split(text: &str, max_split: usize) -> Option<usize> {
    if max_split == 0 {
        return None;
    }
    let bound = floor_char_boundary(text, max_split.min(text.len()));
    if bound == 0 {
        return None;
    }
    let prefix = &text[..bound];

    // Prefere quebra de linha que não corte uma atribuição multilinha (`password:\n  valor`).
    let mut search_end = bound;
    while let Some(nl) = prefix[..search_end].rfind('\n') {
        let before = prefix[..nl].trim_end_matches([' ', '\t', '\r']);
        if !before.ends_with(':') && !before.ends_with('=') {
            return Some(nl + 1);
        }
        search_end = nl;
    }

    // Linha única muito longa: corta depois do último espaço ASCII.
    if let Some(ws) = prefix
        .bytes()
        .rposition(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
    {
        return Some(ws + 1);
    }

    Some(bound)
}

fn floor_char_boundary(text: &str, mut idx: usize) -> usize {
    idx = idx.min(text.len());
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}
