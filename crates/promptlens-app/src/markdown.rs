//! Renderização do markdown estruturado do resultado (`## Goal`, listas, `código`) com tokens do
//! tema. É um subconjunto deliberado: títulos (`H1`–`H6`), listas aninhadas, parágrafos, cercas de
//! código com rolagem horizontal e estilos inline (`**negrito**`, `*itálico*`, `` `código` ``).

use crate::theme::{Fonts, Palette, TEXT_BODY, TEXT_HEADLINE_MD, TEXT_SMALL};
use gpui::{
    AnyElement, Div, FontStyle, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, StyledText, TextRun, div, font, px,
};
use std::ops::Range;

/// Profundidade visual máxima para listas aninhadas (evita esmagar texto no Modo Flutuante).
const MAX_LIST_DEPTH: u8 = 4;
/// Recuo horizontal por nível de lista (grade de 4px do `DESIGN.md`).
const LIST_INDENT_STEP_PX: f32 = 16.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Bullet {
        depth: u8,
        text: String,
    },
    Numbered {
        depth: u8,
        marker: String,
        text: String,
    },
    Paragraph(String),
    Code(Vec<String>),
    Gap,
}

fn indent_depth(line: &str) -> u8 {
    let mut spaces: usize = 0;
    for ch in line.chars() {
        match ch {
            ' ' => spaces += 1,
            '\t' => spaces += 2,
            _ => break,
        }
    }
    (spaces / 2).min(usize::from(u8::MAX)) as u8
}

