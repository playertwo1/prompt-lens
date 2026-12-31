//! Ícones vetoriais (Lucide, licença ISC em `assets/icons/LICENSE`) no lugar de caracteres Unicode.
//!
//! As telas continuam escrevendo o símbolo (`"✓"`, `"⧉ Copiar"`, `"Trocar ▾"`). Aqui ele vira um SVG
//! com o mesmo traço em qualquer fonte, na cor do texto ao redor, e deixa de ser lido em voz alta.

use crate::widgets::spoken;
use gpui::{
    AnyElement, App, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px, svg,
};

/// Lado do ícone em relação ao tamanho do texto vizinho.
const SCALE: f32 = 1.2;

macro_rules! lucide {
    ($name:literal) => {
        Some(include_bytes!(concat!("../assets/icons/", $name, ".svg")).as_slice())
    };
}

fn data(symbol: char) -> Option<&'static [u8]> {
    match symbol {
        '◎' => lucide!("aperture"),
        '▼' | '↓' => lucide!("arrow-down"),
        '↙' => lucide!("arrow-down-left"),
        '↘' => lucide!("arrow-down-right"),
        '←' => lucide!("arrow-left"),
        '⇄' => lucide!("arrow-left-right"),
        '→' => lucide!("arrow-right"),
        '▲' | '↑' => lucide!("arrow-up"),
        '⇅' => lucide!("arrow-up-down"),
        '↖' => lucide!("arrow-up-left"),
        '↗' => lucide!("arrow-up-right"),
        '⊘' => lucide!("ban"),
        '◈' => lucide!("bot"),
        '✓' => lucide!("check"),
        '▾' => lucide!("chevron-down"),
        '›' | '▸' | '❯' => lucide!("chevron-right"),
        '▴' => lucide!("chevron-up"),
        '○' => lucide!("circle"),
        '◌' => lucide!("circle-dashed"),
        '◉' => lucide!("circle-dot"),
        '◷' => lucide!("clock"),
        '◫' => lucide!("columns-2"),
        '◑' => lucide!("contrast"),
        '⧉' => lucide!("copy"),
        '↳' => lucide!("corner-down-right"),
        '▥' => lucide!("cpu"),
        '👁' => lucide!("eye"),
        '▤' => lucide!("file-text"),
        '⚑' => lucide!("flag"),
        '▣' => lucide!("folder"),
        '▽' => lucide!("funnel"),
        '⑂' => lucide!("git-branch"),
        'ⓘ' => lucide!("info"),
        '≋' => lucide!("layers"),
        '▦' => lucide!("layout-grid"),
        '☰' => lucide!("list-checks"),
        '◔' | '◐' => lucide!("loader-circle"),
        '🔒' => lucide!("lock"),
        '⤢' => lucide!("maximize-2"),
        '⤡' => lucide!("minimize-2"),
        '−' => lucide!("minus"),
        '❖' => lucide!("network"),
        '⎘' => lucide!("paperclip"),
        '✎' => lucide!("pencil"),
        '◱' => lucide!("picture-in-picture-2"),
        '+' => lucide!("plus"),
        '↻' => lucide!("refresh-cw"),
        '↺' => lucide!("rotate-ccw"),
        '⌕' => lucide!("search"),
        '⚙' | '⛭' => lucide!("settings"),
        '⛨' => lucide!("shield-check"),
        '✧' => lucide!("sparkle"),
        '✦' => lucide!("sparkles"),
        '☐' => lucide!("square"),
        '☑' => lucide!("square-check"),
        '★' => lucide!("star"),
        '⌨' => lucide!("terminal"),
        '⚠' => lucide!("triangle-alert"),
        '↶' => lucide!("undo-2"),
        '⚇' => lucide!("users"),
        '✕' => lucide!("x"),
        '⚡' => lucide!("zap"),
        _ => None,
    }
}

/// Ícone na cor e na escala do texto em volta.
#[derive(IntoElement)]
struct Icon(&'static [u8]);

impl RenderOnce for Icon {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size()).as_f32();
        svg()
            .data(self.0)
            .size(px((size * SCALE).round()))
            .flex_none()
            .text_color(style.color)
    }
}

/// Parte `text` em ícone inicial, texto e ícone final. O ícone só conta quando está sozinho ou
/// separado do texto por espaço, para `↑↓ Navegar` continuar sendo texto.
fn split(text: &str) -> (Option<&'static [u8]>, &str, Option<&'static [u8]>) {
    let mut rest = text;
    let mut chars = rest.chars();
    let lead = chars.next().and_then(data).filter(|_| {
        let tail = chars.as_str();
        tail.is_empty() || tail.starts_with(char::is_whitespace)
    });
    if lead.is_some() {
        rest = chars.as_str().trim_start();
    }
    let mut chars = rest.chars();
    let trail = chars
        .next_back()
        .filter(|c| matches!(c, '▾' | '▴'))
        .and_then(data)
        .filter(|_| chars.as_str().ends_with(char::is_whitespace));
    if trail.is_some() {
        rest = chars.as_str().trim_end();
    }
    (lead, rest, trail)
}

/// Símbolo isolado: vira ícone quando existe um; caso contrário continua texto.
pub fn mark(symbol: impl Into<SharedString>) -> AnyElement {
    let symbol = symbol.into();
    match split(&symbol) {
        (Some(icon), "", None) => Icon(icon).into_any_element(),
        _ => symbol.into_any_element(),
    }
}

/// Rótulo com ícone antes (`⧉ Copiar`) e/ou seta depois (`Trocar modelo ▾`).
pub fn labeled(text: impl Into<SharedString>) -> AnyElement {
    let text = text.into();
    let (lead, rest, trail) = split(&text);
    if lead.is_none() && trail.is_none() {
        return spoken(text).into_any_element();
    }
    if rest.is_empty() {
        return mark(text);
    }
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .children(lead.map(Icon))
        .child(div().min_w_0().child(spoken(rest.to_string())))
        .children(trail.map(Icon))
        .into_any_element()
}

/// Como [`labeled`], para texto em mono: um símbolo antes de código ou caminho faz parte do conteúdo.
pub fn mono_text(text: impl Into<SharedString>) -> AnyElement {
    let text = text.into();
    match split(&text) {
        (Some(_), rest, _) if !rest.is_empty() => spoken(text).into_any_element(),
        _ => labeled(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_leading_and_trailing_symbols_from_the_label() {
        let (lead, text, trail) = split("⌨ Disparar CLI  ▾");
        assert!(lead.is_some() && trail.is_some());
        assert_eq!(text, "Disparar CLI");

        let (lead, text, trail) = split("✓");
        assert!(lead.is_some() && trail.is_none());
        assert_eq!(text, "");
    }

    #[test]
    fn keeps_plain_text_and_joined_symbols_untouched() {
        for text in ["Melhorar", "↑↓ Navegar", "+5", "Esclarecer → Planejar", ""] {
            let (lead, rest, trail) = split(text);
            assert!(lead.is_none() && trail.is_none(), "{text}");
            assert_eq!(rest, text);
        }
    }

    #[test]
    fn every_navigation_and_swarm_symbol_has_an_icon() {
        for tab in crate::state::Tab::NAV {
            let symbol = tab.glyph().chars().next().expect("símbolo da área");
            assert!(data(symbol).is_some(), "{symbol}");
        }
    }
}
