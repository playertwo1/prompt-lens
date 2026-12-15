use super::types::*;
use super::*;
use crate::state::Phase;
use gpui::{App, Context, Window};

impl PromptLens {
    // ---------------------------------------------------------------------------------------
    // Composer e ações
    // ---------------------------------------------------------------------------------------

    pub fn composer_text(&self, cx: &App) -> String {
        self.inp.composer.read(cx).value().to_string()
    }

    pub fn composer_lines(&self, cx: &App) -> usize {
        self.inp.composer.read(cx).value().split('\n').count()
    }

    pub(super) fn current_floating_height(&self, cx: &App) -> f32 {
        floating_height(self.st.read(cx), self.composer_lines(cx))
    }

    pub fn set_composer(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.inp
            .composer
            .update(cx, |input, cx| input.set_value(text.clone(), window, cx));
        self.st.update(cx, |s, cx| s.refresh_context(text, cx));
    }

    /// Texto capturado da seleção da janela anterior: substitui o composer e descarta o
    /// resultado de uma sessão restaurada, para que ele não esconda nem seja colado no lugar do
    /// texto novo.
    pub fn set_captured_selection(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_draft = false;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, _| {
            s.result = None;
            s.phase = Phase::Idle;
            s.mini_review_pending = false;
            s.captured_selection = (!text.is_empty()).then(|| text.to_string());
        });
        self.set_composer(text, window, cx);
        if !self.mini_hovered {
            self.reconcile_mini_collapse(window, cx);
        }
    }

    /// Volta do cartão de resultado do Modo Flutuante para o composer preservando `result` e `undo`.
    pub fn return_to_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.comparing = false;
        self.compare_previous = false;
        if self.composer_text(cx).trim().is_empty()
            && let Some(original) = self
                .st
                .read(cx)
                .result
                .as_ref()
                .map(|r| r.original.clone())
                .filter(|text| !text.trim().is_empty())
        {
            self.set_composer(&original, window, cx);
        }
        self.st.update(cx, |s, cx| {
            if s.return_to_input_state() {
                cx.notify();
            }
        });
        self.focus_composer(window, cx);
        cx.notify();
    }

    pub fn enhance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer_text(cx);
        let unconfigured = {
            let s = self.st.read(cx);
            s.loaded && s.primary_model_line(s.lang).is_none()
        };
        if unconfigured {
            self.pop = None;
            self.st.update(cx, |s, cx| {
                s.mini_review_pending = false;
                let msg = s.l().t("ui.setup_required_notice").to_string();
                s.notify_user(msg, cx);
            });
            self.open_provider_setup(window, cx);
            return;
        }
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.enhance(text, cx);
        });
    }

    pub fn enhance_with_profile(&mut self, profile_id: String, cx: &mut Context<Self>) {
        let composer = self.composer_text(cx);
        let text = if !composer.trim().is_empty() {
            composer
        } else {
            self.st
                .read(cx)
                .visible_result()
                .map(|r| r.original.clone())
                .unwrap_or(composer)
        };
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.enhance_with_profile(text, profile_id, cx);
        });
    }

    pub fn copy_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.copy_text(message, cx);
    }

    pub fn dismiss_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, cx| s.dismiss_error(cx));
        self.refocus(window, cx);
        self.reconcile_mini_collapse(window, cx);
    }

    pub fn regenerate(&mut self, cx: &mut Context<Self>) {
        let original = self
            .st
            .read(cx)
            .visible_result()
            .map(|r| r.original.clone());
        let text = original.unwrap_or_else(|| self.composer_text(cx));
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            // `enhance` empilha o resultado atual no desfazer: regenerar também pode ser desfeito.
            s.enhance(text, cx);
        });
    }

    pub fn refine(&mut self, cx: &mut Context<Self>) {
        let instruction = self.inp.followup.read(cx).value().to_string();
        if instruction.trim().is_empty() {
            return;
        }
        // Comita edições do rascunho antes de enviar o refinamento para o modelo partir do texto editado.
        self.commit_draft(cx);
        self.pop = None;
        self.comparing = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.refine(instruction, cx);
        });
    }

    /// Continua uma resposta truncada com o rascunho preservado na pilha de desfazer.
    pub fn continue_truncated(&mut self, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.continue_truncated(cx);
        });
    }

    /// Texto que será entregue: o rascunho em edição, o resultado visível ou, sem resultado, o composer.
    pub fn delivery_text(&self, cx: &App) -> String {
        let state = self.st.read(cx);
        let draft = self.inp.draft.read(cx).value();
        let composer = self.inp.composer.read(cx).value();
        let result = state.visible_result().map(|r| r.text.as_str());
        let editing_draft = is_draft_editing_active(self.editing_draft, state.mode, state.tab);
        let text = resolve_delivery_source(editing_draft, &draft, result, &composer);
        state.expand_for_delivery(text, cx)
    }

    /// `true` quando há texto não vazio pronto para entrega (sem ler a área de transferência).
    pub fn has_delivery_text(&self, cx: &App) -> bool {
        let state = self.st.read(cx);
        let draft = self.inp.draft.read(cx).value();
        let composer = self.inp.composer.read(cx).value();
        let result = state.visible_result().map(|r| r.text.as_str());
        let editing_draft = is_draft_editing_active(self.editing_draft, state.mode, state.tab);
        !resolve_delivery_source(editing_draft, &draft, result, &composer)
            .trim()
            .is_empty()
    }

    /// Mostra nos campos de texto das Configurações os valores salvos.
    pub fn fill_settings_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (terminal, editor, sync, template, timeout) = {
            let s = self.st.read(cx);
            (
                s.prefs.external_terminal.clone(),
                s.prefs.editor.clone(),
                s.settings.sync_file_path.clone().unwrap_or_default(),
                s.prefs.cli_template.clone(),
                s.settings.timeout_seconds.to_string(),
            )
        };
        for (input, value) in [
            (&self.inp.terminal, terminal),
            (&self.inp.editor, editor),
            (&self.inp.sync_path, sync),
            (&self.inp.cli_template, template),
            (&self.inp.timeout_secs, timeout),
        ] {
            input.update(cx, |i, cx| i.set_value(value, window, cx));
        }
    }
}
