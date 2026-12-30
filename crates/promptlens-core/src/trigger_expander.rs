//! Motor puro em memória para expansão automática de gatilhos de Quick Prompts fora do app.
//!
//! Mantém um buffer deslizante limitado (`MAX_ROLLING_BUFFER_CHARS`) somente em RAM, nunca
//! grava nem imprime caracteres digitados, e limpa o buffer em trocas de janela, teclas de
//! navegação, atalhos com modificadores ou inatividade.

use crate::quick::{
    QuickAppFilter, QuickFolder, QuickLibrary, QuickPrompt, has_form_fields_with_prompts,
};
use crate::variables::{Variables, cursor_rewind_steps, extract_cursor};
use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

/// Tamanho máximo em caracteres do buffer deslizante em memória.
pub const MAX_ROLLING_BUFFER_CHARS: usize = 64;

/// Tempo de inatividade após o qual o buffer deslizante é limpo automaticamente.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(3);

/// Janela padrão durante a qual um único `Backspace` reverte a última expansão direta.
pub const DEFAULT_UNDO_TIMEOUT: Duration = Duration::from_secs(10);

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

/// Estado efêmero em RAM da última expansão direta para permitir desfazer com um `Backspace`.
///
/// Nunca expõe o texto original em `Debug` nem persiste conteúdo em disco.
#[derive(Clone, PartialEq, Eq)]
pub struct PendingExpansionUndo {
    window_id: isize,
    original_typed: String,
    expanded_graphemes: usize,
    cursor_rewind: usize,
    expanded_at: Instant,
}

impl fmt::Debug for PendingExpansionUndo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingExpansionUndo")
            .field("window_id", &self.window_id)
            .field("original_typed", &"<redacted>")
            .field("expanded_graphemes", &self.expanded_graphemes)
            .field("cursor_rewind", &self.cursor_rewind)
            .finish()
    }
}

impl PendingExpansionUndo {
    /// Cria um registro de desfazer quando houve ao menos um grafema expandido antes do cursor.
    ///
    /// Quando `before_cursor == 0` (cursor posicionado no início do snippet), retorna `None` para
    /// que o `Backspace` físico não apague texto anterior ao snippet.
    pub fn new(
        window_id: isize,
        original_typed: String,
        expanded_graphemes: usize,
        cursor_rewind: usize,
        expanded_at: Instant,
    ) -> Option<Self> {
        let before_cursor = expanded_graphemes.saturating_sub(cursor_rewind);
        if expanded_graphemes == 0 || before_cursor == 0 {
            return None;
        }
        Some(Self {
            window_id,
            original_typed,
            expanded_graphemes,
            cursor_rewind,
            expanded_at,
        })
    }

    pub fn is_valid_for(&self, window_id: isize, now: Instant, timeout: Duration) -> bool {
        self.window_id == window_id && now.saturating_duration_since(self.expanded_at) < timeout
    }

    /// Quantidade de grafemas antes do cursor após a expansão (sempre >= 1).
    pub fn before_cursor_graphemes(&self) -> usize {
        self.expanded_graphemes.saturating_sub(self.cursor_rewind)
    }

    /// Quantidade adicional de `VK_BACK` após o `Backspace` físico já encaminhado ao app alvo.
    pub fn additional_backward_deletes(&self) -> usize {
        self.before_cursor_graphemes().saturating_sub(1)
    }

    /// Quantidade de `VK_DELETE` (para frente) necessária quando havia `{{cursor}}`.
    pub fn forward_deletes(&self) -> usize {
        self.cursor_rewind
    }

    pub fn original_typed(&self) -> &str {
        &self.original_typed
    }
}

/// Entrada pré-computada de um gatilho ativo no snapshot sincronizado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerEntry {
    pub prompt: QuickPrompt,
    pub trigger: String,
    pub trigger_lower: String,
    pub trigger_graphemes: usize,
    pub has_longer_prefix_sibling: bool,
    pub requires_overlay: bool,
    pub effective_filter: QuickAppFilter,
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
}

/// Snapshot imutável dos gatilhos aplicáveis ao escopo ativo (global + projeto atual).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TriggerSnapshot {
    entries: HashMap<String, Vec<TriggerEntry>>,
}

