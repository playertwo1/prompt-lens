//! Geometria pura do Modo Mini (sem Win32, testável em qualquer SO).
//!
//! Coordenadas em pixels físicos da área de trabalho útil (`SPI_GETWORKAREA`): a barra de tarefas
//! já fica de fora, então um canto calculado aqui nunca fica escondido atrás dela.

/// Retângulo `x, y, largura, altura` em pixels físicos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }
}

/// Os quatro cantos da área de trabalho onde a janela Mini se encaixa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Posição de uma janela `width × height` encaixada num canto da área de trabalho, com `margin`
/// pixels de folga até a borda (`0` = colada no canto).
pub fn corner_rect(work: Rect, corner: Corner, width: i32, height: i32, margin: i32) -> Rect {
    let left = work.x + margin;
    let right = work.right() - width - margin;
    let top = work.y + margin;
    let bottom = work.bottom() - height - margin;
    let (x, y) = match corner {
        Corner::TopLeft => (left, top),
        Corner::TopRight => (right, top),
        Corner::BottomLeft => (left, bottom),
        Corner::BottomRight => (right, bottom),
    };
    Rect::new(x, y, width, height)
}

/// Janela `width × height` centrada na área de trabalho (nunca com a origem fora dela).
pub fn centered_rect(work: Rect, width: i32, height: i32) -> Rect {
    let x = work.x + ((work.width - width) / 2).max(0);
    let y = work.y + ((work.height - height) / 2).max(0);
    Rect::new(x, y, width, height)
}

/// Janela `width × height` centrada e limitada à área de trabalho útil `work`, garantindo que
/// nenhuma borda fique cortada fora do monitor ativo (inclusive em telas menores ou com DPI alto).
pub fn centered_rect_clamped(work: Rect, width: i32, height: i32) -> Rect {
    let clamped_w = width.clamp(0, work.width.max(0));
    let clamped_h = height.clamp(0, work.height.max(0));
    centered_rect(work, clamped_w, clamped_h)
}

/// Plano puro de reposicionamento ao centralizar uma janela não-Mini.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CenterWindowPlan {
    /// `true` quando a janela estava maximizada e precisa ser restaurada antes de posicionar.
    pub restore_before_position: bool,
    /// Retângulo final centralizado e contido em `work`.
    pub rect: Rect,
}

/// Calcula se a janela precisa sair do estado maximizado antes de aplicar o retângulo centralizado
/// dentro da área de trabalho do monitor ativo.
pub fn plan_unmaximized_center(
    work: Rect,
    width: i32,
    height: i32,
    is_maximized: bool,
) -> CenterWindowPlan {
    CenterWindowPlan {
        restore_before_position: is_maximized,
        rect: centered_rect_clamped(work, width, height),
    }
}

/// DPI padrão do Windows (100% de escala).
pub const STANDARD_DPI: u32 = 96;

/// Converte um DPI do Windows (`GetDpiForMonitor` / `GetDpiForWindow`) em fator de escala lógico.
/// Valores `0` caem em `1.0` (96 DPI).
pub fn scale_factor_from_dpi(dpi: u32) -> f32 {
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / STANDARD_DPI as f32
    }
}

/// Converte dimensões lógicas (DIPs) para pixels físicos usando o DPI do monitor de destino.
pub fn logical_to_physical_size(width_logical: f32, height_logical: f32, dpi: u32) -> (i32, i32) {
    let scale = scale_factor_from_dpi(dpi);
    let w = if width_logical.is_finite() && width_logical > 0.0 {
        (width_logical * scale).round().max(1.0) as i32
    } else {
        0
    };
    let h = if height_logical.is_finite() && height_logical > 0.0 {
        (height_logical * scale).round().max(1.0) as i32
    } else {
        0
    };
    (w, h)
}

