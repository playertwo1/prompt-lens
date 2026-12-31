//! Motor puro em memória para expansão automática de gatilhos de Quick Prompts fora do app.
//!
//! Mantém um buffer deslizante limitado (`MAX_ROLLING_BUFFER_CHARS`) somente em RAM, nunca
//! grava nem imprime caracteres digitados, e limpa o buffer em trocas de janela, teclas de
//! navegação, atalhos com modificadores ou inatividade.

use crate::quick::{
    AppFilter, QuickFolder, QuickLibrary, QuickPrompt, REGEX_TRIGGER_DFA_SIZE_LIMIT,
    REGEX_TRIGGER_SIZE_LIMIT, TriggerMode, compile_end_anchored_trigger_regex,
    effective_app_filter_for_prompt, has_form_fields_with_prompts,
};
use crate::variables::{Variables, cursor_rewind_steps, extract_cursor};
use regex::{Regex, RegexSet, RegexSetBuilder};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

/// Tamanho máximo em caracteres do buffer deslizante em memória.
pub const MAX_ROLLING_BUFFER_CHARS: usize = 64;

const REGEX_SET_SIZE_LIMIT: usize = REGEX_TRIGGER_SIZE_LIMIT * 4;
const REGEX_SET_DFA_SIZE_LIMIT: usize = REGEX_TRIGGER_DFA_SIZE_LIMIT * 4;

/// Tempo de inatividade após o qual o buffer deslizante é limpo automaticamente.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(3);

/// Janela máxima após uma expansão automática em que um único `Backspace` a desfaz.
pub const DEFAULT_UNDO_TIMEOUT: Duration = Duration::from_secs(5);

/// Evento de teclado já traduzido enviado ao buffer deslizante.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HookKeyInput {
    /// Caractere digitado (incluindo delimitadores como espaço ou tabulação).
    Char(char),
    /// Retrocesso (`Backspace`): remove o último caractere do buffer.
    Backspace,
    /// Limpa o buffer (navegação, Enter, Esc, atalhos com Ctrl/Alt/Win, etc.).
    Clear,
    /// Tecla neutra (ex.: modificador isolado como Shift) que não altera o buffer.
    Ignore,
}

impl fmt::Debug for HookKeyInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Char(_) => f.write_str("HookKeyInput::Char(<redacted>)"),
            Self::Backspace => f.write_str("HookKeyInput::Backspace"),
            Self::Clear => f.write_str("HookKeyInput::Clear"),
            Self::Ignore => f.write_str("HookKeyInput::Ignore"),
        }
    }
}

/// Buffer deslizante limitado em memória para detecção de gatilhos digitados.
///
/// Nunca expõe caracteres crus em `Debug` nem persiste conteúdo em disco.
pub struct TriggerRollingBuffer {
    buffer: String,
    last_window_id: Option<isize>,
    last_event_at: Option<Instant>,
    idle_timeout: Duration,
}

impl Default for TriggerRollingBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_IDLE_TIMEOUT)
    }
}

impl fmt::Debug for TriggerRollingBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TriggerRollingBuffer")
            .field("char_len", &self.buffer.chars().count())
            .field("has_window", &self.last_window_id.is_some())
            .field("idle_timeout", &self.idle_timeout)
            .finish()
    }
}

impl TriggerRollingBuffer {
    pub fn new(idle_timeout: Duration) -> Self {
        Self {
            buffer: String::with_capacity(MAX_ROLLING_BUFFER_CHARS),
            last_window_id: None,
            last_event_at: None,
            idle_timeout,
        }
    }

    /// Processa um evento de teclado para a janela em foco `window_id` no instante `now`.
    ///
    /// Limpa o buffer automaticamente quando:
    /// - a janela em foco muda;
    /// - o tempo desde o último evento atinge ou excede `idle_timeout`;
    /// - `input` é [`HookKeyInput::Clear`].
    pub fn push(&mut self, window_id: isize, input: HookKeyInput, now: Instant) {
        if matches!(input, HookKeyInput::Ignore) {
            return;
        }
        if self.last_window_id != Some(window_id) {
            self.buffer.clear();
            self.last_window_id = Some(window_id);
        } else if self
            .last_event_at
            .is_some_and(|prev| now.saturating_duration_since(prev) >= self.idle_timeout)
        {
            self.buffer.clear();
        }
        self.last_event_at = Some(now);

        match input {
            HookKeyInput::Char(ch) => {
                self.buffer.push(ch);
                self.enforce_bound();
            }
            HookKeyInput::Backspace => {
                self.buffer.pop();
            }
            HookKeyInput::Clear => {
                self.buffer.clear();
            }
            HookKeyInput::Ignore => {}
        }
    }

    /// Limpa o buffer mantendo apenas a referência de janela/tempo zerada.
    pub fn clear(&mut self) {
        self.buffer.clear();
        self.last_event_at = None;
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    pub fn char_len(&self) -> usize {
        self.buffer.chars().count()
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.buffer
    }

    fn enforce_bound(&mut self) {
        let count = self.buffer.chars().count();
        if count <= MAX_ROLLING_BUFFER_CHARS {
            return;
        }
        let drop_chars = count - MAX_ROLLING_BUFFER_CHARS;
        if let Some((byte_idx, _)) = self.buffer.char_indices().nth(drop_chars) {
            self.buffer.drain(..byte_idx);
        }
    }
}

/// Entrada pré-computada de um gatilho ativo no snapshot sincronizado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerEntry {
    pub prompt: QuickPrompt,
    pub trigger: String,
    pub trigger_lower: String,
    pub trigger_graphemes: usize,
    pub effective_app_filter: AppFilter,
    pub has_longer_prefix_sibling: bool,
    pub requires_overlay: bool,
}

/// Correspondência exata de gatilho detectada no buffer deslizante.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerExpansionMatch {
    pub prompt: QuickPrompt,
    pub trigger: String,
    /// Quantidade de `VK_BACK` necessária para apagar o gatilho (e eventual delimitador).
    pub backspace_count: usize,
    /// Delimitador final digitado após o gatilho (ex.: `' '` ou `'\t'`), quando usado para
    /// desambiguar prefixos.
    pub trailing_delimiter: Option<char>,
    /// `true` quando o snippet tem campos de formulário ou `confirm_2_clicks` ativo.
    pub requires_overlay: bool,
    /// Grupos de captura nomeados extraídos de um gatilho regex (vazio para gatilhos literais).
    pub captures: BTreeMap<String, String>,
}