impl TriggerSnapshot {
    /// Constrói um snapshot respeitando o escopo global e `project_key` (sem filtros de pasta).
    pub fn from_library(prompts: &[QuickPrompt], project_key: Option<&str>) -> Self {
        Self::from_library_with_folders(&[], prompts, project_key)
    }

    /// Constrói um snapshot respeitando escopo global/projeto e filtros de executável por pasta e
    /// snippet.
    ///
    /// Precedência determinística entre candidatos que correspondem ao executável ativo:
    /// 1. correspondência com lista de permissão (`include_apps`) antes de fallback;
    /// 2. escopo de projeto antes de global;
    /// 3. `updated_at` mais recente;
    /// 4. desempate lexical por `id`.
    pub fn from_library_with_folders(
        folders: &[QuickFolder],
        prompts: &[QuickPrompt],
        project_key: Option<&str>,
    ) -> Self {
        let folder_by_id: HashMap<&str, &QuickFolder> =
            folders.iter().map(|f| (f.id.as_str(), f)).collect();
        let mut grouped: HashMap<String, Vec<(&QuickPrompt, QuickAppFilter)>> = HashMap::new();
        for prompt in prompts {
            if !prompt.scope.applies_to(project_key) {
                continue;
            }
            let Some(trigger) = prompt.trigger.as_deref() else {
                continue;
            };
            let trimmed = trigger.trim();
            if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
                continue;
            }
            let folder_filter = prompt
                .folder_id
                .as_deref()
                .and_then(|id| folder_by_id.get(id))
                .map(|f| &f.app_filter);
            let effective_filter = QuickAppFilter::effective(folder_filter, &prompt.app_filter);
            let key = trimmed.to_lowercase();
            grouped
                .entry(key)
                .or_default()
                .push((prompt, effective_filter));
        }

        let all_keys: Vec<String> = grouped.keys().cloned().collect();
        let mut entries: HashMap<String, Vec<TriggerEntry>> = HashMap::with_capacity(grouped.len());
        for (key, mut candidates) in grouped {
            candidates.sort_by(|(a_prompt, a_filter), (b_prompt, b_filter)| {
                let a_key = (
                    a_filter.has_allowlist(),
                    !a_prompt.scope.is_global(),
                    a_prompt.updated_at,
                    std::cmp::Reverse(a_prompt.id.as_str()),
                );
                let b_key = (
                    b_filter.has_allowlist(),
                    !b_prompt.scope.is_global(),
                    b_prompt.updated_at,
                    std::cmp::Reverse(b_prompt.id.as_str()),
                );
                b_key.cmp(&a_key)
            });
            let has_longer_prefix_sibling = all_keys
                .iter()
                .any(|other| other.len() > key.len() && other.starts_with(&key));
            let built: Vec<TriggerEntry> = candidates
                .into_iter()
                .map(|(prompt, effective_filter)| {
                    let trigger = prompt.trigger.as_deref().unwrap_or_default().trim();
                    let requires_overlay =
                        prompt.confirm_2_clicks || has_form_fields_with_prompts(prompt, prompts);
                    TriggerEntry {
                        prompt: prompt.clone(),
                        trigger: trigger.to_string(),
                        trigger_lower: key.clone(),
                        trigger_graphemes: trigger.graphemes(true).count(),
                        has_longer_prefix_sibling,
                        requires_overlay,
                        effective_filter,
                    }
                })
                .collect();
            entries.insert(key, built);
        }
        Self { entries }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    fn best_entry_for(&self, key: &str, target_exe: Option<&str>) -> Option<&TriggerEntry> {
        self.entries
            .get(key)?
            .iter()
            .find(|entry| entry.effective_filter.matches(target_exe))
    }

    fn has_longer_prefix_sibling_for(&self, key: &str, target_exe: Option<&str>) -> bool {
        self.entries.iter().any(|(other_key, candidates)| {
            other_key.len() > key.len()
                && other_key.starts_with(key)
                && candidates
                    .iter()
                    .any(|entry| entry.effective_filter.matches(target_exe))
        })
    }

    /// Avalia o conteúdo atual do buffer deslizante sem contexto de executável alvo.
    pub fn match_buffer(&self, buffer: &TriggerRollingBuffer) -> Option<TriggerExpansionMatch> {
        self.match_str_for_exe(buffer.as_str(), None)
    }