/// Resolve o monitor ativo seguindo a ordem de prioridade:
/// 1. janela anterior capturada (`MonitorFromWindow`),
/// 2. posição atual do cursor (`MonitorFromPoint` com `GetCursorPos`),
/// 3. janela do próprio PromptLens (`MonitorFromWindow`).
///
/// Devolve `None` quando nenhum candidato resolve um monitor (o chamador cai em `SPI_GETWORKAREA`).
pub fn resolve_active_monitor<M>(
    previous_window: Option<isize>,
    cursor_point: Option<(i32, i32)>,
    app_window: Option<isize>,
    mut monitor_from_window: impl FnMut(isize) -> Option<M>,
    mut monitor_from_point: impl FnMut((i32, i32)) -> Option<M>,
) -> Option<M> {
    if let Some(hwnd) = previous_window.filter(|&h| h != 0)
        && let Some(monitor) = monitor_from_window(hwnd)
    {
        return Some(monitor);
    }
    if let Some(point) = cursor_point
        && let Some(monitor) = monitor_from_point(point)
    {
        return Some(monitor);
    }
    if let Some(hwnd) = app_window.filter(|&h| h != 0)
        && let Some(monitor) = monitor_from_window(hwnd)
    {
        return Some(monitor);
    }
    None
}

/// `true` se o ponto `(px, py)` está dentro do retângulo (borda esquerda/superior incluídas,
/// direita/inferior excluídas, como em `RECT` do Win32).
pub fn point_in_rect(px: i32, py: i32, rect: Rect) -> bool {
    px >= rect.x && px < rect.right() && py >= rect.y && py < rect.bottom()
}

/// Margem padrão (em pixels lógicos) aplicada ao clamar popovers dentro da viewport.
pub const OVERLAY_MARGIN: f32 = 10.0;

/// Margem padrão (em pixels lógicos) aplicada ao clamar modais dentro da viewport.
pub const MODAL_MARGIN: f32 = 16.0;

/// Âncora desejada de um popover em coordenadas lógicas relativas às bordas da janela.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayAnchor {
    pub left: Option<f32>,
    pub top: Option<f32>,
    pub right: Option<f32>,
    pub bottom: Option<f32>,
}

/// Borda vertical à qual o popover fica ancorado após o clamping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VerticalEdge {
    Top(f32),
    Bottom(f32),
}

/// Posição e dimensões máximas (em pixels lógicos) de um popover já clamado na viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayPlacement {
    pub left: f32,
    pub vertical: VerticalEdge,
    pub width: f32,
    pub max_height: f32,
}

/// Clama posição, largura e altura máxima de um popover dentro de `viewport_w × viewport_h`
/// respeitando uma margem uniforme `margin` em todas as bordas.
pub fn clamp_overlay(
    viewport_w: f32,
    viewport_h: f32,
    pref_w: f32,
    pref_max_h: f32,
    anchor: OverlayAnchor,
    margin: f32,
) -> OverlayPlacement {
    let margin = if margin.is_finite() {
        margin.max(0.0)
    } else {
        0.0
    };
    let vw = if viewport_w.is_finite() {
        viewport_w.max(0.0)
    } else {
        0.0
    };
    let vh = if viewport_h.is_finite() {
        viewport_h.max(0.0)
    } else {
        0.0
    };

    let avail_w = (vw - 2.0 * margin).max(0.0);
    let avail_h = (vh - 2.0 * margin).max(0.0);
    let width = pref_w.max(0.0).min(avail_w);
    let max_height = pref_max_h.max(0.0).min(avail_h);

    let desired_left = if let Some(l) = anchor.left {
        l
    } else if let Some(r) = anchor.right {
        vw - r - width
    } else {
        margin
    };
    let max_left = (vw - margin - width).max(margin);
    let left = desired_left.clamp(margin, max_left);

    let max_vertical = (vh - margin - max_height).max(margin);
    let vertical = if anchor.top.is_none() {
        if let Some(b) = anchor.bottom {
            VerticalEdge::Bottom(b.clamp(margin, max_vertical))
        } else {
            VerticalEdge::Top(margin)
        }
    } else {
        let desired_top = anchor.top.unwrap_or(margin);
        VerticalEdge::Top(desired_top.clamp(margin, max_vertical))
    };

    OverlayPlacement {
        left,
        vertical,
        width,
        max_height,
    }
}