fn list_indent_px(depth: u8) -> f32 {
    f32::from(depth.min(MAX_LIST_DEPTH)) * LIST_INDENT_STEP_PX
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
        let depth = indent_depth(line);
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            if !matches!(out.last(), Some(Block::Gap) | None) {
                out.push(Block::Gap);
            }
        } else if trimmed.starts_with('#') {
            let level = trimmed
                .bytes()
                .take_while(|&b| b == b'#')
                .count()
                .clamp(1, 6) as u8;
            out.push(Block::Heading {
                level,
                text: trimmed
                    .trim_start_matches('#')
                    .trim()
                    .trim_end_matches(':')
                    .to_string(),
            });
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            out.push(Block::Bullet {
                depth,
                text: rest.to_string(),
            });
        } else if let Some((marker, rest)) = numbered(trimmed) {
            out.push(Block::Numbered {
                depth,
                marker,
                text: rest,
            });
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineStyle {
    Normal,
    Bold,
    Italic,
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSpan {
    pub range: Range<usize>,
    pub style: InlineStyle,
}

fn push_span(plain: &mut String, spans: &mut Vec<InlineSpan>, text: &str, style: InlineStyle) {
    if text.is_empty() {
        return;
    }
    let start = plain.len();
    plain.push_str(text);
    let end = plain.len();
    if let Some(last) = spans.last_mut()
        && last.style == style
    {
        last.range.end = end;
    } else {
        spans.push(InlineSpan {
            range: start..end,
            style,
        });
    }
}

fn find_closing_double_star(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(pos) = s[offset..].find("**") {
        let idx = offset + pos;
        if idx > 0
            && s[..idx]
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_whitespace())
        {
            return Some(idx);
        }
        offset = idx + 2;
    }
    None
}

fn find_closing_single_star(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'*' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                i += 2;
                continue;
            }
            if i > 0
                && s[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| !c.is_whitespace())
            {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Tokeniza `**negrito**`, `*itálico*` e `` `código` `` sem deixar delimitadores literais.
pub fn parse_inline(text: &str) -> (String, Vec<InlineSpan>) {
    let mut plain = String::with_capacity(text.len());
    let mut spans = Vec::new();
    let mut rest = text;

    while !rest.is_empty() {
        let Some(pos) = rest.find(['`', '*']) else {
            push_span(&mut plain, &mut spans, rest, InlineStyle::Normal);
            break;
        };
        if pos > 0 {
            push_span(&mut plain, &mut spans, &rest[..pos], InlineStyle::Normal);
            rest = &rest[pos..];
        }

        if let Some(after) = rest.strip_prefix('`') {
            match after.find('`') {
                Some(end) if end > 0 => {
                    push_span(&mut plain, &mut spans, &after[..end], InlineStyle::Code);
                    rest = &after[end + 1..];
                }
                _ => {
                    push_span(&mut plain, &mut spans, "`", InlineStyle::Normal);
                    rest = after;
                }
            }
        } else if let Some(after) = rest.strip_prefix("**") {
            if after.chars().next().is_some_and(|c| !c.is_whitespace())
                && let Some(end) = find_closing_double_star(after)
            {
                push_span(&mut plain, &mut spans, &after[..end], InlineStyle::Bold);
                rest = &after[end + 2..];
            } else {
                push_span(&mut plain, &mut spans, "**", InlineStyle::Normal);
                rest = after;
            }
        } else if let Some(after) = rest.strip_prefix('*') {
            if after.chars().next().is_some_and(|c| !c.is_whitespace())
                && let Some(end) = find_closing_single_star(after)
            {
                push_span(&mut plain, &mut spans, &after[..end], InlineStyle::Italic);
                rest = &after[end + 1..];
            } else {
                push_span(&mut plain, &mut spans, "*", InlineStyle::Normal);
                rest = after;
            }
        }
    }

    (plain, spans)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedInline {
    pub plain: SharedString,
    pub spans: Vec<InlineSpan>,
}

impl ParsedInline {
    pub fn parse(text: &str) -> Self {
        let (plain, spans) = parse_inline(text);
        Self {
            plain: SharedString::from(plain),
            spans,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedBlock {
    Heading {
        level: u8,
        text: SharedString,
    },
    Bullet {
        depth: u8,
        content: ParsedInline,
    },
    Numbered {
        depth: u8,
        marker: SharedString,
        content: ParsedInline,
    },
    Paragraph(ParsedInline),
    Code(Vec<SharedString>),
    Gap,
}

/// Theme-independent pre-parsed markdown blocks for cached frame rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMarkdown {
    pub blocks: Vec<ParsedBlock>,
}

impl ParsedMarkdown {
    pub fn parse(text: &str) -> Self {
        let blocks = parse(text)
            .into_iter()
            .map(|block| match block {
                Block::Heading { level, text } => ParsedBlock::Heading {
                    level,
                    text: SharedString::from(text),
                },
                Block::Bullet { depth, text } => ParsedBlock::Bullet {
                    depth,
                    content: ParsedInline::parse(&text),
                },
                Block::Numbered {
                    depth,
                    marker,
                    text,
                } => ParsedBlock::Numbered {
                    depth,
                    marker: SharedString::from(marker),
                    content: ParsedInline::parse(&text),
                },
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
        Self { blocks }
    }
}

/// Retorna `true` quando o contêiner tem overflow vertical real e ainda não chegou ao fim.
///
/// No GPUI, `max_offset().y >= 0` e rolar para baixo torna `offset().y` negativo até `-max_offset().y`.
pub fn has_vertical_scroll_more(max_offset_y: f32, offset_y: f32) -> bool {
    const EPSILON: f32 = 1.0;
    max_offset_y > EPSILON && (max_offset_y + offset_y) > EPSILON
}

fn render_inline(
    p: &Palette,
    fonts: &Fonts,
    parsed: &ParsedInline,
    size: f32,
    color: gpui::Rgba,
) -> Div {
    let base_color: Hsla = color.into();
    let runs: Vec<TextRun> = parsed
        .spans
        .iter()
        .map(|span| match span.style {
            InlineStyle::Normal => TextRun {
                len: span.range.len(),
                font: font(fonts.ui.clone()),
                color: base_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            },
            InlineStyle::Bold => {
                let mut f = font(fonts.ui.clone());
                f.weight = FontWeight::SEMIBOLD;
                TextRun {
                    len: span.range.len(),
                    font: f,
                    color: base_color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }
            }
            InlineStyle::Italic => {
                let mut f = font(fonts.ui.clone());
                f.style = FontStyle::Italic;
                TextRun {
                    len: span.range.len(),
                    font: f,
                    color: base_color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }
            }
            InlineStyle::Code => {
                let mut f = font(fonts.mono.clone());
                f.weight = FontWeight::MEDIUM;
                TextRun {
                    len: span.range.len(),
                    font: f,
                    color: p.primary().into(),
                    background_color: Some(p.hover().into()),
                    underline: None,
                    strikethrough: None,
                }
            }
        })
        .collect();
    div()
        .text_size(px(size))
        .line_height(px(size + 7.))
        .text_color(color)
        .child(StyledText::new(parsed.plain.clone()).with_runs(runs))
}

/// Desenha o markdown já parseado aplicando a paleta atual ao vivo.
pub fn render_parsed(p: &Palette, fonts: &Fonts, parsed: &ParsedMarkdown) -> AnyElement {
    let mut col = div().flex().flex_col().gap(px(4.)).w_full().min_w_0();
    for (idx, block) in parsed.blocks.iter().enumerate() {
        col = match block {
            ParsedBlock::Heading { level, text } => {
                let (size, line_h, pt) = if *level <= 2 {
                    (TEXT_HEADLINE_MD, 20., 10.)
                } else {
                    (TEXT_BODY, 18., 8.)
                };
                col.child(
                    div()
                        .pt(px(pt))
                        .text_size(px(size))
                        .line_height(px(line_h))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.primary())
                        .child(text.clone()),
                )
            }
            ParsedBlock::Bullet { depth, content } => col.child(
                div()
                    .flex()
                    .min_w_0()
                    .pl(px(list_indent_px(*depth)))
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(TEXT_BODY))
                            .line_height(px(20.))
                            .text_color(p.muted())
                            .child("•"),
                    )
                    .child(
                        render_inline(p, fonts, content, TEXT_BODY, p.text())
                            .flex_1()
                            .min_w_0(),
                    ),
            ),
            ParsedBlock::Numbered {
                depth,
                marker,
                content,
            } => col.child(
                div()
                    .flex()
                    .min_w_0()
                    .pl(px(list_indent_px(*depth)))
                    .gap(px(8.))
                    .child(
                        div()
                            .min_w(px(18.))
                            .font_family(fonts.mono.clone())
                            .text_size(px(TEXT_SMALL))
                            .line_height(px(20.))
                            .text_color(p.muted())
                            .child(marker.clone()),
                    )
                    .child(
                        render_inline(p, fonts, content, TEXT_BODY, p.text())
                            .flex_1()
                            .min_w_0(),
                    ),
            ),
            ParsedBlock::Paragraph(t) => col.child(render_inline(p, fonts, t, TEXT_BODY, p.text())),
            ParsedBlock::Code(lines) => col.child(
                div()
                    .id(("md-code", idx))
                    .w_full()
                    .min_w_0()
                    .overflow_x_scroll()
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
                    .child(
                        div().flex().flex_col().whitespace_nowrap().children(
                            lines
                                .iter()
                                .cloned()
                                .map(|l| div().whitespace_nowrap().child(l)),
                        ),
                    ),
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
        assert_eq!(
            blocks[0],
            Block::Heading {
                level: 2,
                text: "Goal".into(),
            }
        );
        assert_eq!(blocks[1], Block::Paragraph("Fix `paste` now.".into()));
        assert_eq!(blocks[2], Block::Gap);
        assert_eq!(
            blocks[3],
            Block::Heading {
                level: 2,
                text: "Requirements".into(),
            }
        );
        assert_eq!(
            blocks[4],
            Block::Numbered {
                depth: 0,
                marker: "1.".into(),
                text: "First".into(),
            }
        );
        assert_eq!(
            blocks[6],
            Block::Bullet {
                depth: 0,
                text: "bullet".into(),
            }
        );
        assert_eq!(blocks[7], Block::Code(vec!["code".into()]));
    }

    #[test]
    fn preserves_heading_levels_h1_through_h6() {
        let blocks =
            parse("# One\n## Two\n### Three\n#### Four\n##### Five\n###### Six\n####### Clamped");
        let levels: Vec<(u8, String)> = blocks
            .into_iter()
            .map(|b| match b {
                Block::Heading { level, text } => (level, text),
                other => panic!("expected Heading, got {other:?}"),
            })
            .collect();
        assert_eq!(
            levels,
            vec![
                (1, "One".into()),
                (2, "Two".into()),
                (3, "Three".into()),
                (4, "Four".into()),
                (5, "Five".into()),
                (6, "Six".into()),
                (6, "Clamped".into()),
            ]
        );
    }

    #[test]
    fn preserves_nested_list_depths_and_caps_visual_indent() {
        let blocks = parse(
            "- top\n  - child\n    - grandchild\n\t- tab child\n1. step one\n  2. sub step\n            - deep",
        );
        assert_eq!(
            blocks,
            vec![
                Block::Bullet {
                    depth: 0,
                    text: "top".into(),
                },
                Block::Bullet {
                    depth: 1,
                    text: "child".into(),
                },
                Block::Bullet {
                    depth: 2,
                    text: "grandchild".into(),
                },
                Block::Bullet {
                    depth: 1,
                    text: "tab child".into(),
                },
                Block::Numbered {
                    depth: 0,
                    marker: "1.".into(),
                    text: "step one".into(),
                },
                Block::Numbered {
                    depth: 1,
                    marker: "2.".into(),
                    text: "sub step".into(),
                },
                Block::Bullet {
                    depth: 6,
                    text: "deep".into(),
                },
            ]
        );
        assert_eq!(list_indent_px(0), 0.0);
        assert_eq!(list_indent_px(1), 16.0);
        assert_eq!(list_indent_px(2), 32.0);
        assert_eq!(list_indent_px(6), 64.0);
    }

    #[test]
    fn inline_tokenization_handles_bold_italic_code_and_edge_cases() {
        let (plain, spans) = parse_inline("use `Ctrl+V` or `Ctrl+Shift+V`");
        assert_eq!(plain, "use Ctrl+V or Ctrl+Shift+V");
        let code_slices: Vec<&str> = spans
            .iter()
            .filter(|s| s.style == InlineStyle::Code)
            .map(|s| &plain[s.range.clone()])
            .collect();
        assert_eq!(code_slices, vec!["Ctrl+V", "Ctrl+Shift+V"]);
        assert_eq!(parse_inline("lone ` tick").0, "lone ` tick");

        let (plain, spans) = parse_inline("**Goal**: use *careful* `git diff` on `*ptr`");
        assert_eq!(plain, "Goal: use careful git diff on *ptr");
        let styled: Vec<(&str, InlineStyle)> = spans
            .iter()
            .map(|s| (&plain[s.range.clone()], s.style))
            .collect();
        assert_eq!(
            styled,
            vec![
                ("Goal", InlineStyle::Bold),
                (": use ", InlineStyle::Normal),
                ("careful", InlineStyle::Italic),
                (" ", InlineStyle::Normal),
                ("git diff", InlineStyle::Code),
                (" on ", InlineStyle::Normal),
                ("*ptr", InlineStyle::Code),
            ]
        );

        // Math operators surrounded by spaces stay literal, and UTF-8 spans stay byte-accurate.
        let (math, math_spans) = parse_inline("2 * 3 * 4 e **atenção** com *ação*");
        assert_eq!(math, "2 * 3 * 4 e atenção com ação");
        let total_len: usize = math_spans.iter().map(|s| s.range.len()).sum();
        assert_eq!(total_len, math.len());
        assert_eq!(
            math_spans
                .iter()
                .map(|s| (&math[s.range.clone()], s.style))
                .collect::<Vec<_>>(),
            vec![
                ("2 * 3 * 4 e ", InlineStyle::Normal),
                ("atenção", InlineStyle::Bold),
                (" com ", InlineStyle::Normal),
                ("ação", InlineStyle::Italic),
            ]
        );

        // Unmatched delimiters stay literal.
        let (unmatched, _) = parse_inline("unmatched *star and **double");
        assert_eq!(unmatched, "unmatched *star and **double");
    }

    #[test]
    fn parsed_markdown_preserves_blocks_without_character_count_heuristic() {
        let short = "## Goal\nFix `paste` now.\n- item `one`\n1. step `two`\n```\nlet x = 1;\n```";
        let parsed = ParsedMarkdown::parse(short);
        assert_eq!(parsed.blocks.len(), 5);
        match &parsed.blocks[0] {
            ParsedBlock::Heading { level, text } => {
                assert_eq!(*level, 2);
                assert_eq!(text.as_ref(), "Goal");
            }
            other => panic!("expected Heading, got {other:?}"),
        }
        match &parsed.blocks[1] {
            ParsedBlock::Paragraph(inline) => {
                assert_eq!(inline.plain.as_ref(), "Fix paste now.");
                let code_ranges: Vec<Range<usize>> = inline
                    .spans
                    .iter()
                    .filter(|s| s.style == InlineStyle::Code)
                    .map(|s| s.range.clone())
                    .collect();
                assert_eq!(code_ranges, vec![4..9]);
            }
            other => panic!("expected Paragraph, got {other:?}"),
        }
        // Long text produces the same single-block structure without any `is_long` heuristic.
        let long_text = "a".repeat(901);
        let long_parsed = ParsedMarkdown::parse(&long_text);
        assert_eq!(long_parsed.blocks.len(), 1);
    }

    #[test]
    fn vertical_scroll_more_tracks_real_overflow_and_bottom_position() {
        // Content fits without overflow.
        assert!(!has_vertical_scroll_more(0.0, 0.0));
        // Subpixel rounding jitter does not trigger the hint.
        assert!(!has_vertical_scroll_more(0.5, 0.0));
        // Overflows at top of viewport.
        assert!(has_vertical_scroll_more(120.0, 0.0));
        // Still overflowing mid-scroll.
        assert!(has_vertical_scroll_more(120.0, -60.0));
        // Reached the bottom -> hint disappears.
        assert!(!has_vertical_scroll_more(120.0, -120.0));
        // Within 1px of bottom -> hint disappears.
        assert!(!has_vertical_scroll_more(120.0, -119.5));
    }
}
