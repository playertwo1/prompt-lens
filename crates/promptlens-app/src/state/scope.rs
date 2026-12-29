//! Estado local da prévia de escopo (CPS26) no editor Melhorar.

use super::*;
use promptlens_core::scope::{ScopeMode, ScopeParts, apply_scope, split_scope, strip_scope};

/// Prévia aberta na tela Melhorar antes de aplicar um dos quatro modos ao rascunho.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopePreviewState {
    pub original: String,
    pub mode: ScopeMode,
    pub parts: ScopeParts,
}

impl AppState {
    pub(crate) fn open_scope_preview_state(&mut self, draft: &str) {
        let base = strip_scope(draft);
        self.scope_preview = Some(ScopePreviewState {
            original: draft.to_string(),
            mode: ScopeMode::Essencial,
            parts: split_scope(base),
        });
    }

    pub fn toggle_scope_preview(&mut self, draft: &str, cx: &mut Context<Self>) {
        if self.scope_preview.is_some() {
            self.scope_preview = None;
        } else {
            self.open_scope_preview_state(draft);
        }
        cx.notify();
    }

    pub fn select_scope_mode(&mut self, mode: ScopeMode, cx: &mut Context<Self>) {
        if let Some(preview) = &mut self.scope_preview {
            preview.mode = mode;
            cx.notify();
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

    pub(crate) fn scope_preview_text(&self) -> Option<String> {
        let preview = self.scope_preview.as_ref()?;
        Some(apply_scope(&preview.original, preview.mode, self.lang))
    }

    pub(crate) fn apply_scope_preview_state(&mut self) -> Option<String> {
        let preview = self.scope_preview.take()?;
        let next = apply_scope(&preview.original, preview.mode, self.lang);
        if next == preview.original {
            return None;
        }
        self.push_undo(UndoEntry {
            text: preview.original,
            result: self.result.clone(),
        });
        Some(next)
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
    fn scope_preview_cancel_preserves_exact_original_and_zero_model_calls() {
        let mut state = AppState::new();
        let original = "troque a cor sem alterar o layout";
        state.open_scope_preview_state(original);

        let preview = state.scope_preview.as_ref().expect("preview opened");
        assert_eq!(preview.parts.requirements, vec!["troque a cor"]);
        assert_eq!(preview.parts.exclusions, vec!["sem alterar o layout"]);
        assert!(preview.parts.suggestions.is_empty());

        state.scope_preview.as_mut().unwrap().mode = ScopeMode::Expandido;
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
            state.open_scope_preview_state("continue");
            state.scope_preview.as_mut().unwrap().mode = mode;
            assert_eq!(state.scope_preview_text().as_deref(), Some("continue"));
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
        state.open_scope_preview_state(original);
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

        // Reaplicar sobre texto já com escopo troca o bloco e "Original" devolve o exato.
        state.open_scope_preview_state(&applied);
        state.scope_preview.as_mut().unwrap().mode = ScopeMode::Livre;
        let reapplied = state.apply_scope_preview_state().expect("reapplied");
        assert_eq!(reapplied.matches("Escopo:").count(), 1);
        assert!(reapplied.contains("Escopo: Exploração livre"));

        state.open_scope_preview_state(&reapplied);
        let restored = state.restore_scope_original_state().expect("restored");
        assert_eq!(restored, original);
        assert_eq!(state.enhance_gen, 0);
        assert!(state.result.is_none());
    }
}
