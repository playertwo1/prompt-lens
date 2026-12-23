use super::*;

impl PromptLens {
    /// Sincroniza `result_list` com a contagem atual de blocos do resultado concluído.
    pub fn sync_result_list(&self, block_count: usize) {
        sync_result_list_state(&self.result_list, &self.result_list_sync, block_count);
    }

    /// Indica se a lista virtualizada do resultado tem conteúdo abaixo da dobra visível.
    pub fn result_list_has_scroll_more(&self) -> bool {
        let max_y = f32::from(self.result_list.max_offset_for_scrollbar().y);
        let offset_y = f32::from(self.result_list.scroll_px_offset_for_scrollbar().y);
        markdown::has_vertical_scroll_more(max_y, offset_y)
    }

    /// Rola o popover ativo para manter a linha selecionada (`pop_sel`) visível.
    pub(crate) fn scroll_pop_to_selection(&self, pop: Pop, cx: &Context<Self>) {
        if let Some(child_ix) = crate::views::shared::pop_scroll_target(self, pop, self.pop_sel, cx)
        {
            self.pop_scroll.scroll_to_item(child_ix);
        }
    }

    /// Volta o scroll do popover ativo para o topo (ao abrir no índice 0 ou alterar filtro).
    pub(crate) fn reset_pop_scroll(&self) {
        self.pop_scroll.set_offset(Point::default());
        self.pop_scroll.scroll_to_item(0);
    }