    /// Avalia o conteúdo atual do buffer deslizante considerando o executável alvo em foco.
    pub fn match_buffer_for_exe(
        &self,
        buffer: &TriggerRollingBuffer,
        target_exe: Option<&str>,
    ) -> Option<TriggerExpansionMatch> {
        self.match_str_for_exe(buffer.as_str(), target_exe)
    }

    pub fn match_str(&self, raw: &str) -> Option<TriggerExpansionMatch> {
        self.match_str_for_exe(raw, None)
    }

    /// Avalia `raw` para `target_exe` e retorna uma correspondência exata quando:
    /// 1. O buffer termina com um delimitador (`' '` ou `'\t'`) imediatamente após um gatilho
    ///    exato delimitado no início; ou
    /// 2. O buffer termina diretamente com um gatilho exato delimitado no início e nenhum outro
    ///    gatilho aplicável a `target_exe` tem esse texto como prefixo estrito.
    pub fn match_str_for_exe(
        &self,
        raw: &str,
        target_exe: Option<&str>,
    ) -> Option<TriggerExpansionMatch> {
        if self.entries.is_empty() || raw.is_empty() {
            return None;
        }

        // Caso 1: gatilho seguido de delimitador (' ' ou '\t').
        if let Some(last) = raw.chars().last()
            && matches!(last, ' ' | '\t')
        {
            let before_delim = &raw[..raw.len() - last.len_utf8()];
            if let Some(token) = trailing_boundary_token(before_delim) {
                let key = token.to_lowercase();
                if let Some(entry) = self.best_entry_for(&key, target_exe) {
                    return Some(TriggerExpansionMatch {
                        prompt: entry.prompt.clone(),
                        trigger: entry.trigger.clone(),
                        backspace_count: entry.trigger_graphemes.saturating_add(1),
                        trailing_delimiter: Some(last),
                        requires_overlay: entry.requires_overlay,
                    });
                }
            }
            return None;
        }

        // Caso 2: correspondência exata imediata quando não há outro gatilho aplicável mais longo
        // com o mesmo prefixo.
        let token = trailing_boundary_token(raw)?;
        let key = token.to_lowercase();
        let entry = self.best_entry_for(&key, target_exe)?;
        if self.has_longer_prefix_sibling_for(&key, target_exe) {
            return None;
        }
        Some(TriggerExpansionMatch {
            prompt: entry.prompt.clone(),
            trigger: entry.trigger.clone(),
            backspace_count: entry.trigger_graphemes,
            trailing_delimiter: None,
            requires_overlay: entry.requires_overlay,
        })
    }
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
    pub backspace_count: usize,
    pub cursor_rewind: usize,
    pub mentions_clipboard: bool,
    /// Texto original digitado pelo usuário (gatilho + eventual delimitador final), usado no undo.
    pub original_typed: String,
    /// Total de grafemas no texto expandido `text`, usado para calcular deleções no undo.
    pub expanded_graphemes: usize,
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
    let vars = base_vars.clone().with_now();
    let run = crate::quick::run_quick_with_library(&matched.prompt, library, &vars);
    let (mut clean, cursor_offset) = extract_cursor(&run.text);
    let mut cursor_rewind = cursor_rewind_steps(&clean, cursor_offset);
    let mut original_typed = matched.trigger.clone();
    if let Some(delim) = matched.trailing_delimiter {
        clean.push(delim);
        original_typed.push(delim);
        if cursor_rewind > 0 {
            cursor_rewind = cursor_rewind.saturating_add(1);
        }
    }
    let expanded_graphemes = clean.graphemes(true).count();
    DirectExpansionPlan {
        text: clean,
        backspace_count: matched.backspace_count,
        cursor_rewind,
        mentions_clipboard: uses_clipboard,
        original_typed,
        expanded_graphemes,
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
        let m = snap.match_buffer(&buf).expect("should match :sig");
        assert_eq!(m.prompt.id, "p3");
        assert_eq!(m.backspace_count, 4);
        assert_eq!(m.trailing_delimiter, None);
        assert!(!m.requires_overlay);

        // Trigger that is a strict prefix of another waits for delimiter.
        let mut buf = TriggerRollingBuffer::default();
        type_text(&mut buf, 1, ":rev", t0);
        assert!(
            snap.match_buffer(&buf).is_none(),
            ":rev must wait for delimiter because :review exists"
        );
        buf.push(1, HookKeyInput::Char(' '), t0);
        let m = snap
            .match_buffer(&buf)
            .expect(":rev + space should disambiguate");
        assert_eq!(m.prompt.id, "p1");
        assert_eq!(m.backspace_count, 5);
        assert_eq!(m.trailing_delimiter, Some(' '));

        // Typing full :review expands immediately without needing delimiter.
        let mut buf = TriggerRollingBuffer::default();
        type_text(&mut buf, 1, ":review", t0);
        let m = snap.match_buffer(&buf).expect(":review should match");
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
            snap.match_buffer(&buf).is_none(),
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
        let m = snap_proj.match_buffer(&buf).unwrap();
        assert_eq!(m.prompt.id, "proj");

        let mut buf_other = TriggerRollingBuffer::default();
        type_text(&mut buf_other, 1, ":only", Instant::now());
        assert!(snap_proj.match_buffer(&buf_other).is_none());

        let snap_global = TriggerSnapshot::from_library(&prompts, None);
        let m_global = snap_global.match_buffer(&buf).unwrap();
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
        assert!(snap.match_str(":deploy").unwrap().requires_overlay);
        assert!(snap.match_str(":bug").unwrap().requires_overlay);
        assert!(!snap.match_str(":hi").unwrap().requires_overlay);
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
        let matched = snap.match_str(":note ").unwrap();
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
        let matched = snap.match_str(":hello ").unwrap();
        let vars = Variables {
            clipboard: Some("  hello world  ".into()),
            ..Variables::default()
        };
        let plan = plan_direct_expansion_with_library(&matched, &lib, &vars);
        assert!(plan.mentions_clipboard);
        assert_eq!(plan.text, "Hi! Clip=HELLO WORLD ");

        let cyc_match = snap.match_str(":ca ").unwrap();
        let cyc_plan = plan_direct_expansion_with_library(&cyc_match, &lib, &vars);
        assert_eq!(cyc_plan.text, "A:B:{{snippet:ca}} ");
    }