/// Estado em memória para desfazer a expansão automática mais recente com um único `Backspace`.
///
/// Nunca expõe o texto original em `Debug` nem persiste conteúdo em disco.
#[derive(Clone, PartialEq, Eq)]
pub struct PendingExpansionUndo {
    pub window_id: isize,
    /// Contagem de cliques no momento da expansão; um clique depois dela pode mover o cursor.
    pointer_epoch: u64,
    original_text: String,
    pub expanded_graphemes: usize,
    pub cursor_rewind: usize,
    pub expanded_at: Instant,
}

impl fmt::Debug for PendingExpansionUndo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingExpansionUndo")
            .field("window_id", &self.window_id)
            .field("original_text", &"<redacted>")
            .field("expanded_graphemes", &self.expanded_graphemes)
            .field("cursor_rewind", &self.cursor_rewind)
            .finish()
    }
}

impl PendingExpansionUndo {
    /// Cria um registro de undo quando a expansão inseriu texto e o cursor não está no início
    /// absoluto do trecho expandido (`before_cursor > 0`), evitando que o `Backspace` físico já
    /// entregue ao app de destino apague conteúdo anterior ao snippet.
    pub fn new(
        window_id: isize,
        pointer_epoch: u64,
        original_text: String,
        expanded_graphemes: usize,
        cursor_rewind: usize,
        expanded_at: Instant,
    ) -> Option<Self> {
        if original_text.is_empty()
            || expanded_graphemes == 0
            || expanded_graphemes <= cursor_rewind
        {
            return None;
        }
        Some(Self {
            window_id,
            pointer_epoch,
            original_text,
            expanded_graphemes,
            cursor_rewind,
            expanded_at,
        })
    }

    pub fn from_plan(
        window_id: isize,
        pointer_epoch: u64,
        plan: &DirectExpansionPlan,
        expanded_at: Instant,
    ) -> Option<Self> {
        Self::new(
            window_id,
            pointer_epoch,
            plan.original_text.clone(),
            plan.expanded_graphemes,
            plan.cursor_rewind,
            expanded_at,
        )
    }

    pub fn original_text(&self) -> &str {
        &self.original_text
    }

    /// Retorna `true` quando não houve clique desde a expansão. `None` indica que os cliques não
    /// estão sendo observados, caso em que o undo nunca é seguro.
    pub fn cursor_untouched(&self, pointer_epoch: Option<u64>) -> bool {
        pointer_epoch == Some(self.pointer_epoch)
    }

    /// Retorna `true` quando o undo pertence à mesma janela em foco, não houve clique desde a
    /// expansão e ainda está dentro de `timeout`.
    pub fn is_valid(
        &self,
        window_id: isize,
        pointer_epoch: Option<u64>,
        now: Instant,
        timeout: Duration,
    ) -> bool {
        self.window_id == window_id
            && self.cursor_untouched(pointer_epoch)
            && now.saturating_duration_since(self.expanded_at) < timeout
    }

    /// Versão com [`DEFAULT_UNDO_TIMEOUT`].
    pub fn is_valid_default(
        &self,
        window_id: isize,
        pointer_epoch: Option<u64>,
        now: Instant,
    ) -> bool {
        self.is_valid(window_id, pointer_epoch, now, DEFAULT_UNDO_TIMEOUT)
    }

    /// Quantidade de grafemas expandidos antes da posição atual do cursor.
    pub fn before_cursor_graphemes(&self) -> usize {
        self.expanded_graphemes.saturating_sub(self.cursor_rewind)
    }

    /// Quantidade de `VK_DELETE` necessários para remover a parte do snippet à direita do cursor.
    pub fn forward_delete_count(&self) -> usize {
        self.cursor_rewind.min(self.expanded_graphemes)
    }

    /// Quantidade de `VK_BACK` extras necessários para remover a parte à esquerda do cursor,
    /// descontando 1 porque o `Backspace` físico do usuário já foi encaminhado ao app de destino.
    pub fn backward_delete_count(&self) -> usize {
        self.before_cursor_graphemes().saturating_sub(1)
    }
}

#[derive(Debug, Clone)]
struct RegexTriggerEntry {
    prompt: QuickPrompt,
    pattern: String,
    regex: Regex,
    effective_app_filter: AppFilter,
    requires_overlay: bool,
}

impl PartialEq for RegexTriggerEntry {
    fn eq(&self, other: &Self) -> bool {
        self.prompt == other.prompt
            && self.pattern == other.pattern
            && self.effective_app_filter == other.effective_app_filter
            && self.requires_overlay == other.requires_overlay
    }
}

impl Eq for RegexTriggerEntry {}

/// Snapshot imutável dos gatilhos aplicáveis ao escopo ativo (global + projeto atual).
#[derive(Debug, Clone, Default)]
pub struct TriggerSnapshot {
    entries: HashMap<String, Vec<TriggerEntry>>,
    regex_set: Option<RegexSet>,
    regex_entries: Vec<RegexTriggerEntry>,
}

impl PartialEq for TriggerSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries && self.regex_entries == other.regex_entries
    }
}

impl Eq for TriggerSnapshot {}

impl TriggerSnapshot {
    /// Constrói um snapshot respeitando o escopo global e `project_key` (sem filtros de pasta).
    pub fn from_library(prompts: &[QuickPrompt], project_key: Option<&str>) -> Self {
        Self::from_library_with_folders(&[], prompts, project_key)
    }

    /// Constrói um snapshot respeitando o escopo global, `project_key` e a herança de filtros de
    /// aplicativos das pastas pai.
    ///
    /// Mantém múltiplos candidatos por gatilho normalizado ordenados por precedência determinística:
    /// 1. Correspondência com allowlist de app (`include_apps`) primeiro;
    /// 2. Escopo de projeto acima de global;
    /// 3. `updated_at` mais recente;
    /// 4. Menor `id` léxico.
    pub fn from_library_with_folders(
        folders: &[QuickFolder],
        prompts: &[QuickPrompt],
        project_key: Option<&str>,
    ) -> Self {
        let mut grouped: HashMap<String, Vec<(&QuickPrompt, String, AppFilter)>> = HashMap::new();
        let mut regex_entries: Vec<RegexTriggerEntry> = Vec::new();
        for prompt in prompts {
            if !prompt.scope.applies_to(project_key) {
                continue;
            }
            let Some(trigger) = prompt.trigger.as_deref() else {
                continue;
            };
            let effective_filter = effective_app_filter_for_prompt(
                folders,
                prompt.folder_id.as_deref(),
                &prompt.app_filter,
            );
            match prompt.trigger_mode {
                TriggerMode::Literal => {
                    let trimmed = trigger.trim();
                    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
                        continue;
                    }
                    let key = trimmed.to_lowercase();
                    grouped.entry(key).or_default().push((
                        prompt,
                        trimmed.to_string(),
                        effective_filter,
                    ));
                }
                TriggerMode::Regex => {
                    let Ok((pattern, regex)) = compile_end_anchored_trigger_regex(trigger) else {
                        continue;
                    };
                    let requires_overlay =
                        prompt.confirm_2_clicks || has_form_fields_with_prompts(prompt, prompts);
                    regex_entries.push(RegexTriggerEntry {
                        prompt: prompt.clone(),
                        pattern,
                        regex,
                        effective_app_filter: effective_filter,
                        requires_overlay,
                    });
                }
            }
        }

