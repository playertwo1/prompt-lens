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

/// `true` se o ponto `(px, py)` está dentro do retângulo (borda esquerda/superior incluídas,
/// direita/inferior excluídas, como em `RECT` do Win32).
pub fn point_in_rect(px: i32, py: i32, rect: Rect) -> bool {
    px >= rect.x && px < rect.right() && py >= rect.y && py < rect.bottom()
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
    fn point_in_rect_includes_left_top_and_excludes_right_bottom() {
        let rect = Rect::new(10, 20, 30, 40);
        assert!(point_in_rect(10, 20, rect));
        assert!(point_in_rect(39, 59, rect));
        assert!(!point_in_rect(40, 59, rect));
        assert!(!point_in_rect(39, 60, rect));
        assert!(!point_in_rect(9, 20, rect));
        assert!(!point_in_rect(10, 19, rect));
    }
}
