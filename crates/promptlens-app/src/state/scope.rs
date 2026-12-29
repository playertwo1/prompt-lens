//! Estado local da prévia de escopo (CPS26) no editor Melhorar.

use super::*;
use promptlens_core::scope::{
    ScopeMode, ScopeParts, apply_scope, detect_scope_mode, split_scope, strip_scope,
};
use promptlens_core::skills::export::{DiffLine, line_diff};

/// Prévia aberta na tela Melhorar antes de aplicar um dos quatro modos ao rascunho.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopePreviewState {
    pub original: String,
    pub mode: ScopeMode,
    pub parts: ScopeParts,
    pub preview_text: String,
    pub changed: bool,
    pub diff_lines: Vec<DiffLine>,
    pub has_existing_scope: bool,
    pub is_short_continuation: bool,
}

impl ScopePreviewState {
    fn compute(original: &str, mode: ScopeMode, lang: Lang) -> (String, bool, Vec<DiffLine>, bool) {
        let has_existing_scope = strip_scope(original) != original;
        let preview_text = apply_scope(original, mode, lang);
        let changed = preview_text != original;
        let diff_lines = if changed {
            line_diff(original, &preview_text)
        } else {
            Vec::new()
        };
        let is_short_continuation = !has_existing_scope && !changed;
        (preview_text, changed, diff_lines, is_short_continuation)
    }

    fn recompute(&mut self, lang: Lang) {
        let (preview_text, changed, diff_lines, is_short_continuation) =
            Self::compute(&self.original, self.mode, lang);
        self.preview_text = preview_text;
        self.changed = changed;
        self.diff_lines = diff_lines;
        self.is_short_continuation = is_short_continuation;
    }
}

impl AppState {
    pub(crate) fn open_scope_preview_state(&mut self, draft: &str) -> bool {
        if draft.trim().is_empty() {
            self.scope_preview = None;
            return false;
        }
        let base = strip_scope(draft);
        let has_existing_scope = base != draft;
        let mode = detect_scope_mode(draft).unwrap_or(ScopeMode::Essencial);
        let (preview_text, changed, diff_lines, is_short_continuation) =
            ScopePreviewState::compute(draft, mode, self.lang);
        self.scope_preview = Some(ScopePreviewState {
            original: draft.to_string(),
            mode,
            parts: split_scope(base),
            preview_text,
            changed,
            diff_lines,
            has_existing_scope,
            is_short_continuation,
        });
        true
    }

    pub(crate) fn select_scope_mode_state(&mut self, mode: ScopeMode) -> bool {
        let lang = self.lang;
        let Some(preview) = &mut self.scope_preview else {
            return false;
        };
        if preview.mode == mode {
            return false;
        }
        preview.mode = mode;
        preview.recompute(lang);
        true
    }

    pub fn select_scope_mode(&mut self, mode: ScopeMode, cx: &mut Context<Self>) {
        if self.select_scope_mode_state(mode) {
            cx.notify();
        }
    }

    pub(crate) fn refresh_scope_preview(&mut self) {
        let lang = self.lang;
        if let Some(preview) = &mut self.scope_preview {
            preview.recompute(lang);
        }
    }

    pub(crate) fn clear_scope_preview_if_text_changed(&mut self, draft: &str) {
        if self
            .scope_preview
            .as_ref()
            .is_some_and(|p| p.original != draft)
        {
            self.scope_preview = None;
        }
    }

    #[cfg(test)]
    pub(crate) fn scope_preview_text(&self) -> Option<&str> {
        self.scope_preview
            .as_ref()
            .map(|preview| preview.preview_text.as_str())
    }

    pub(crate) fn apply_scope_preview_state(&mut self) -> Option<String> {
        let preview = self.scope_preview.take()?;
        if !preview.changed {
            return None;
        }
        self.push_undo(UndoEntry {
            text: preview.original,
            result: self.result.clone(),
        });
        Some(preview.preview_text)
    }