        let all_keys: Vec<String> = grouped.keys().cloned().collect();
        let mut entries = HashMap::with_capacity(grouped.len());
        for (key, candidates) in grouped {
            let has_longer_prefix_sibling = all_keys
                .iter()
                .any(|other| other.len() > key.len() && other.starts_with(&key));
            let mut entry_list: Vec<TriggerEntry> = candidates
                .into_iter()
                .map(|(prompt, trigger, effective_app_filter)| {
                    let requires_overlay =
                        prompt.confirm_2_clicks || has_form_fields_with_prompts(prompt, prompts);
                    let trigger_graphemes = trigger.graphemes(true).count();
                    TriggerEntry {
                        prompt: prompt.clone(),
                        trigger,
                        trigger_lower: key.clone(),
                        trigger_graphemes,
                        effective_app_filter,
                        has_longer_prefix_sibling,
                        requires_overlay,
                    }
                })
                .collect();
            entry_list.sort_by(|a, b| {
                b.effective_app_filter
                    .has_allowlist()
                    .cmp(&a.effective_app_filter.has_allowlist())
                    .then_with(|| (!b.prompt.scope.is_global()).cmp(&(!a.prompt.scope.is_global())))
                    .then_with(|| b.prompt.updated_at.cmp(&a.prompt.updated_at))
                    .then_with(|| a.prompt.id.cmp(&b.prompt.id))
            });
            entries.insert(key, entry_list);
        }

        regex_entries.sort_by(|a, b| {
            b.effective_app_filter
                .has_allowlist()
                .cmp(&a.effective_app_filter.has_allowlist())
                .then_with(|| (!b.prompt.scope.is_global()).cmp(&(!a.prompt.scope.is_global())))
                .then_with(|| b.prompt.updated_at.cmp(&a.prompt.updated_at))
                .then_with(|| a.prompt.id.cmp(&b.prompt.id))
        });

        let regex_set = if regex_entries.is_empty() {
            None
        } else {
            let anchored_patterns: Vec<String> = regex_entries
                .iter()
                .map(|entry| format!("(?:{})\\z", entry.pattern))
                .collect();
            RegexSetBuilder::new(&anchored_patterns)
                .size_limit(REGEX_SET_SIZE_LIMIT)
                .dfa_size_limit(REGEX_SET_DFA_SIZE_LIMIT)
                .build()
                .ok()
        };

        Self {
            entries,
            regex_set,
            regex_entries,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.regex_entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len() + self.regex_entries.len()
    }

    fn select_candidate(&self, key: &str, target_exe: Option<&str>) -> Option<&TriggerEntry> {
        self.entries
            .get(key)?
            .iter()
            .find(|entry| entry.effective_app_filter.matches_exe(target_exe))
    }

    fn has_active_longer_prefix_sibling(&self, key: &str, target_exe: Option<&str>) -> bool {
        self.entries.iter().any(|(other_key, candidates)| {
            other_key.len() > key.len()
                && other_key.starts_with(key)
                && candidates
                    .iter()
                    .any(|entry| entry.effective_app_filter.matches_exe(target_exe))
        })
    }

    /// Avalia o conteúdo atual do buffer deslizante para o executável em foco `target_exe` e
    /// retorna uma correspondência exata quando:
    /// 1. Um gatilho literal casa no fim do buffer (com delimitador `' '` / `'\t'` ou imediato
    ///    sem irmão de prefixo mais longo); ou
    /// 2. Nenhum gatilho literal dispara e um gatilho regex ativo casa no fim do buffer sem
    ///    quebrar fronteira de palavra.
    pub fn match_buffer(
        &self,
        buffer: &TriggerRollingBuffer,
        target_exe: Option<&str>,
    ) -> Option<TriggerExpansionMatch> {
        self.match_str(buffer.as_str(), target_exe)
    }

    fn match_literal_str(
        &self,
        raw: &str,
        target_exe: Option<&str>,
    ) -> Option<TriggerExpansionMatch> {
        if self.entries.is_empty() {
            return None;
        }

        // Caso 1: gatilho seguido de delimitador (' ' ou '\t').
        if let Some(last) = raw.chars().last()
            && matches!(last, ' ' | '\t')
        {
            let before_delim = &raw[..raw.len() - last.len_utf8()];
            if let Some(token) = trailing_boundary_token(before_delim) {
                let key = token.to_lowercase();
                if let Some(entry) = self.select_candidate(&key, target_exe) {
                    return Some(TriggerExpansionMatch {
                        prompt: entry.prompt.clone(),
                        trigger: entry.trigger.clone(),
                        backspace_count: entry.trigger_graphemes.saturating_add(1),
                        trailing_delimiter: Some(last),
                        requires_overlay: entry.requires_overlay,
                        captures: BTreeMap::new(),
                    });
                }
            }
            return None;
        }

        // Caso 2: correspondência exata imediata quando não há outro gatilho mais longo ativo
        // para `target_exe` com o mesmo prefixo.
        let token = trailing_boundary_token(raw)?;
        let key = token.to_lowercase();
        let entry = self.select_candidate(&key, target_exe)?;
        if self.has_active_longer_prefix_sibling(&key, target_exe) {
            return None;
        }
        Some(TriggerExpansionMatch {
            prompt: entry.prompt.clone(),
            trigger: entry.trigger.clone(),
            backspace_count: entry.trigger_graphemes,
            trailing_delimiter: None,
            requires_overlay: entry.requires_overlay,
            captures: BTreeMap::new(),
        })
    }