    #[test]
    fn nested_snippet_form_fields_require_overlay_in_trigger_snapshot() {
        let child = prompt("child", ":child", "Branch: {{input:branch}}");
        let parent = prompt("parent", ":deploy", "Deploy {{snippet:child}}");
        let snap = TriggerSnapshot::from_library(&[child, parent], None);
        let matched = snap.match_str(":deploy ").unwrap();
        assert!(matched.requires_overlay);
    }

    #[test]
    fn pending_expansion_undo_validates_window_timeout_counts_and_redacts_debug() {
        let t0 = Instant::now();
        // Cursor in the middle: "Hello world!" (12 graphemes), cursor_rewind = 6 ("world!")
        let undo = PendingExpansionUndo::new(42, ":secret ".into(), 12, 6, t0).unwrap();
        assert_eq!(undo.before_cursor_graphemes(), 6);
        assert_eq!(undo.additional_backward_deletes(), 5);
        assert_eq!(undo.forward_deletes(), 6);
        assert_eq!(undo.original_typed(), ":secret ");
        assert!(undo.is_valid_for(42, t0 + Duration::from_secs(2), DEFAULT_UNDO_TIMEOUT));
        assert!(!undo.is_valid_for(99, t0 + Duration::from_secs(2), DEFAULT_UNDO_TIMEOUT));
        assert!(!undo.is_valid_for(42, t0 + DEFAULT_UNDO_TIMEOUT, DEFAULT_UNDO_TIMEOUT));

        let debug_str = format!("{undo:?}");
        assert!(!debug_str.contains(":secret"));
        assert!(debug_str.contains("<redacted>"));

        // Cursor at start of snippet (before_cursor == 0) must not create undo
        assert!(PendingExpansionUndo::new(42, ":a".into(), 5, 5, t0).is_none());
        // Empty expansion must not create undo
        assert!(PendingExpansionUndo::new(42, ":a".into(), 0, 0, t0).is_none());
    }