    /// Aplica o modo escolhido ao rascunho empilhando o texto anterior no desfazer.
    pub fn apply_scope_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.apply_scope_preview_state() {
            cx.emit(StateEvent::SetComposer(next));
        }
        cx.notify();
    }

    pub(crate) fn cancel_scope_preview_state(&mut self) -> Option<String> {
        self.scope_preview.take().map(|p| p.original)
    }

    /// Fecha a prévia mantendo o texto original exato.
    pub fn cancel_scope_preview(&mut self, cx: &mut Context<Self>) {
        let _ = self.cancel_scope_preview_state();
        cx.notify();
    }

    pub(crate) fn restore_scope_original_state(&mut self) -> Option<String> {
        let preview = self.scope_preview.take()?;
        let restored = strip_scope(&preview.original).to_string();
        if restored == preview.original {
            return None;
        }
        self.push_undo(UndoEntry {
            text: preview.original,
            result: self.result.clone(),
        });
        Some(restored)
    }

    /// Restaura o pedido sem o bloco de escopo, preservando o original exato.
    pub fn restore_scope_original(&mut self, cx: &mut Context<Self>) {
        if let Some(restored) = self.restore_scope_original_state() {
            cx.emit(StateEvent::SetComposer(restored));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_preview_rejects_empty_or_whitespace_draft() {
        let mut state = AppState::new();
        assert!(!state.open_scope_preview_state(""));
        assert!(state.scope_preview.is_none());
        assert!(!state.open_scope_preview_state("   \n\t "));
        assert!(state.scope_preview.is_none());
    }

    #[test]
    fn scope_preview_cancel_preserves_exact_original_and_zero_model_calls() {
        let mut state = AppState::new();
        let original = "troque a cor sem alterar o layout";
        assert!(state.open_scope_preview_state(original));

        let preview = state.scope_preview.as_ref().expect("preview opened");
        assert_eq!(preview.parts.requirements, vec!["troque a cor"]);
        assert_eq!(preview.parts.exclusions, vec!["sem alterar o layout"]);
        assert!(preview.parts.suggestions.is_empty());
        assert!(preview.changed);
        assert!(!preview.diff_lines.is_empty());
        assert!(!preview.has_existing_scope);

        assert!(state.select_scope_mode_state(ScopeMode::Expandido));
        assert!(!state.select_scope_mode_state(ScopeMode::Expandido));
        let preview_text = state.scope_preview_text().unwrap();
        assert!(preview_text.contains("Escopo: Expandido"));

        let cancelled = state.cancel_scope_preview_state().unwrap();
        assert_eq!(cancelled, original);
        assert!(state.scope_preview.is_none());
        assert!(state.undo.is_empty());
        assert_eq!(state.enhance_gen, 0);
        assert_eq!(state.phase, Phase::Idle);
        assert!(state.result.is_none());
    }

    #[test]
    fn scope_preview_leaves_short_continuation_unchanged_in_all_modes() {
        let mut state = AppState::new();
        for mode in ScopeMode::ALL {
            assert!(state.open_scope_preview_state("continue"));
            let _ = state.select_scope_mode_state(mode);
            let preview = state.scope_preview.as_ref().expect("preview");
            assert!(preview.is_short_continuation);
            assert!(!preview.changed);
            assert!(preview.diff_lines.is_empty());
            assert_eq!(state.scope_preview_text(), Some("continue"));
            assert_eq!(state.apply_scope_preview_state(), None);
            assert!(state.undo.is_empty());
            assert_eq!(state.enhance_gen, 0);
            assert_eq!(state.phase, Phase::Idle);
        }
    }

    #[test]
    fn scope_preview_apply_undo_reapply_and_restore_original_without_model_calls() {
        let mut state = AppState::new();
        let original = "Primeiro rode os testes. Depois corrija o erro; não publique. Se possível, atualize o README";
        assert!(state.open_scope_preview_state(original));
        let applied = state.apply_scope_preview_state().expect("applied");
        assert!(applied.starts_with(original));
        assert!(applied.contains("Escopo: Essencial"));
        assert!(
            applied.contains("- Limites do pedido, valem em qualquer escopo: \"não publique\"")
        );
        assert!(applied.contains("- Mantenha a ordem pedida."));
        assert_eq!(state.undo.len(), 1);
        assert_eq!(state.enhance_gen, 0);
        assert_eq!(state.phase, Phase::Idle);

        // Desfazer devolve o texto original exato e esvazia undo.
        let undone = state.undo_state().expect("undo entry");
        assert_eq!(undone, original);
        assert!(state.undo.is_empty());

        // Reabrir sobre texto já com escopo pré-seleciona o modo atual (no-op até trocar).
        assert!(state.open_scope_preview_state(&applied));
        let existing = state.scope_preview.as_ref().expect("reopened");
        assert_eq!(existing.mode, ScopeMode::Essencial);
        assert!(existing.has_existing_scope);
        assert!(!existing.changed);
        assert!(!existing.is_short_continuation);

        // Reaplicar trocando o modo substitui o bloco e "Original" devolve o exato.
        assert!(state.select_scope_mode_state(ScopeMode::Livre));
        let reapplied = state.apply_scope_preview_state().expect("reapplied");
        assert_eq!(reapplied.matches("Escopo:").count(), 1);
        assert!(reapplied.contains("Escopo: Exploração livre"));

        assert!(state.open_scope_preview_state(&reapplied));
        assert_eq!(state.scope_preview.as_ref().unwrap().mode, ScopeMode::Livre);
        let restored = state.restore_scope_original_state().expect("restored");
        assert_eq!(restored, original);
        assert_eq!(state.enhance_gen, 0);
        assert!(state.result.is_none());
    }

    #[test]
    fn scope_preview_refreshes_cached_output_when_language_changes() {
        let mut state = AppState::new();
        assert!(state.open_scope_preview_state("Fix login bug"));
        assert!(
            state
                .scope_preview_text()
                .unwrap()
                .contains("Escopo: Essencial")
        );
        state.lang = Lang::En;
        state.refresh_scope_preview();
        assert!(
            state
                .scope_preview_text()
                .unwrap()
                .contains("Scope: Essential")
        );
    }
}