    fn match_regex_str(
        &self,
        raw: &str,
        target_exe: Option<&str>,
    ) -> Option<TriggerExpansionMatch> {
        if self.regex_entries.is_empty() {
            return None;
        }
        if let Some(ref set) = self.regex_set {
            for idx in set.matches(raw).into_iter() {
                if let Some(entry) = self.regex_entries.get(idx)
                    && let Some(matched) = try_match_regex_entry(entry, raw, target_exe)
                {
                    return Some(matched);
                }
            }
            return None;
        }
        for entry in &self.regex_entries {
            if let Some(matched) = try_match_regex_entry(entry, raw, target_exe) {
                return Some(matched);
            }
        }
        None
    }

    pub fn match_str(&self, raw: &str, target_exe: Option<&str>) -> Option<TriggerExpansionMatch> {
        if self.is_empty() || raw.is_empty() {
            return None;
        }
        self.match_literal_str(raw, target_exe)
            .or_else(|| self.match_regex_str(raw, target_exe))
    }
}

fn try_match_regex_entry(
    entry: &RegexTriggerEntry,
    raw: &str,
    target_exe: Option<&str>,
) -> Option<TriggerExpansionMatch> {
    if !entry.effective_app_filter.matches_exe(target_exe) {
        return None;
    }
    let caps = entry.regex.captures(raw)?;
    let full = caps.get(0)?;
    let matched_text = full.as_str();
    if matched_text.is_empty() {
        return None;
    }
    if full.start() > 0
        && raw[..full.start()]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    {
        return None;
    }
    let mut captures = BTreeMap::new();
    for name in entry.regex.capture_names().flatten() {
        if let Some(m) = caps.name(name) {
            captures.insert(name.to_string(), m.as_str().to_string());
        }
    }
    Some(TriggerExpansionMatch {
        prompt: entry.prompt.clone(),
        trigger: matched_text.to_string(),
        backspace_count: matched_text.graphemes(true).count(),
        trailing_delimiter: None,
        requires_overlay: entry.requires_overlay,
        captures,
    })
}

/// Extrai o token final de `text` quando ele começa no início da string ou logo após espaço em
/// branco. Retorna `None` se `text` estiver vazio ou terminar com espaço em branco.
fn trailing_boundary_token(text: &str) -> Option<&str> {
    if text.is_empty() || text.chars().last().is_some_and(char::is_whitespace) {
        return None;
    }
    let start = text.rfind(char::is_whitespace).map_or(0, |idx| {
        idx + text[idx..].chars().next().map_or(1, char::len_utf8)
    });
    let token = &text[start..];
    (!token.is_empty()).then_some(token)
}

/// Resultado pronto para colagem in-place após expandir variáveis e remover `{{cursor}}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectExpansionPlan {
    pub text: String,
    pub original_text: String,
    pub expanded_graphemes: usize,
    pub backspace_count: usize,
    pub cursor_rewind: usize,
    pub mentions_clipboard: bool,
}

/// Expande variáveis vivas/estáticas do snippet e calcula o texto final e o recuo de `{{cursor}}`.
pub fn plan_direct_expansion(
    matched: &TriggerExpansionMatch,
    base_vars: &Variables,
) -> DirectExpansionPlan {
    plan_direct_expansion_with_library(matched, &QuickLibrary::default(), base_vars)
}

