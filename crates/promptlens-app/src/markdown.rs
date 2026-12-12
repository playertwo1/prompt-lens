//! Renderização do markdown estruturado do resultado (`## Goal`, listas, `código`) com tokens do
//! tema. É um subconjunto deliberado: títulos, listas, parágrafos, cercas de código e `inline`.

use crate::theme::{Fonts, Palette, TEXT_BODY, TEXT_SMALL};
use gpui::{
    AnyElement, Div, FontWeight, HighlightStyle, IntoElement, ParentElement, SharedString, Styled,
    StyledText, div, px,
};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading(String),
    Bullet(String),
    Numbered(String, String),
    Paragraph(String),
    Code(Vec<String>),
    Gap,
}

/// Lê o texto linha a linha (sem alocar uma árvore): suficiente para o formato dos prompts.
pub fn parse(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut code: Option<Vec<String>> = None;
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.trim_start().starts_with("```") {
            match code.take() {
                Some(lines) => out.push(Block::Code(lines)),
                None => code = Some(Vec::new()),
            }
            continue;
        }
        if let Some(lines) = &mut code {
            lines.push(line.to_string());
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            if !matches!(out.last(), Some(Block::Gap) | None) {
                out.push(Block::Gap);
            }
        } else if trimmed.starts_with('#') {
            out.push(Block::Heading(
                trimmed
                    .trim_start_matches('#')
                    .trim()
                    .trim_end_matches(':')
                    .to_string(),
            ));
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            out.push(Block::Bullet(rest.to_string()));
        } else if let Some((num, rest)) = numbered(trimmed) {
            out.push(Block::Numbered(num, rest));
        } else {
            out.push(Block::Paragraph(trimmed.to_string()));
        }
    }
    if let Some(lines) = code {
        out.push(Block::Code(lines));
    }
    while matches!(out.last(), Some(Block::Gap)) {
        out.pop();
    }
    out
}

fn numbered(line: &str) -> Option<(String, String)> {
    let digits: String = line.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() || digits.len() > 3 {
        return None;
    }
    let rest = line[digits.len()..]
        .strip_prefix(". ")
        .or_else(|| line[digits.len()..].strip_prefix(") "))?;
    Some((format!("{digits}."), rest.to_string()))
}

/// Separa `código` entre crases: devolve o texto sem as crases e os intervalos do código.
pub fn inline_code(text: &str) -> (String, Vec<Range<usize>>) {
    let mut plain = String::new();
    let mut ranges = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        match after.find('`') {
            Some(end) if end > 0 => {
                plain.push_str(&rest[..start]);
                let from = plain.len();
                plain.push_str(&after[..end]);
                ranges.push(from..plain.len());
                rest = &after[end + 1..];
            }
            _ => {
                plain.push_str(&rest[..=start]);
                rest = after;
            }
        }
    }
    plain.push_str(rest);
    (plain, ranges)
}

fn inline(p: &Palette, text: &str, size: f32, color: gpui::Rgba) -> Div {
    let (plain, ranges) = inline_code(text);
    let highlights: Vec<(Range<usize>, HighlightStyle)> = ranges
        .into_iter()
        .map(|r| {
            (
                r,
                HighlightStyle {
                    color: Some(p.primary().into()),
                    background_color: Some(p.hover().into()),
                    font_weight: Some(FontWeight::MEDIUM),
                    ..Default::default()
                },
            )
        })
        .collect();
    div()
        .text_size(px(size))
        .line_height(px(size + 7.))
        .text_color(color)
        .child(StyledText::new(SharedString::from(plain)).with_highlights(highlights))
}

/// Desenha o markdown como uma coluna de blocos.
pub fn render(p: &Palette, fonts: &Fonts, text: &str) -> AnyElement {
    let mut col = div().flex().flex_col().gap(px(4.)).w_full();
    for block in parse(text) {
        col = match block {
            Block::Heading(h) => col.child(
                div()
                    .pt(px(8.))
                    .text_size(px(TEXT_SMALL))
                    .line_height(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.primary())
                    .child(h),
            ),
            Block::Bullet(t) => col.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TEXT_BODY))
                            .line_height(px(20.))
                            .text_color(p.muted())
                            .child("•"),
                    )
                    .child(inline(p, &t, TEXT_BODY, p.text()).flex_1().min_w_0()),
            ),
            Block::Numbered(n, t) => col.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .min_w(px(18.))
                            .font_family(fonts.mono.clone())
                            .text_size(px(TEXT_SMALL))
                            .line_height(px(20.))
                            .text_color(p.muted())
                            .child(n),
                    )
                    .child(inline(p, &t, TEXT_BODY, p.text()).flex_1().min_w_0()),
            ),
            Block::Paragraph(t) => col.child(inline(p, &t, TEXT_BODY, p.text())),
            Block::Code(lines) => col.child(
                div()
                    .w_full()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(p.border())
                    .bg(p.surface())
                    .font_family(fonts.mono.clone())
                    .text_size(px(TEXT_SMALL))
                    .line_height(px(18.))
                    .text_color(p.text())
                    .children(
                        lines
                            .into_iter()
                            .map(|l| div().child(if l.is_empty() { " ".to_string() } else { l })),
                    ),
            ),
            Block::Gap => col.child(div().h(px(4.))),
        };
    }
    col.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_stitch_result_structure() {
        let blocks = parse(
            "## Goal\nFix `paste` now.\n\n## Requirements\n1. First\n2. Second\n- bullet\n```\ncode\n```",
        );
        assert_eq!(blocks[0], Block::Heading("Goal".into()));
        assert_eq!(blocks[1], Block::Paragraph("Fix `paste` now.".into()));
        assert_eq!(blocks[2], Block::Gap);
        assert_eq!(blocks[3], Block::Heading("Requirements".into()));
        assert_eq!(blocks[4], Block::Numbered("1.".into(), "First".into()));
        assert_eq!(blocks[6], Block::Bullet("bullet".into()));
        assert_eq!(blocks[7], Block::Code(vec!["code".into()]));
    }

    #[test]
    fn inline_code_ranges_skip_the_backticks() {
        let (plain, ranges) = inline_code("use `Ctrl+V` or `Ctrl+Shift+V`");
        assert_eq!(plain, "use Ctrl+V or Ctrl+Shift+V");
        assert_eq!(&plain[ranges[0].clone()], "Ctrl+V");
        assert_eq!(&plain[ranges[1].clone()], "Ctrl+Shift+V");
        assert_eq!(inline_code("lone ` tick").0, "lone ` tick");
    }
}
