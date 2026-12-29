//! Estado local da prévia de escopo (CPS26) no editor Melhorar.

use super::*;
use promptlens_core::scope::{
    ScopeMode, ScopeParts, apply_scope, detect_scope_mode, split_scope, strip_scope,
};

const SCOPE_PREVIEW_CACHE_CAPACITY: usize = 4;

/// Prévia aberta na tela Melhorar antes de aplicar um dos quatro modos ao rascunho.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopePreviewState {
    pub original: String,
    pub mode: ScopeMode,
    pub lang: Lang,
    pub parts: ScopeParts,
    pub preview_text: String,
    pub changed: bool,
    pub has_existing_scope: bool,
    pub is_short_continuation: bool,
    preview_cache: VecDeque<(ScopeMode, Lang, String)>,
}

impl ScopePreviewState {
    fn new(original: &str, mode: ScopeMode, lang: Lang) -> Self {
        let base = strip_scope(original);
        let has_existing_scope = base != original;
        let preview_text = apply_scope(original, mode, lang);
        let changed = preview_text != original;
        let is_short_continuation = !has_existing_scope && !changed;
        let mut preview_cache = VecDeque::with_capacity(SCOPE_PREVIEW_CACHE_CAPACITY);
        preview_cache.push_back((mode, lang, preview_text.clone()));
        Self {
            original: original.to_string(),
            mode,
            lang,
            parts: split_scope(base),
            preview_text,
            changed,
            has_existing_scope,
            is_short_continuation,
            preview_cache,
        }
    }

    fn resolve_with<F>(&mut self, mode: ScopeMode, lang: Lang, compute: F)
    where
        F: FnOnce(&str, ScopeMode, Lang) -> String,
    {
        let preview_text = if let Some(pos) = self
            .preview_cache
            .iter()
            .position(|(cached_mode, cached_lang, _)| *cached_mode == mode && *cached_lang == lang)
            && let Some(entry) = self.preview_cache.remove(pos)
        {
            let text = entry.2.clone();
            self.preview_cache.push_back(entry);
            text
        } else {
            let text = compute(&self.original, mode, lang);
            if self.preview_cache.len() >= SCOPE_PREVIEW_CACHE_CAPACITY {
                self.preview_cache.pop_front();
            }
            self.preview_cache.push_back((mode, lang, text.clone()));
            text
        };
        self.mode = mode;
        self.lang = lang;
        self.changed = preview_text != self.original;
        self.is_short_continuation = !self.has_existing_scope && !self.changed;
        self.preview_text = preview_text;
    }

    fn recompute(&mut self, mode: ScopeMode, lang: Lang) {
        self.resolve_with(mode, lang, apply_scope);
    }
}

impl AppState {
    pub(crate) fn open_scope_preview_state(&mut self, draft: &str) -> bool {
        if draft.trim().is_empty() {
            self.scope_preview = None;
            return false;
        }
        let mode = detect_scope_mode(draft).unwrap_or(ScopeMode::Essencial);
        self.scope_preview = Some(ScopePreviewState::new(draft, mode, self.lang));
        true
    }

    pub(crate) fn select_scope_mode_state(&mut self, mode: ScopeMode) -> bool {
        let lang = self.lang;
        let Some(preview) = &mut self.scope_preview else {
            return false;
        };
        if preview.mode == mode && preview.lang == lang {
            return false;
        }
        preview.recompute(mode, lang);
        true
    }

    pub fn select_scope_mode(&mut self, mode: ScopeMode, cx: &mut Context<Self>) {
        if self.select_scope_mode_state(mode) {
            cx.notify();
        }
    }

    pub(crate) fn refresh_scope_preview(&mut self) {
        let lang = self.lang;
        if let Some(preview) = &mut self.scope_preview
            && preview.lang != lang
        {
            preview.recompute(preview.mode, lang);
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
        assert_ne!(preview.preview_text, original);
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

    #[test]
    fn scope_preview_caches_mode_and_language_variants_with_bounded_lru() {
        let mut state = AppState::new();
        assert!(state.open_scope_preview_state("Fix login bug"));

        let calls = std::cell::Cell::new(0usize);
        let compute = |original: &str, mode: ScopeMode, lang: Lang| {
            calls.set(calls.get() + 1);
            apply_scope(original, mode, lang)
        };

        let preview = state.scope_preview.as_mut().expect("preview opened");
        assert_eq!(preview.preview_cache.len(), 1);

        // Initial (Essencial, PtBr) is already cached from open_scope_preview_state.
        preview.resolve_with(ScopeMode::Essencial, Lang::PtBr, compute);
        assert_eq!(calls.get(), 0);

        // Switching mode computes once; switching back to Essencial hits cache (0 calls).
        preview.resolve_with(ScopeMode::Expandido, Lang::PtBr, compute);
        assert_eq!(calls.get(), 1);
        assert!(preview.preview_text.contains("Escopo: Expandido"));

        preview.resolve_with(ScopeMode::Essencial, Lang::PtBr, compute);
        assert_eq!(calls.get(), 1);
        assert!(preview.preview_text.contains("Escopo: Essencial"));

        // Switching language misses the cache and computes fresh English output immediately.
        preview.resolve_with(ScopeMode::Essencial, Lang::En, compute);
        assert_eq!(calls.get(), 2);
        assert!(preview.preview_text.contains("Scope: Essential"));

        // Fill to capacity (4 entries): (Expandido, PtBr), (Essencial, PtBr), (Essencial, En), (Livre, PtBr).
        preview.resolve_with(ScopeMode::Livre, Lang::PtBr, compute);
        assert_eq!(calls.get(), 3);
        assert_eq!(preview.preview_cache.len(), SCOPE_PREVIEW_CACHE_CAPACITY);

        // Adding a 5th entry evicts the least-recently-used entry: (Expandido, PtBr).
        preview.resolve_with(ScopeMode::Equilibrado, Lang::En, compute);
        assert_eq!(calls.get(), 4);
        assert_eq!(preview.preview_cache.len(), SCOPE_PREVIEW_CACHE_CAPACITY);

        // Recently used entries remain cached (0 additional calls).
        preview.resolve_with(ScopeMode::Essencial, Lang::PtBr, compute);
        preview.resolve_with(ScopeMode::Essencial, Lang::En, compute);
        preview.resolve_with(ScopeMode::Livre, Lang::PtBr, compute);
        preview.resolve_with(ScopeMode::Equilibrado, Lang::En, compute);
        assert_eq!(calls.get(), 4);

        // Evicted (Expandido, PtBr) must recompute.
        preview.resolve_with(ScopeMode::Expandido, Lang::PtBr, compute);
        assert_eq!(calls.get(), 5);
        assert_eq!(preview.preview_cache.len(), SCOPE_PREVIEW_CACHE_CAPACITY);

        // Closing the Scope Preview panel drops the state and its cached entries.
        assert!(state.cancel_scope_preview_state().is_some());
        assert!(state.scope_preview.is_none());
    }
}
