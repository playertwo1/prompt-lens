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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedInline {
    pub plain: SharedString,
    pub code_ranges: Vec<Range<usize>>,
}

impl ParsedInline {
    pub fn parse(text: &str) -> Self {
        let (plain, code_ranges) = inline_code(text);
        Self {
            plain: SharedString::from(plain),
            code_ranges,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedBlock {
    Heading(SharedString),
    Bullet(ParsedInline),
    Numbered(SharedString, ParsedInline),
    Paragraph(ParsedInline),
    Code(Vec<SharedString>),
    Gap,
}

/// Theme-independent pre-parsed markdown blocks for cached frame rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMarkdown {
    pub blocks: Vec<ParsedBlock>,
    pub is_long: bool,
}

impl ParsedMarkdown {
    pub fn parse(text: &str) -> Self {
        let blocks = parse(text)
            .into_iter()
            .map(|block| match block {
                Block::Heading(h) => ParsedBlock::Heading(SharedString::from(h)),
                Block::Bullet(t) => ParsedBlock::Bullet(ParsedInline::parse(&t)),
                Block::Numbered(n, t) => {
                    ParsedBlock::Numbered(SharedString::from(n), ParsedInline::parse(&t))
                }
                Block::Paragraph(t) => ParsedBlock::Paragraph(ParsedInline::parse(&t)),
                Block::Code(lines) => ParsedBlock::Code(
                    lines
                        .into_iter()
                        .map(|l| SharedString::from(if l.is_empty() { " ".to_string() } else { l }))
                        .collect(),
                ),
                Block::Gap => ParsedBlock::Gap,
            })
            .collect();
        Self {
            blocks,
            is_long: text.chars().count() > 900,
        }
    }
}

fn render_inline(p: &Palette, parsed: &ParsedInline, size: f32, color: gpui::Rgba) -> Div {
    let highlights: Vec<(Range<usize>, HighlightStyle)> = parsed
        .code_ranges
        .iter()
        .cloned()
        .map(|r| {
            (
                r,
                HighlightStyle {
                    color: Some(p.primary_text().into()),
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
        .child(StyledText::new(parsed.plain.clone()).with_highlights(highlights))
}

/// Desenha o markdown já parseado aplicando a paleta atual ao vivo.
pub fn render_parsed(p: &Palette, fonts: &Fonts, parsed: &ParsedMarkdown) -> AnyElement {
    let mut col = div().flex().flex_col().gap(px(4.)).w_full();
    for block in &parsed.blocks {
        col = match block {
            ParsedBlock::Heading(h) => col.child(
                div()
                    .pt(px(8.))
                    .text_size(px(TEXT_SMALL))
                    .line_height(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.primary_text())
                    .child(h.clone()),
            ),
            ParsedBlock::Bullet(t) => col.child(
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
                    .child(render_inline(p, t, TEXT_BODY, p.text()).flex_1().min_w_0()),
            ),
            ParsedBlock::Numbered(n, t) => col.child(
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
                            .child(n.clone()),
                    )
                    .child(render_inline(p, t, TEXT_BODY, p.text()).flex_1().min_w_0()),
            ),
            ParsedBlock::Paragraph(t) => col.child(render_inline(p, t, TEXT_BODY, p.text())),
            ParsedBlock::Code(lines) => col.child(
                div()
                    .w_full()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(p.border_subtle())
                    .bg(p.surface())
                    .font_family(fonts.mono.clone())
                    .text_size(px(TEXT_SMALL))
                    .line_height(px(18.))
                    .text_color(p.text())
                    .children(lines.iter().cloned().map(|l| div().child(l))),
            ),
            ParsedBlock::Gap => col.child(div().h(px(4.))),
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

    #[test]
    fn parsed_markdown_preserves_blocks_inline_code_and_long_flag() {
        let short = "## Goal\nFix `paste` now.\n- item `one`\n1. step `two`\n```\nlet x = 1;\n```";
        let parsed = ParsedMarkdown::parse(short);
        assert!(!parsed.is_long);
        assert_eq!(parsed.blocks.len(), 5);
        match &parsed.blocks[1] {
            ParsedBlock::Paragraph(inline) => {
                assert_eq!(inline.plain.as_ref(), "Fix paste now.");
                assert_eq!(inline.code_ranges, vec![4..9]);
            }
            other => panic!("expected Paragraph, got {other:?}"),
        }
        let long_text = "a".repeat(901);
        assert!(ParsedMarkdown::parse(&long_text).is_long);
        assert!(!ParsedMarkdown::parse(&"a".repeat(900)).is_long);
    }
}