    #[test]
    fn app_filter_allowlist_blocklist_folder_inheritance_and_precedence() {
        let mut folder = QuickFolder::new("f-term", "Terminal", 10);
        folder.app_filter = QuickAppFilter {
            include_apps: vec!["WindowsTerminal.exe".into()],
            exclude_apps: Vec::new(),
        };

        let mut inherited = prompt("p-term", ":gc", "git commit -m ''");
        inherited.folder_id = Some("f-term".into());

        let mut excluded = prompt("p-nochrome", ":note", "plain note");
        excluded.app_filter.exclude_apps = vec!["chrome.exe".into()];

        let mut sig_global = prompt("sig-global", ":sig", "Best,");
        sig_global.updated_at = 200;

        let mut sig_project = prompt("sig-project", ":sig", "Project sig");
        sig_project.scope = QuickScope::project("c:/work/repo");
        sig_project.updated_at = 100;

        let mut sig_outlook = prompt("sig-outlook", ":sig", "Kind regards,");
        sig_outlook.app_filter.include_apps = vec!["Outlook.exe".into()];
        sig_outlook.updated_at = 50;

        let prompts = vec![inherited, excluded, sig_global, sig_project, sig_outlook];
        let snap =
            TriggerSnapshot::from_library_with_folders(&[folder], &prompts, Some("c:/work/repo"));

        // Folder inheritance: :gc matches only in windowsterminal.exe (case-insensitive)
        assert_eq!(
            snap.match_str_for_exe(":gc", Some("windowsterminal.exe"))
                .map(|m| m.prompt.id),
            Some("p-term".into())
        );
        assert!(snap.match_str_for_exe(":gc", Some("chrome.exe")).is_none());

        // Blocklist: :note matches in notepad.exe, blocked in chrome.exe
        assert_eq!(
            snap.match_str_for_exe(":note", Some("notepad.exe"))
                .map(|m| m.prompt.id),
            Some("p-nochrome".into())
        );
        assert!(
            snap.match_str_for_exe(":note", Some("Chrome.exe"))
                .is_none()
        );

        // Precedence: allowlisted match beats project-scoped, which beats global
        assert_eq!(
            snap.match_str_for_exe(":sig", Some("outlook.exe"))
                .map(|m| m.prompt.id),
            Some("sig-outlook".into())
        );
        assert_eq!(
            snap.match_str_for_exe(":sig", Some("notepad.exe"))
                .map(|m| m.prompt.id),
            Some("sig-project".into())
        );

        let snap_global = TriggerSnapshot::from_library_with_folders(&[], &prompts, None);
        assert_eq!(
            snap_global
                .match_str_for_exe(":sig", Some("notepad.exe"))
                .map(|m| m.prompt.id),
            Some("sig-global".into())
        );
    }

    #[test]
    fn app_scoped_longer_prefix_sibling_does_not_block_unrelated_app() {
        let short = prompt("p-short", ":g", "generic");
        let mut long_code = prompt("p-long", ":git", "git in code");
        long_code.app_filter.include_apps = vec!["code.exe".into()];

        let snap = TriggerSnapshot::from_library_with_folders(&[], &[short, long_code], None);
        // In code.exe, :git is active so :g waits for delimiter
        assert!(snap.match_str_for_exe(":g", Some("code.exe")).is_none());
        assert_eq!(
            snap.match_str_for_exe(":g ", Some("code.exe"))
                .map(|m| m.prompt.id),
            Some("p-short".into())
        );
        // In notepad.exe, :git does not apply so :g expands immediately
        assert_eq!(
            snap.match_str_for_exe(":g", Some("notepad.exe"))
                .map(|m| m.prompt.id),
            Some("p-short".into())
        );
    }

    #[test]
    fn app_filter_duplicate_trigger_conflict_rules() {
        let fallback = QuickAppFilter::default();
        let outlook = QuickAppFilter {
            include_apps: vec!["outlook.exe".into()],
            exclude_apps: Vec::new(),
        };
        let slack = QuickAppFilter {
            include_apps: vec!["slack.exe".into()],
            exclude_apps: Vec::new(),
        };
        let both = QuickAppFilter {
            include_apps: vec!["outlook.exe".into(), "slack.exe".into()],
            exclude_apps: Vec::new(),
        };

        assert!(!QuickAppFilter::conflicts_for_duplicate_trigger(
            &fallback, &outlook
        ));
        assert!(!QuickAppFilter::conflicts_for_duplicate_trigger(
            &outlook, &slack
        ));
        assert!(QuickAppFilter::conflicts_for_duplicate_trigger(
            &outlook, &both
        ));
        assert!(QuickAppFilter::conflicts_for_duplicate_trigger(
            &fallback, &fallback
        ));
    }
}