/// Expande variáveis vivas/estáticas e referências de snippets aninhados (`{{snippet:...}}`)
/// usando a biblioteca ativa.
pub fn plan_direct_expansion_with_library(
    matched: &TriggerExpansionMatch,
    library: &QuickLibrary,
    base_vars: &Variables,
) -> DirectExpansionPlan {
    let lookup = |target: &str| -> Option<&str> {
        let wanted = target.trim();
        library
            .prompts
            .iter()
            .find(|p| {
                p.title.eq_ignore_ascii_case(wanted)
                    || p.trigger
                        .as_deref()
                        .is_some_and(|t| t.eq_ignore_ascii_case(wanted))
                    || p.id.eq_ignore_ascii_case(wanted)
            })
            .map(|p| p.text.as_str())
    };
    let uses_clipboard =
        crate::variables::mentions_clipboard_with_snippets(&matched.prompt.text, &lookup);
    let vars = base_vars.clone().with_now().with_captures(
        matched
            .captures
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str())),
    );
    let run = crate::quick::run_quick_with_library(&matched.prompt, library, &vars);
    let (mut clean, cursor_offset) = extract_cursor(&run.text);
    let mut cursor_rewind = cursor_rewind_steps(&clean, cursor_offset);
    if let Some(delim) = matched.trailing_delimiter {
        clean.push(delim);
        if cursor_rewind > 0 {
            cursor_rewind = cursor_rewind.saturating_add(1);
        }
    }
    let mut original_text = matched.trigger.clone();
    if let Some(delim) = matched.trailing_delimiter {
        original_text.push(delim);
    }
    let expanded_graphemes = clean.graphemes(true).count();
    DirectExpansionPlan {
        text: clean,
        original_text,
        expanded_graphemes,
        backspace_count: matched.backspace_count,
        cursor_rewind,
        mentions_clipboard: uses_clipboard,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick::{DeliveryMode, QuickScope};

    fn prompt(id: &str, trigger: &str, text: &str) -> QuickPrompt {
        let mut p = QuickPrompt::new(id, id, text, 100);
        p.trigger = Some(trigger.to_string());
        p
    }

    fn type_text(buf: &mut TriggerRollingBuffer, hwnd: isize, text: &str, t: Instant) {
        for ch in text.chars() {
            buf.push(hwnd, HookKeyInput::Char(ch), t);
        }
    }

    #[test]
    fn rolling_buffer_is_bounded_and_redacts_debug() {
        let mut buf = TriggerRollingBuffer::default();
        let now = Instant::now();
        let long = "a".repeat(MAX_ROLLING_BUFFER_CHARS + 25);
        type_text(&mut buf, 1, &long, now);
        assert_eq!(buf.char_len(), MAX_ROLLING_BUFFER_CHARS);

        buf.clear();
        type_text(&mut buf, 1, "secret-password", now);
        let debug = format!("{buf:?}");
        assert!(
            !debug.contains("secret-password"),
            "Debug must never expose raw keystrokes: {debug}"
        );
        let key_debug = format!("{:?}", HookKeyInput::Char('x'));
        assert!(!key_debug.contains("'x'"));
    }

    #[test]
    fn rolling_buffer_clears_on_window_change_idle_timeout_and_clear_key() {
        let mut buf = TriggerRollingBuffer::new(Duration::from_secs(2));
        let t0 = Instant::now();
        type_text(&mut buf, 10, ":rev", t0);
        assert_eq!(buf.as_str(), ":rev");

        // Modifier-only Ignore does not clear.
        buf.push(10, HookKeyInput::Ignore, t0 + Duration::from_millis(100));
        assert_eq!(buf.as_str(), ":rev");

        // Backspace removes one character.
        buf.push(10, HookKeyInput::Backspace, t0 + Duration::from_millis(200));
        assert_eq!(buf.as_str(), ":re");

        // Foreground window change clears previous text before recording new char.
        buf.push(20, HookKeyInput::Char('x'), t0 + Duration::from_millis(300));
        assert_eq!(buf.as_str(), "x");

        // Clear key (navigation / chord) empties buffer.
        buf.push(20, HookKeyInput::Clear, t0 + Duration::from_millis(400));
        assert!(buf.is_empty());

        // Idle timeout clears buffer before recording next char.
        type_text(&mut buf, 20, ":sig", t0 + Duration::from_millis(500));
        buf.push(20, HookKeyInput::Char('z'), t0 + Duration::from_secs(3));
        assert_eq!(buf.as_str(), "z");
    }

    #[test]
    fn snapshot_matches_exact_trigger_and_disambiguates_prefix_siblings() {
        let prompts = vec![
            prompt("p1", ":rev", "Short review"),
            prompt("p2", ":review", "Full review"),
            prompt("p3", ":sig", "Best regards"),
        ];
        let snap = TriggerSnapshot::from_library(&prompts, None);
        let t0 = Instant::now();

        // Unambiguous trigger expands immediately on final char.
        let mut buf = TriggerRollingBuffer::default();
        type_text(&mut buf, 1, "hello :sig", t0);
        let m = snap.match_buffer(&buf, None).expect("should match :sig");
        assert_eq!(m.prompt.id, "p3");
        assert_eq!(m.backspace_count, 4);
        assert_eq!(m.trailing_delimiter, None);
        assert!(!m.requires_overlay);

        // Trigger that is a strict prefix of another waits for delimiter.
        let mut buf = TriggerRollingBuffer::default();
        type_text(&mut buf, 1, ":rev", t0);
        assert!(
            snap.match_buffer(&buf, None).is_none(),
            ":rev must wait for delimiter because :review exists"
        );
        buf.push(1, HookKeyInput::Char(' '), t0);
        let m = snap
            .match_buffer(&buf, None)
            .expect(":rev + space should disambiguate");
        assert_eq!(m.prompt.id, "p1");
        assert_eq!(m.backspace_count, 5);
        assert_eq!(m.trailing_delimiter, Some(' '));

        // Typing full :review expands immediately without needing delimiter.
        let mut buf = TriggerRollingBuffer::default();
        type_text(&mut buf, 1, ":review", t0);
        let m = snap.match_buffer(&buf, None).expect(":review should match");
        assert_eq!(m.prompt.id, "p2");
        assert_eq!(m.backspace_count, 7);
        assert_eq!(m.trailing_delimiter, None);
    }

    #[test]
    fn snapshot_requires_word_boundary_before_trigger() {
        let prompts = vec![prompt("p1", ":sig", "Signature")];
        let snap = TriggerSnapshot::from_library(&prompts, None);
        let mut buf = TriggerRollingBuffer::default();
        type_text(&mut buf, 1, "abc:sig", Instant::now());
        assert!(
            snap.match_buffer(&buf, None).is_none(),
            "mid-word trigger must not fire"
        );
    }

    #[test]
    fn snapshot_respects_project_scope_over_global() {
        let mut global = prompt("global", ":review", "Global review");
        global.scope = QuickScope::Global;
        let mut project = prompt("proj", ":review", "Project review");
        project.scope = QuickScope::project("c:/work/repo");
        let mut other = prompt("other", ":only", "Other project");
        other.scope = QuickScope::project("c:/work/other");

        let prompts = vec![global, project, other];
        let snap_proj = TriggerSnapshot::from_library(&prompts, Some("c:/work/repo"));
        let mut buf = TriggerRollingBuffer::default();
        type_text(&mut buf, 1, ":review", Instant::now());
        let m = snap_proj.match_buffer(&buf, None).unwrap();
        assert_eq!(m.prompt.id, "proj");

        let mut buf_other = TriggerRollingBuffer::default();
        type_text(&mut buf_other, 1, ":only", Instant::now());
        assert!(snap_proj.match_buffer(&buf_other, None).is_none());

        let snap_global = TriggerSnapshot::from_library(&prompts, None);
        let m_global = snap_global.match_buffer(&buf, None).unwrap();
        assert_eq!(m_global.prompt.id, "global");
    }

    #[test]
    fn snapshot_marks_form_fields_and_confirm_2_clicks_as_overlay() {
        let mut confirm = prompt("c1", ":deploy", "Deploy to prod");
        confirm.confirm_2_clicks = true;
        let form = prompt(
            "f1",
            ":bug",
            "Fix {{input:title}} with priority {{select:High,Low}}",
        );
        let plain = prompt("p1", ":hi", "Hello {{branch}}");

        let snap = TriggerSnapshot::from_library(&[confirm, form, plain], None);
        assert!(snap.match_str(":deploy", None).unwrap().requires_overlay);
        assert!(snap.match_str(":bug", None).unwrap().requires_overlay);
        assert!(!snap.match_str(":hi", None).unwrap().requires_overlay);
    }

    #[test]
    fn plan_direct_expansion_expands_live_vars_and_cursor_rewind() {
        let mut p = prompt(
            "p1",
            ":note",
            "[{{date}} {{branch}} {{workspace}}] {{clipboard}} -> {{cursor}}end",
        );
        p.delivery_mode = DeliveryMode::Send;
        let snap = TriggerSnapshot::from_library(&[p], None);
        let matched = snap.match_str(":note ", None).unwrap();
        let vars = Variables {
            branch: Some("main".into()),
            workspace: Some("prompt-lens".into()),
            clipboard: Some("CLIP".into()),
            ..Variables::default()
        };
        let plan = plan_direct_expansion(&matched, &vars);
        assert!(plan.mentions_clipboard);
        assert_eq!(plan.backspace_count, 6);
        assert!(plan.text.contains("main prompt-lens] CLIP -> end "));
        assert!(!plan.text.contains("{{date}}"));
        assert!(!plan.text.contains("{{cursor}}"));
        // "end" (3) + trailing ' ' (1) = 4 rewind steps to land at {{cursor}}.
        assert_eq!(plan.cursor_rewind, 4);
    }

    #[test]
    fn plan_direct_expansion_with_library_resolves_modified_clipboard_and_nested_snippets() {
        let sig = prompt("sig", ":sig", "Clip={{clipboard | trim | uppercase}}");
        let main = prompt("main", ":hello", "Hi! {{snippet:sig}}");
        let cyc_a = prompt("ca", ":ca", "A:{{snippet:cb}}");
        let cyc_b = prompt("cb", ":cb", "B:{{snippet:ca}}");
        let lib = QuickLibrary {
            folders: Vec::new(),
            prompts: vec![sig, main.clone(), cyc_a.clone(), cyc_b],
        };
        let snap = TriggerSnapshot::from_library(&lib.prompts, None);
        let matched = snap.match_str(":hello ", None).unwrap();
        let vars = Variables {
            clipboard: Some("  hello world  ".into()),
            ..Variables::default()
        };
        let plan = plan_direct_expansion_with_library(&matched, &lib, &vars);
        assert!(plan.mentions_clipboard);
        assert_eq!(plan.text, "Hi! Clip=HELLO WORLD ");

        let cyc_match = snap.match_str(":ca ", None).unwrap();
        let cyc_plan = plan_direct_expansion_with_library(&cyc_match, &lib, &vars);
        assert_eq!(cyc_plan.text, "A:B:{{snippet:ca}} ");
    }

    #[test]
    fn nested_snippet_form_fields_require_overlay_in_trigger_snapshot() {
        let child = prompt("child", ":child", "Branch: {{input:branch}}");
        let parent = prompt("parent", ":deploy", "Deploy {{snippet:child}}");
        let snap = TriggerSnapshot::from_library(&[child, parent], None);
        let matched = snap.match_str(":deploy ", None).unwrap();
        assert!(matched.requires_overlay);
    }

    #[test]
    fn pending_expansion_undo_validates_window_timeout_and_redacts_debug() {
        let p = prompt("p1", ":secret", "Expanded text");
        let snap = TriggerSnapshot::from_library(&[p], None);
        let matched = snap.match_str(":secret", None).unwrap();
        let plan = plan_direct_expansion(&matched, &Variables::default());
        assert_eq!(plan.original_text, ":secret");
        assert_eq!(
            plan.expanded_graphemes,
            "Expanded text".graphemes(true).count()
        );

        let t0 = Instant::now();
        let undo = PendingExpansionUndo::from_plan(42, 3, &plan, t0).expect("should record undo");
        assert_eq!(undo.original_text(), ":secret");
        assert_eq!(undo.forward_delete_count(), 0);
        // 13 graphemes before cursor - 1 already deleted by user's physical Backspace = 12.
        assert_eq!(undo.backward_delete_count(), 12);

        // Same window within timeout is valid.
        assert!(undo.is_valid(
            42,
            Some(3),
            t0 + Duration::from_secs(2),
            Duration::from_secs(5)
        ));
        assert!(undo.is_valid_default(42, Some(3), t0 + Duration::from_secs(2)));

        // Different window is invalid.
        assert!(!undo.is_valid(
            99,
            Some(3),
            t0 + Duration::from_secs(1),
            Duration::from_secs(5)
        ));

        // At or past timeout is expired.
        assert!(!undo.is_valid(
            42,
            Some(3),
            t0 + Duration::from_secs(5),
            Duration::from_secs(5)
        ));
        assert!(!undo.is_valid(
            42,
            Some(3),
            t0 + Duration::from_secs(6),
            Duration::from_secs(5)
        ));

        // Any click after the expansion may have moved the caret, so the undo is discarded.
        assert!(!undo.is_valid_default(42, Some(4), t0 + Duration::from_secs(1)));
        // Without click tracking the undo is never considered safe.
        assert!(!undo.is_valid_default(42, None, t0 + Duration::from_secs(1)));

        // Debug must redact original_text.
        let debug = format!("{undo:?}");
        assert!(
            !debug.contains(":secret"),
            "Debug must never expose original trigger text: {debug}"
        );
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn pending_expansion_undo_handles_cursor_rewind_and_start_of_snippet_guard() {
        let p_mid = prompt("p1", ":note", "Hello {{cursor}}world");
        let p_start = prompt("p2", ":start", "{{cursor}}prefix");
        let p_empty = prompt("p3", ":empty", "");
        let snap = TriggerSnapshot::from_library(&[p_mid, p_start, p_empty], None);
        let t0 = Instant::now();

        // Mid-snippet cursor with trailing delimiter: "Hello world " (12 graphemes),
        // cursor after "Hello " (6 before cursor, 6 after cursor).
        let matched = snap.match_str(":note ", None).unwrap();
        let plan = plan_direct_expansion(&matched, &Variables::default());
        assert_eq!(plan.original_text, ":note ");
        assert_eq!(plan.expanded_graphemes, 12);
        assert_eq!(plan.cursor_rewind, 6);
        let undo = PendingExpansionUndo::from_plan(7, 0, &plan, t0).expect("mid-cursor undo");
        assert_eq!(undo.before_cursor_graphemes(), 6);
        assert_eq!(undo.forward_delete_count(), 6);
        assert_eq!(undo.backward_delete_count(), 5);

        // Cursor at very start of snippet (before_cursor == 0): skip recording undo to avoid
        // deleting text before the snippet.
        let matched_start = snap.match_str(":start", None).unwrap();
        let plan_start = plan_direct_expansion(&matched_start, &Variables::default());
        assert_eq!(plan_start.expanded_graphemes, 6);
        assert_eq!(plan_start.cursor_rewind, 6);
        assert!(PendingExpansionUndo::from_plan(7, 0, &plan_start, t0).is_none());

        // Empty expansion produces no undo.
        let matched_empty = snap.match_str(":empty", None).unwrap();
        let plan_empty = plan_direct_expansion(&matched_empty, &Variables::default());
        assert_eq!(plan_empty.expanded_graphemes, 0);
        assert!(PendingExpansionUndo::from_plan(7, 0, &plan_empty, t0).is_none());
    }

    #[test]
    fn snapshot_respects_prompt_include_and_exclude_app_filters() {
        let mut only_code = prompt("p-code", ":gc", "git commit -m ''");
        only_code.app_filter = AppFilter::new(vec!["Code.exe".into()], Vec::new());

        let mut no_chrome = prompt("p-no-chrome", ":hi", "Hello");
        no_chrome.app_filter = AppFilter::new(Vec::new(), vec!["chrome.exe".into()]);

        let snap = TriggerSnapshot::from_library(&[only_code, no_chrome], None);

        // Allowlist matches case-insensitively and rejects other apps or unknown target.
        assert_eq!(
            snap.match_str(":gc", Some("code.exe")).unwrap().prompt.id,
            "p-code"
        );
        assert_eq!(
            snap.match_str(":gc", Some("CODE.EXE")).unwrap().prompt.id,
            "p-code"
        );
        assert!(snap.match_str(":gc", Some("chrome.exe")).is_none());
        assert!(snap.match_str(":gc", None).is_none());

        // Blocklist expands in non-excluded apps and blocks excluded app.
        assert_eq!(
            snap.match_str(":hi", Some("notepad.exe"))
                .unwrap()
                .prompt
                .id,
            "p-no-chrome"
        );
        assert!(snap.match_str(":hi", Some("Chrome.exe")).is_none());
    }

    #[test]
    fn snapshot_inherits_and_narrows_folder_app_filters() {
        let mut term_folder = QuickFolder::new("f-term", "Terminal", 1);
        term_folder.app_filter = AppFilter::new(
            vec!["windowsterminal.exe".into(), "code.exe".into()],
            Vec::new(),
        );

        let mut inherited = prompt("p-inh", ":gc", "git commit");
        inherited.folder_id = Some("f-term".into());

        let mut narrowed = prompt("p-nar", ":gp", "git push");
        narrowed.folder_id = Some("f-term".into());
        narrowed.app_filter = AppFilter::new(Vec::new(), vec!["code.exe".into()]);

        let mut browser_excl_folder = QuickFolder::new("f-ide", "IDE", 1);
        browser_excl_folder.app_filter =
            AppFilter::new(Vec::new(), vec!["chrome.exe".into(), "msedge.exe".into()]);

        let mut ide_prompt = prompt("p-ide", ":rev", "Review code");
        ide_prompt.folder_id = Some("f-ide".into());

        let snap = TriggerSnapshot::from_library_with_folders(
            &[term_folder, browser_excl_folder],
            &[inherited, narrowed, ide_prompt],
            None,
        );

        assert_eq!(
            snap.match_str(":gc", Some("windowsterminal.exe"))
                .unwrap()
                .prompt
                .id,
            "p-inh"
        );
        assert_eq!(
            snap.match_str(":gc", Some("code.exe")).unwrap().prompt.id,
            "p-inh"
        );
        assert!(snap.match_str(":gc", Some("chrome.exe")).is_none());

        // Prompt-level exclusion narrows folder allowlist.
        assert_eq!(
            snap.match_str(":gp", Some("windowsterminal.exe"))
                .unwrap()
                .prompt
                .id,
            "p-nar"
        );
        assert!(snap.match_str(":gp", Some("code.exe")).is_none());

        // Folder exclusion applies to all snippets inside the folder.
        assert_eq!(
            snap.match_str(":rev", Some("code.exe")).unwrap().prompt.id,
            "p-ide"
        );
        assert!(snap.match_str(":rev", Some("chrome.exe")).is_none());
        assert!(snap.match_str(":rev", Some("msedge.exe")).is_none());
    }

    #[test]
    fn snapshot_disambiguates_prefix_siblings_per_target_app() {
        let short = prompt("p-short", ":rev", "Short review");
        let mut long_code_only = prompt("p-long", ":review", "Full VS Code review");
        long_code_only.app_filter = AppFilter::new(vec!["code.exe".into()], Vec::new());

        let snap = TriggerSnapshot::from_library(&[short, long_code_only], None);

        // In code.exe, :review is active so :rev must wait for a delimiter.
        assert!(snap.match_str(":rev", Some("code.exe")).is_none());
        assert_eq!(
            snap.match_str(":rev ", Some("code.exe")).unwrap().prompt.id,
            "p-short"
        );
        assert_eq!(
            snap.match_str(":review", Some("code.exe"))
                .unwrap()
                .prompt
                .id,
            "p-long"
        );

        // In notepad.exe, :review is inactive so :rev expands immediately without a delimiter.
        assert_eq!(
            snap.match_str(":rev", Some("notepad.exe"))
                .unwrap()
                .prompt
                .id,
            "p-short"
        );
    }

    #[test]
    fn snapshot_resolves_deterministic_precedence_for_shared_triggers() {
        // Scenario: :sig shared by outlook.exe, slack.exe, project-scoped fallback, and global fallback.
        let mut global_fallback = prompt("z-global", ":sig", "Regards");
        global_fallback.updated_at = 500;

        let mut project_fallback = prompt("m-project", ":sig", "Project regards");
        project_fallback.scope = QuickScope::project("c:/work/repo");
        project_fallback.updated_at = 200;

        let mut outlook_global = prompt("o-outlook", ":sig", "Formal signature");
        outlook_global.app_filter = AppFilter::new(vec!["outlook.exe".into()], Vec::new());
        outlook_global.updated_at = 100;

        let mut slack_global = prompt("s-slack", ":sig", "Thanks!");
        slack_global.app_filter = AppFilter::new(vec!["slack.exe".into()], Vec::new());
        slack_global.updated_at = 100;

        let snap = TriggerSnapshot::from_library(
            &[
                global_fallback,
                project_fallback,
                outlook_global,
                slack_global,
            ],
            Some("c:/work/repo"),
        );

        // Allowlisted match beats project-scoped and newer global fallback.
        assert_eq!(
            snap.match_str(":sig", Some("outlook.exe"))
                .unwrap()
                .prompt
                .id,
            "o-outlook"
        );
        assert_eq!(
            snap.match_str(":sig", Some("slack.exe")).unwrap().prompt.id,
            "s-slack"
        );
        // Project-scoped fallback beats newer global fallback in other apps.
        assert_eq!(
            snap.match_str(":sig", Some("notepad.exe"))
                .unwrap()
                .prompt
                .id,
            "m-project"
        );

        // Tie-breaking among same-tier allowlisted candidates: project > updated_at > lexical id.
        let mut a_old = prompt("a-id", ":tie_time", "A");
        a_old.app_filter = AppFilter::new(vec!["code.exe".into()], Vec::new());
        a_old.updated_at = 100;

        let mut b_new = prompt("b-id", ":tie_time", "B");
        b_new.app_filter = AppFilter::new(vec!["code.exe".into()], Vec::new());
        b_new.updated_at = 200;

        let mut a_same_time = prompt("a-tie", ":tie_id", "A2");
        a_same_time.app_filter = AppFilter::new(vec!["code.exe".into()], Vec::new());
        a_same_time.updated_at = 200;

        let mut b_same_time = prompt("b-tie", ":tie_id", "B2");
        b_same_time.app_filter = AppFilter::new(vec!["code.exe".into()], Vec::new());
        b_same_time.updated_at = 200;

        let snap_ties = TriggerSnapshot::from_library(
            &[a_old, b_new, b_same_time, a_same_time],
            Some("c:/work/repo"),
        );
        assert_eq!(
            snap_ties
                .match_str(":tie_time", Some("code.exe"))
                .unwrap()
                .prompt
                .id,
            "b-id"
        );
        assert_eq!(
            snap_ties
                .match_str(":tie_id", Some("code.exe"))
                .unwrap()
                .prompt
                .id,
            "a-tie"
        );
    }

    fn regex_prompt(id: &str, pattern: &str, text: &str) -> QuickPrompt {
        let mut p = QuickPrompt::new(id, id, text, 100);
        p.trigger = Some(pattern.to_string());
        p.trigger_mode = TriggerMode::Regex;
        p
    }

    #[test]
    fn regex_trigger_expands_named_captures_and_restores_exact_text_on_undo() {
        let greet = regex_prompt(
            "p-greet",
            r":greet\((?P<person>[^)]+)\)",
            "Hello {{person}}",
        );
        let lib = QuickLibrary {
            folders: Vec::new(),
            prompts: vec![greet.clone()],
        };
        let snap = TriggerSnapshot::from_library(&lib.prompts, None);
        let t0 = Instant::now();

        let mut buf = TriggerRollingBuffer::default();
        type_text(&mut buf, 1, "say :greet(Ada)", t0);
        let matched = snap
            .match_buffer(&buf, Some("notepad.exe"))
            .expect("should match :greet(Ada)");
        assert_eq!(matched.prompt.id, "p-greet");
        assert_eq!(matched.trigger, ":greet(Ada)");
        assert_eq!(matched.backspace_count, 11);
        assert_eq!(matched.trailing_delimiter, None);
        assert_eq!(
            matched.captures.get("person").map(String::as_str),
            Some("Ada")
        );

        let plan = plan_direct_expansion_with_library(&matched, &lib, &Variables::default());
        assert_eq!(plan.text, "Hello Ada");
        assert_eq!(plan.original_text, ":greet(Ada)");
        assert_eq!(plan.backspace_count, 11);

        let undo = PendingExpansionUndo::from_plan(1, 7, &plan, t0).expect("undo should be valid");
        assert_eq!(undo.original_text(), ":greet(Ada)");
        assert!(format!("{undo:?}").contains("<redacted>"));
        assert!(!format!("{undo:?}").contains("Ada"));
    }

    #[test]
    fn regex_captures_work_with_live_vars_modifiers_and_never_reexpand() {
        let p = regex_prompt(
            "p-jira",
            r"jira-(?<num>\d+):(?P<tag>[^;]+);",
            "[{{date}}] JIRA-{{num}} ({{tag | trim | uppercase}}) on {{branch}}",
        );
        let lib = QuickLibrary {
            folders: Vec::new(),
            prompts: vec![p],
        };
        let snap = TriggerSnapshot::from_library(&lib.prompts, None);

        let matched = snap
            .match_str("fix jira-1234: urgent ;", None)
            .expect("should match jira regex with spaces");
        let base_vars = Variables {
            branch: Some("main".into()),
            ..Default::default()
        };
        let plan = plan_direct_expansion_with_library(&matched, &lib, &base_vars);
        assert!(plan.text.ends_with("] JIRA-1234 (URGENT) on main"));

        // Captured variable syntax like {{branch}} must be inserted literally.
        let p_lit = regex_prompt("p-lit", r":echo\((?P<val>[^)]+)\)", "Val={{val}}");
        let lib_lit = QuickLibrary {
            folders: Vec::new(),
            prompts: vec![p_lit],
        };
        let snap_lit = TriggerSnapshot::from_library(&lib_lit.prompts, None);
        let m_lit = snap_lit
            .match_str(":echo({{branch}})", None)
            .expect("should match");
        let plan_lit = plan_direct_expansion_with_library(&m_lit, &lib_lit, &base_vars);
        assert_eq!(plan_lit.text, "Val={{branch}}");
    }

    #[test]
    fn regex_matching_respects_literal_first_app_filter_precedence_boundaries_and_empty_rejection()
    {
        let lit = prompt("p-literal", "jira-100", "Literal match");
        let mut rx_global = regex_prompt("z-global", r"jira-(?P<id>\d+)", "Global {{id}}");
        rx_global.updated_at = 500;

        let mut rx_project = regex_prompt("m-project", r"jira-(?P<id>\d+)", "Project {{id}}");
        rx_project.scope = QuickScope::project("c:/work/repo");
        rx_project.updated_at = 200;

        let mut rx_code = regex_prompt("c-code", r"jira-(?P<id>\d+)", "Code {{id}}");
        rx_code.app_filter = AppFilter::new(vec!["code.exe".into()], Vec::new());
        rx_code.updated_at = 100;

        // Invalid and empty-matching regexes must be ignored at compile time.
        let rx_empty = regex_prompt("p-empty", "a*", "Never");
        let rx_invalid = regex_prompt("p-bad", "[unclosed", "Never");

        let snap = TriggerSnapshot::from_library(
            &[lit, rx_global, rx_project, rx_code, rx_empty, rx_invalid],
            Some("c:/work/repo"),
        );

        // Literal trigger wins over regex on exact match.
        assert_eq!(
            snap.match_str("jira-100", Some("code.exe"))
                .unwrap()
                .prompt
                .id,
            "p-literal"
        );
        // Allowlisted app wins over project/global fallback regexes.
        assert_eq!(
            snap.match_str("jira-42", Some("code.exe"))
                .unwrap()
                .prompt
                .id,
            "c-code"
        );
        // Project scope wins over global fallback when app allowlist doesn't match.
        assert_eq!(
            snap.match_str("jira-42", Some("notepad.exe"))
                .unwrap()
                .prompt
                .id,
            "m-project"
        );
        // Mid-word match is rejected to prevent accidental expansions.
        assert!(snap.match_str("myjira-42", Some("notepad.exe")).is_none());
        // Preceded by punctuation or whitespace is allowed.
        assert_eq!(
            snap.match_str("(jira-42", Some("notepad.exe"))
                .unwrap()
                .prompt
                .id,
            "m-project"
        );
        // Empty-matching regex never fires on arbitrary text.
        assert!(snap.match_str("hello", Some("notepad.exe")).is_none());
    }
}