/// Clama largura e altura máxima de um modal centralizado à viewport menos `margin` em cada borda.
pub fn clamp_modal_size(
    viewport_w: f32,
    viewport_h: f32,
    pref_w: f32,
    pref_max_h: f32,
    margin: f32,
) -> (f32, f32) {
    let margin = if margin.is_finite() {
        margin.max(0.0)
    } else {
        0.0
    };
    let vw = if viewport_w.is_finite() {
        viewport_w.max(0.0)
    } else {
        0.0
    };
    let vh = if viewport_h.is_finite() {
        viewport_h.max(0.0)
    } else {
        0.0
    };
    let width = pref_w.max(0.0).min((vw - 2.0 * margin).max(0.0));
    let max_height = pref_max_h.max(0.0).min((vh - 2.0 * margin).max(0.0));
    (width, max_height)
}

/// Largura fluida limitada para a lista do Histórico ao lado da sidebar fixa.
pub fn history_list_width(viewport_w: f32, sidebar_w: f32) -> f32 {
    let vw = if viewport_w.is_finite() {
        viewport_w.max(0.0)
    } else {
        0.0
    };
    let content_w = (vw - sidebar_w - 48.0).max(0.0);
    let max_half = content_w * 0.5;
    (content_w * 0.42).clamp(240.0, 420.0).min(max_half)
}

/// Número de colunas da grade de opções da aba Melhorar (`2` em janelas estreitas, `4` em largas).
pub fn improve_option_cols(viewport_w: f32) -> u16 {
    if viewport_w < 1180.0 { 2 } else { 4 }
}