    pub fn on_overlay_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pop) = self.pop else { return };
        let key = event.keystroke.key.as_str();
        let no_mods = !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt
            && !event.keystroke.modifiers.platform;
        if pop == Pop::Style && !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt
        {
            if key == "backspace" {
                self.style_query.pop();
                self.pop_sel = 0;
                self.reset_pop_scroll();
                cx.stop_propagation();
            } else if key == "space" {
                self.style_query.push(' ');
                self.pop_sel = 0;
                self.reset_pop_scroll();
                cx.stop_propagation();
            } else if key.chars().count() == 1 && key.chars().all(char::is_alphanumeric) {
                self.style_query.push_str(key);
                self.pop_sel = 0;
                self.reset_pop_scroll();
                cx.stop_propagation();
            }
        }
        let count = crate::views::shared::pop_len(self, pop, cx);
        if count > 0 && self.pop_sel >= count {
            self.pop_sel = 0;
            self.reset_pop_scroll();
        }
        if pop == Pop::MiniAnchor
            && count > 0
            && no_mods
            && let Some(next) = step_mini_anchor_grid(self.pop_sel, key)
        {
            self.pop_sel = next;
            self.focus_pop_container(pop, window, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        match key {
            "down" if count > 0 && no_mods => {
                self.pop_sel = (self.pop_sel + 1) % count;
                self.scroll_pop_to_selection(pop, cx);
                self.focus_pop_container(pop, window, cx);
                cx.stop_propagation();
            }
            "up" if count > 0 && no_mods => {
                self.pop_sel = (self.pop_sel + count - 1) % count;
                self.scroll_pop_to_selection(pop, cx);
                self.focus_pop_container(pop, window, cx);
                cx.stop_propagation();
            }
            "enter"
                if no_mods
                    && should_capture_popover_enter(
                        pop,
                        self.overlay_focus.is_focused(window),
                        self.inp
                            .project_filter
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                        self.inp
                            .pin_file_query
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                        self.inp
                            .quick_search
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                    ) =>
            {
                cx.stop_propagation();
                if count > 0 {
                    crate::views::shared::pop_apply_with_shift(
                        self,
                        pop,
                        self.pop_sel,
                        event.keystroke.modifiers.shift,
                        window,
                        cx,
                    );
                }
            }
            "1" | "2" | "3" | "4" | "5" if pop == Pop::Level && no_mods => {
                let index = key.parse::<usize>().unwrap_or(1) - 1;
                cx.stop_propagation();
                crate::views::shared::pop_apply(self, pop, index, window, cx);
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"
                if matches!(pop, Pop::Cli | Pop::Model) && no_mods =>
            {
                let index = key.parse::<usize>().unwrap_or(1) - 1;
                let max = match pop {
                    Pop::Cli => self.st.read(cx).clis.len(),
                    Pop::Model => self.st.read(cx).profiles.len(),
                    _ => 0,
                };
                if index < max {
                    cx.stop_propagation();
                    crate::views::shared::pop_apply(self, pop, index, window, cx);
                }
            }
            "escape" => {
                cx.stop_propagation();
                self.close_pop(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

/// Tolerância vertical em px para considerar o streaming colado ao final.
pub(super) const STREAM_FOLLOW_THRESHOLD: f32 = 16.0;

/// Reconcilia o estado de auto-follow do streaming com as métricas atuais do `ScrollHandle`.
///
/// Retorna `(novo_auto_follow, novo_offset_y_opcional)`. No GPUI, `max_offset().y >= 0` e rolar
/// para baixo torna `offset().y` negativo até `-max_offset().y`.
pub(crate) fn reconcile_stream_follow(
    auto_follow: bool,
    max_offset_y: f32,
    offset_y: f32,
    prev_offset_y: f32,
) -> (bool, Option<f32>) {
    let distance_from_bottom = max_offset_y + offset_y;
    if auto_follow {
        if offset_y > prev_offset_y + 1.0 && distance_from_bottom > STREAM_FOLLOW_THRESHOLD {
            (false, None)
        } else if max_offset_y > 0.0 && distance_from_bottom > 1.0 {
            (true, Some(-max_offset_y))
        } else {
            (true, None)
        }
    } else if max_offset_y > 1.0 && distance_from_bottom <= STREAM_FOLLOW_THRESHOLD {
        (true, None)
    } else {
        (false, None)
    }
}

pub(super) fn sync_result_list_state(
    list: &ListState,
    sync: &Cell<Option<usize>>,
    block_count: usize,
) {
    if sync.get() == Some(block_count) && list.item_count() == block_count {
        return;
    }
    list.reset(block_count);
    sync.set(Some(block_count));
}

/// Navegação 2D pelas 8 posições de `MiniAnchor::ALL` dispostas no perímetro de uma grade 3×3
/// (pulando a célula central vazia).
pub(crate) fn step_mini_anchor_grid(current: usize, key: &str) -> Option<usize> {
    // Índices em MiniAnchor::ALL:
    //   0 (↖)  1 (↑)  2 (↗)
    //   3 (←)  [ · ]  4 (→)
    //   5 (↙)  6 (↓)  7 (↘)
    let next = match (current, key) {
        (0, "right") => 1,
        (1, "right") => 2,
        (2, "right") => 0,
        (3, "right") => 4,
        (4, "right") => 3,
        (5, "right") => 6,
        (6, "right") => 7,
        (7, "right") => 5,

        (0, "left") => 2,
        (1, "left") => 0,
        (2, "left") => 1,
        (3, "left") => 4,
        (4, "left") => 3,
        (5, "left") => 7,
        (6, "left") => 5,
        (7, "left") => 6,

        (0, "down") => 3,
        (3, "down") => 5,
        (5, "down") => 0,
        (1, "down") => 6,
        (6, "down") => 1,
        (2, "down") => 4,
        (4, "down") => 7,
        (7, "down") => 2,

        (0, "up") => 5,
        (5, "up") => 3,
        (3, "up") => 0,
        (1, "up") => 6,
        (6, "up") => 1,
        (2, "up") => 7,
        (7, "up") => 4,
        (4, "up") => 2,

        _ => return None,
    };
    Some(next)
}

pub(super) fn should_notify_followup_change(previous: &mut bool, has_text: bool) -> bool {
    if *previous == has_text {
        return false;
    }
    *previous = has_text;
    true
}

#[cfg(test)]
mod tests {
    use super::step_mini_anchor_grid;

    #[test]
    fn mini_anchor_grid_navigation_moves_spatially_and_skips_center() {
        // Horizontal row wrapping and center-skipping on middle row.
        assert_eq!(step_mini_anchor_grid(0, "right"), Some(1));
        assert_eq!(step_mini_anchor_grid(1, "right"), Some(2));
        assert_eq!(step_mini_anchor_grid(2, "right"), Some(0));
        assert_eq!(step_mini_anchor_grid(3, "right"), Some(4));
        assert_eq!(step_mini_anchor_grid(4, "right"), Some(3));
        assert_eq!(step_mini_anchor_grid(5, "right"), Some(6));
        assert_eq!(step_mini_anchor_grid(6, "right"), Some(7));
        assert_eq!(step_mini_anchor_grid(7, "right"), Some(5));

        assert_eq!(step_mini_anchor_grid(0, "left"), Some(2));
        assert_eq!(step_mini_anchor_grid(1, "left"), Some(0));
        assert_eq!(step_mini_anchor_grid(3, "left"), Some(4));
        assert_eq!(step_mini_anchor_grid(4, "left"), Some(3));
        assert_eq!(step_mini_anchor_grid(5, "left"), Some(7));

        // Vertical column wrapping and center-skipping on middle column.
        assert_eq!(step_mini_anchor_grid(0, "down"), Some(3));
        assert_eq!(step_mini_anchor_grid(3, "down"), Some(5));
        assert_eq!(step_mini_anchor_grid(5, "down"), Some(0));
        assert_eq!(step_mini_anchor_grid(1, "down"), Some(6));
        assert_eq!(step_mini_anchor_grid(6, "down"), Some(1));
        assert_eq!(step_mini_anchor_grid(2, "down"), Some(4));
        assert_eq!(step_mini_anchor_grid(4, "down"), Some(7));
        assert_eq!(step_mini_anchor_grid(7, "down"), Some(2));

        assert_eq!(step_mini_anchor_grid(0, "up"), Some(5));
        assert_eq!(step_mini_anchor_grid(1, "up"), Some(6));
        assert_eq!(step_mini_anchor_grid(6, "up"), Some(1));
        assert_eq!(step_mini_anchor_grid(2, "up"), Some(7));

        // Non-arrow keys or out-of-range indices are ignored.
        assert_eq!(step_mini_anchor_grid(0, "enter"), None);
        assert_eq!(step_mini_anchor_grid(8, "right"), None);
    }
}