/// Largura responsiva de cada card no modo grade de Quick Prompts.
///
/// Calcula quantas colunas cabem com largura mínima `min_card_w` e espaçamento `gap`,
/// distribuindo a largura disponível (`viewport_w - sidebar_w - horizontal_padding`) em colunas
/// iguais arredondadas para baixo para evitar quebra acidental por fração de pixel.
pub fn quick_card_width(
    viewport_w: f32,
    sidebar_w: f32,
    horizontal_padding: f32,
    gap: f32,
    min_card_w: f32,
) -> f32 {
    let vw = if viewport_w.is_finite() {
        viewport_w.max(0.0)
    } else {
        0.0
    };
    let sidebar = if sidebar_w.is_finite() {
        sidebar_w.max(0.0)
    } else {
        0.0
    };
    let padding = if horizontal_padding.is_finite() {
        horizontal_padding.max(0.0)
    } else {
        0.0
    };
    let gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
    let min_w = if min_card_w.is_finite() {
        min_card_w.max(1.0)
    } else {
        1.0
    };
    let avail = (vw - sidebar - padding).max(0.0);
    if avail <= 0.0 {
        return 0.0;
    }
    let cols = ((avail + gap) / (min_w + gap)).floor().max(1.0);
    ((avail - gap * (cols - 1.0)) / cols).floor().max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Área de trabalho de 1920×1040 (barra de tarefas de 40 px embaixo).
    const WORK: Rect = Rect::new(0, 0, 1920, 1040);

    #[test]
    fn expanded_window_sits_in_each_corner() {
        let (w, h) = (608, 512);
        assert_eq!(
            corner_rect(WORK, Corner::TopLeft, w, h, 0),
            Rect::new(0, 0, 608, 512)
        );
        assert_eq!(
            corner_rect(WORK, Corner::TopRight, w, h, 0),
            Rect::new(1312, 0, 608, 512)
        );
        assert_eq!(
            corner_rect(WORK, Corner::BottomLeft, w, h, 0),
            Rect::new(0, 528, 608, 512)
        );
        assert_eq!(
            corner_rect(WORK, Corner::BottomRight, w, h, 0),
            Rect::new(1312, 528, 608, 512)
        );
    }

    #[test]
    fn margin_moves_the_window_inwards() {
        assert_eq!(
            corner_rect(WORK, Corner::BottomRight, 100, 50, 12),
            Rect::new(1808, 978, 100, 50)
        );
        assert_eq!(
            corner_rect(WORK, Corner::TopLeft, 100, 50, 12),
            Rect::new(12, 12, 100, 50)
        );
    }

    #[test]
    fn collapsed_peek_tab_sits_in_each_corner() {
        let (w, h) = (88, 72);
        assert_eq!(
            corner_rect(WORK, Corner::TopLeft, w, h, 0),
            Rect::new(0, 0, 88, 72)
        );
        assert_eq!(
            corner_rect(WORK, Corner::TopRight, w, h, 0),
            Rect::new(1832, 0, 88, 72)
        );
        assert_eq!(
            corner_rect(WORK, Corner::BottomLeft, w, h, 0),
            Rect::new(0, 968, 88, 72)
        );
        assert_eq!(
            corner_rect(WORK, Corner::BottomRight, w, h, 0),
            Rect::new(1832, 968, 88, 72)
        );
    }

    #[test]
    fn work_area_with_offset_origin_is_respected() {
        // Monitor secundário à esquerda do principal: x negativo.
        let work = Rect::new(-1920, 0, 1920, 1040);
        assert_eq!(
            corner_rect(work, Corner::BottomRight, 10, 10, 0),
            Rect::new(-10, 1030, 10, 10)
        );
        assert_eq!(
            corner_rect(work, Corner::TopLeft, 10, 10, 0),
            Rect::new(-1920, 0, 10, 10)
        );
    }

    #[test]
    fn centered_rect_centers_and_never_starts_outside_the_work_area() {
        assert_eq!(centered_rect(WORK, 760, 460), Rect::new(580, 290, 760, 460));
        assert_eq!(centered_rect(WORK, 2400, 1200), Rect::new(0, 0, 2400, 1200));
    }

    #[test]
    fn centered_rect_clamped_keeps_all_edges_inside_active_monitor_work_area() {
        // Fits comfortably on primary monitor -> centered identically.
        let floating = centered_rect_clamped(WORK, 760, 460);
        assert_eq!(floating, Rect::new(580, 290, 760, 460));
        assert!(floating.x >= WORK.x && floating.right() <= WORK.right());
        assert!(floating.y >= WORK.y && floating.bottom() <= WORK.bottom());

        // Oversized Workbench on a compact laptop display -> clamped so no edge clips.
        let small = Rect::new(0, 0, 1366, 728);
        let workbench = centered_rect_clamped(small, 1280, 820);
        assert_eq!(workbench, Rect::new(43, 0, 1280, 728));
        assert!(workbench.x >= small.x && workbench.right() <= small.right());
        assert!(workbench.y >= small.y && workbench.bottom() <= small.bottom());

        // Oversized on both axes on a negative-offset secondary monitor -> fits inside work area.
        let secondary = Rect::new(-1600, -900, 1200, 700);
        let clamped = centered_rect_clamped(secondary, 1440, 900);
        assert_eq!(clamped, Rect::new(-1600, -900, 1200, 700));
        assert!(clamped.x >= secondary.x && clamped.right() <= secondary.right());
        assert!(clamped.y >= secondary.y && clamped.bottom() <= secondary.bottom());
    }

    #[test]
    fn plan_unmaximized_center_restores_maximized_window_and_centers_on_active_monitor() {
        let secondary = Rect::new(1920, 0, 2560, 1400);
        let from_maximized = plan_unmaximized_center(secondary, 760, 460, true);
        assert!(from_maximized.restore_before_position);
        assert_eq!(from_maximized.rect, Rect::new(2820, 470, 760, 460));
        assert!(from_maximized.rect.x >= secondary.x);
        assert!(from_maximized.rect.right() <= secondary.right());
        assert!(from_maximized.rect.y >= secondary.y);
        assert!(from_maximized.rect.bottom() <= secondary.bottom());

        let from_normal = plan_unmaximized_center(WORK, 1280, 820, false);
        assert!(!from_normal.restore_before_position);
        assert_eq!(from_normal.rect, Rect::new(320, 110, 1280, 820));
    }

    #[test]
    fn centered_and_corner_rects_handle_negative_secondary_monitor_coordinates() {
        // Secondary monitor positioned left and above the primary display with its own taskbar.
        let left_above = Rect::new(-2560, -1440, 2560, 1400);
        assert_eq!(
            centered_rect(left_above, 760, 460),
            Rect::new(-1660, -970, 760, 460)
        );
        assert_eq!(
            corner_rect(left_above, Corner::BottomRight, 608, 512, 0),
            Rect::new(-608, -552, 608, 512)
        );
        assert_eq!(
            corner_rect(left_above, Corner::TopLeft, 608, 512, 12),
            Rect::new(-2548, -1428, 608, 512)
        );
    }

    #[test]
    fn monitor_fallback_order_tries_previous_then_cursor_then_app_then_none() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let resolved = resolve_active_monitor(
            Some(101),
            Some((10, 20)),
            Some(202),
            |hwnd| {
                calls.borrow_mut().push(("win", hwnd));
                (hwnd == 101).then_some("prev-mon")
            },
            |_| {
                calls.borrow_mut().push(("pt", 0));
                Some("cursor-mon")
            },
        );
        assert_eq!(resolved, Some("prev-mon"));
        assert_eq!(*calls.borrow(), vec![("win", 101)]);

        // Previous window invalid -> falls back to cursor.
        let calls = RefCell::new(Vec::new());
        let resolved = resolve_active_monitor(
            Some(101),
            Some((-500, 300)),
            Some(202),
            |hwnd| {
                calls.borrow_mut().push(("win", hwnd));
                (hwnd == 202).then_some("app-mon")
            },
            |pt| {
                calls.borrow_mut().push(("pt", pt.0 as isize));
                Some("cursor-mon")
            },
        );
        assert_eq!(resolved, Some("cursor-mon"));
        assert_eq!(*calls.borrow(), vec![("win", 101), ("pt", -500)]);

        // Previous missing and cursor unavailable -> falls back to PromptLens window.
        let calls = RefCell::new(Vec::new());
        let resolved = resolve_active_monitor(
            Some(0),
            None,
            Some(202),
            |hwnd| {
                calls.borrow_mut().push(("win", hwnd));
                (hwnd == 202).then_some("app-mon")
            },
            |_| {
                calls.borrow_mut().push(("pt", 0));
                Some("cursor-mon")
            },
        );
        assert_eq!(resolved, Some("app-mon"));
        assert_eq!(*calls.borrow(), vec![("win", 202)]);

        // All candidates fail -> returns None so caller falls back to SPI_GETWORKAREA.
        let resolved = resolve_active_monitor::<&str>(None, Some((0, 0)), None, |_| None, |_| None);
        assert_eq!(resolved, None);
    }

    #[test]
    fn mixed_dpi_physical_size_scales_accurately() {
        assert_eq!(logical_to_physical_size(760.0, 460.0, 96), (760, 460));
        assert_eq!(logical_to_physical_size(760.0, 460.0, 120), (950, 575));
        assert_eq!(logical_to_physical_size(760.0, 460.0, 144), (1140, 690));
        assert_eq!(logical_to_physical_size(760.0, 460.0, 192), (1520, 920));
        // Zero DPI falls back to 96 DPI (1.0x).
        assert_eq!(logical_to_physical_size(760.0, 460.0, 0), (760, 460));
    }

    #[test]
    fn point_in_rect_includes_left_top_and_excludes_right_bottom() {
        let rect = Rect::new(10, 20, 30, 40);
        assert!(point_in_rect(10, 20, rect));
        assert!(point_in_rect(39, 59, rect));
        assert!(!point_in_rect(40, 59, rect));
        assert!(!point_in_rect(39, 60, rect));
        assert!(!point_in_rect(9, 20, rect));
        assert!(!point_in_rect(10, 19, rect));
    }

    #[test]
    fn mini_popovers_fit_inside_380x320_viewport() {
        let anchor = OverlayAnchor {
            left: Some(10.0),
            top: Some(44.0),
            right: None,
            bottom: None,
        };
        for (pref_w, pref_h) in [
            (380.0, 258.0),
            (440.0, 258.0),
            (320.0, 258.0),
            (300.0, 258.0),
        ] {
            let p = clamp_overlay(380.0, 320.0, pref_w, pref_h, anchor, OVERLAY_MARGIN);
            assert!(p.left >= OVERLAY_MARGIN);
            assert!(p.left + p.width <= 380.0 - OVERLAY_MARGIN);
            assert_eq!(p.vertical, VerticalEdge::Top(44.0));
            assert!(44.0 + p.max_height <= 320.0 - OVERLAY_MARGIN);
        }
    }

    #[test]
    fn workbench_history_popovers_stay_inside_900x600_viewport() {
        let model_anchor = OverlayAnchor {
            left: Some(720.0),
            top: Some(120.0),
            right: None,
            bottom: None,
        };
        let p = clamp_overlay(900.0, 600.0, 300.0, 340.0, model_anchor, OVERLAY_MARGIN);
        assert_eq!(p.left, 590.0);
        assert_eq!(p.width, 300.0);
        assert!(p.left + p.width <= 900.0 - OVERLAY_MARGIN);
        assert_eq!(p.vertical, VerticalEdge::Top(120.0));
        assert!(120.0 + p.max_height <= 600.0 - OVERLAY_MARGIN);

        let project_anchor = OverlayAnchor {
            left: Some(560.0),
            top: Some(120.0),
            right: None,
            bottom: None,
        };
        let p2 = clamp_overlay(900.0, 600.0, 300.0, 340.0, project_anchor, OVERLAY_MARGIN);
        assert_eq!(p2.left, 560.0);
        assert!(p2.left + p2.width <= 900.0 - OVERLAY_MARGIN);

        // Popover positioned near the bottom shifts upward to stay within bottom margin.
        let low_anchor = OverlayAnchor {
            left: Some(240.0),
            top: Some(360.0),
            right: None,
            bottom: None,
        };
        let p3 = clamp_overlay(900.0, 600.0, 300.0, 340.0, low_anchor, OVERLAY_MARGIN);
        assert_eq!(p3.vertical, VerticalEdge::Top(250.0));
        assert!(250.0 + p3.max_height <= 600.0 - OVERLAY_MARGIN);
    }

    #[test]
    fn bottom_and_right_anchored_popovers_clamp_without_clipping() {
        let cli_floating = OverlayAnchor {
            left: None,
            top: None,
            right: Some(14.0),
            bottom: Some(58.0),
        };
        let p = clamp_overlay(760.0, 460.0, 320.0, 320.0, cli_floating, OVERLAY_MARGIN);
        assert_eq!(p.left, 760.0 - 14.0 - 320.0);
        assert_eq!(p.vertical, VerticalEdge::Bottom(58.0));
        assert_eq!(p.max_height, 320.0);

        // Compact height shifts bottom-anchored popover down so its top stays inside the viewport.
        let p_short = clamp_overlay(400.0, 300.0, 320.0, 320.0, cli_floating, OVERLAY_MARGIN);
        assert_eq!(p_short.max_height, 280.0);
        assert_eq!(p_short.vertical, VerticalEdge::Bottom(OVERLAY_MARGIN));
    }

    #[test]
    fn modal_size_clamps_to_viewport_with_margins() {
        assert_eq!(
            clamp_modal_size(1280.0, 820.0, 540.0, 700.0, MODAL_MARGIN),
            (540.0, 700.0)
        );
        assert_eq!(
            clamp_modal_size(900.0, 600.0, 540.0, 700.0, MODAL_MARGIN),
            (540.0, 568.0)
        );
        assert_eq!(
            clamp_modal_size(480.0, 400.0, 540.0, 700.0, MODAL_MARGIN),
            (448.0, 368.0)
        );
    }

    #[test]
    fn history_list_width_shrinks_gracefully_and_caps_at_420() {
        assert_eq!(history_list_width(1280.0, 200.0), 420.0);
        let narrow = history_list_width(900.0, 200.0);
        assert!((240.0..=300.0).contains(&narrow), "narrow={narrow}");
        // Detail pane retains generous width at 900px (652 - narrow - 16).
        let detail = (900.0 - 200.0 - 48.0) - narrow - 16.0;
        assert!(detail >= 340.0, "detail={detail}");
    }

    #[test]
    fn improve_option_cols_switches_between_two_and_four() {
        assert_eq!(improve_option_cols(900.0), 2);
        assert_eq!(improve_option_cols(920.0), 2);
        assert_eq!(improve_option_cols(1179.0), 2);
        assert_eq!(improve_option_cols(1180.0), 4);
        assert_eq!(improve_option_cols(1280.0), 4);
    }

    #[test]
    fn modal_size_clamps_across_workbench_floating_and_mini() {
        // Workbench minimum (840x600): single-line & multiline quick forms fit within margins;
        // provider modal (540x700) clamps vertically to 600 - 32 = 568.
        assert_eq!(
            clamp_modal_size(840.0, 600.0, 380.0, 560.0, MODAL_MARGIN),
            (380.0, 560.0)
        );
        assert_eq!(
            clamp_modal_size(840.0, 600.0, 440.0, 560.0, MODAL_MARGIN),
            (440.0, 560.0)
        );
        assert_eq!(
            clamp_modal_size(840.0, 600.0, 540.0, 700.0, MODAL_MARGIN),
            (540.0, 568.0)
        );

        // Floating (760x460): quick forms keep preferred width and clamp height to 460 - 32 = 428.
        assert_eq!(
            clamp_modal_size(760.0, 460.0, 380.0, 560.0, MODAL_MARGIN),
            (380.0, 428.0)
        );
        assert_eq!(
            clamp_modal_size(760.0, 460.0, 440.0, 560.0, MODAL_MARGIN),
            (440.0, 428.0)
        );

        // Mini (380x320): both width and height clamp inside 16px margins (348x288).
        for (pref_w, pref_h) in [(380.0, 560.0), (440.0, 560.0), (540.0, 700.0)] {
            let (w, h) = clamp_modal_size(380.0, 320.0, pref_w, pref_h, MODAL_MARGIN);
            assert_eq!((w, h), (348.0, 288.0));
            assert!(w <= 380.0 - 2.0 * MODAL_MARGIN);
            assert!(h <= 320.0 - 2.0 * MODAL_MARGIN);
        }
    }

    #[test]
    fn quick_card_width_adapts_across_workbench_floating_and_mini() {
        // Workbench minimum (840px, 200px sidebar, 48px horizontal padding => 592px): 2 columns.
        let wb_min = quick_card_width(840.0, 200.0, 48.0, 10.0, 260.0);
        assert_eq!(wb_min, 291.0);
        assert!(2.0 * wb_min + 10.0 <= 840.0 - 200.0 - 48.0);

        // Workbench default (1280px => 1032px): 3 columns.
        let wb_default = quick_card_width(1280.0, 200.0, 48.0, 10.0, 260.0);
        assert_eq!(wb_default, 337.0);
        assert!(3.0 * wb_default + 20.0 <= 1280.0 - 200.0 - 48.0);

        // Floating (760px, no sidebar, 48px horizontal padding => 712px): 2 columns.
        let floating = quick_card_width(760.0, 0.0, 48.0, 10.0, 260.0);
        assert_eq!(floating, 351.0);
        assert!(2.0 * floating + 10.0 <= 760.0 - 48.0);

        // Mini (380px, no sidebar, 48px horizontal padding => 332px): 1 column.
        let mini = quick_card_width(380.0, 0.0, 48.0, 10.0, 260.0);
        assert_eq!(mini, 332.0);
        assert!(mini <= 380.0 - 48.0);

        // Degenerate / non-finite widths never produce negative or NaN values.
        assert_eq!(quick_card_width(100.0, 200.0, 48.0, 10.0, 260.0), 0.0);
        assert_eq!(quick_card_width(f32::NAN, 200.0, 48.0, 10.0, 260.0), 0.0);
    }
}
