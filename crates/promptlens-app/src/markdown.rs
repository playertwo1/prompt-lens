//! Renderização do markdown estruturado do resultado (`## Goal`, listas, `código`) com tokens do
//! tema. É um subconjunto deliberado: títulos (`H1`–`H6`), listas aninhadas, parágrafos, cercas de
//! código com rolagem horizontal e estilos inline (`**negrito**`, `*itálico*`, `` `código` ``).

use crate::theme::{Fonts, Palette, TEXT_BODY, TEXT_HEADLINE_MD, TEXT_SMALL};
use crate::widgets::{spoken, spoken_id};
use gpui::{
    AnyElement, Div, FontStyle, FontWeight, Hsla, InteractiveElement, InteractiveText, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledText, TextRun, div,
    font, px,
};
use std::ops::Range;
use std::rc::Rc;

/// Profundidade visual máxima para listas aninhadas (evita esmagar texto no Modo Flutuante).
const MAX_LIST_DEPTH: u8 = 4;
/// Recuo horizontal por nível de lista (grade de 4px do `DESIGN.md`).
const LIST_INDENT_STEP_PX: f32 = 16.0;

#[cfg(test)]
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
#[cfg(test)]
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

#[cfg(test)]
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

fn parse_non_fence_line(line: &str) -> ParsedBlock {
    let depth = indent_depth(line);
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        let level = trimmed
            .bytes()
            .take_while(|&b| b == b'#')
            .count()
            .clamp(1, 6) as u8;
        ParsedBlock::Heading {
            level,
            text: SharedString::from(
                trimmed
                    .trim_start_matches('#')
                    .trim()
                    .trim_end_matches(':')
                    .to_string(),
            ),
        }
    } else if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("• "))
    {
        ParsedBlock::Bullet {
            depth,
            content: ParsedInline::parse(rest),
        }
    } else if let Some((marker, rest)) = numbered(trimmed) {
        ParsedBlock::Numbered {
            depth,
            marker: SharedString::from(marker),
            content: ParsedInline::parse(&rest),
        }
    } else {
        ParsedBlock::Paragraph(ParsedInline::parse(trimmed))
    }
}

fn code_line_shared(line: &str) -> SharedString {
    if line.is_empty() {
        SharedString::from(" ")
    } else {
        SharedString::from(line.to_string())
    }
}

#[derive(Debug, Default)]
struct IncrementalState {
    source: String,
    committed_bytes: usize,
    in_code_fence: bool,
    pending_gap: bool,
    tail_block_count: usize,
    tail_code_line: bool,
    #[cfg(test)]
    parsed_lines_count: usize,
}

impl IncrementalState {
    fn reset(&mut self, text: &str) {
        self.source.clear();
        self.source.push_str(text);
        self.committed_bytes = 0;
        self.in_code_fence = false;
        self.pending_gap = false;
        self.tail_block_count = 0;
        self.tail_code_line = false;
    }

    fn pop_tail(&mut self, blocks: &mut Vec<ParsedBlock>) {
        if self.tail_code_line {
            if let Some(ParsedBlock::Code(lines)) = blocks.last_mut() {
                lines.pop();
            }
            self.tail_code_line = false;
        }
        if self.tail_block_count > 0 {
            let new_len = blocks.len().saturating_sub(self.tail_block_count);
            blocks.truncate(new_len);
            self.tail_block_count = 0;
        }
    }

    fn parse_from_committed(&mut self, blocks: &mut Vec<ParsedBlock>) {
        let mut cursor = self.committed_bytes;
        while let Some(rel_nl) = self.source[cursor..].find('\n') {
            let raw = &self.source[cursor..cursor + rel_nl];
            let line = raw.trim_end();
            #[cfg(test)]
            {
                self.parsed_lines_count += 1;
            }
            if line.trim_start().starts_with("```") {
                if self.in_code_fence {
                    self.in_code_fence = false;
                } else {
                    if self.pending_gap {
                        blocks.push(ParsedBlock::Gap);
                        self.pending_gap = false;
                    }
                    blocks.push(ParsedBlock::Code(Vec::new()));
                    self.in_code_fence = true;
                }
            } else if self.in_code_fence {
                if let Some(ParsedBlock::Code(lines)) = blocks.last_mut() {
                    lines.push(code_line_shared(line));
                }
            } else if line.trim_start().is_empty() {
                if !blocks.is_empty() {
                    self.pending_gap = true;
                }
            } else {
                if self.pending_gap {
                    blocks.push(ParsedBlock::Gap);
                    self.pending_gap = false;
                }
                blocks.push(parse_non_fence_line(line));
            }
            cursor += rel_nl + 1;
        }
        self.committed_bytes = cursor;

        let tail = &self.source[self.committed_bytes..];
        if tail.is_empty() {
            return;
        }
        let line = tail.trim_end();
        #[cfg(test)]
        {
            self.parsed_lines_count += 1;
        }
        if line.trim_start().starts_with("```") {
            if !self.in_code_fence {
                let before = blocks.len();
                if self.pending_gap {
                    blocks.push(ParsedBlock::Gap);
                }
                blocks.push(ParsedBlock::Code(Vec::new()));
                self.tail_block_count = blocks.len() - before;
            }
        } else if self.in_code_fence {
            if let Some(ParsedBlock::Code(lines)) = blocks.last_mut() {
                lines.push(code_line_shared(line));
                self.tail_code_line = true;
            }
        } else if !line.trim_start().is_empty() {
            let before = blocks.len();
            if self.pending_gap {
                blocks.push(ParsedBlock::Gap);
            }
            blocks.push(parse_non_fence_line(line));
            self.tail_block_count = blocks.len() - before;
        }
    }
}

/// Incremental Markdown parser that reuses committed blocks across streaming appends.
#[derive(Debug)]
pub struct IncrementalMarkdown {
    state: IncrementalState,
    parsed: Rc<ParsedMarkdown>,
}

impl Default for IncrementalMarkdown {
    fn default() -> Self {
        Self::new()
    }
}

impl IncrementalMarkdown {
    pub fn new() -> Self {
        Self {
            state: IncrementalState::default(),
            parsed: Rc::new(ParsedMarkdown { blocks: Vec::new() }),
        }
    }

    /// Updates cached blocks for `text`, parsing only the appended suffix when `text` extends the
    /// previous input and updating `ParsedMarkdown` in place when `Rc` is uniquely owned.
    pub fn update(&mut self, text: &str) -> Rc<ParsedMarkdown> {
        if self.state.source == text {
            return self.parsed.clone();
        }

        if let Some(suffix) = text.strip_prefix(self.state.source.as_str()) {
            let parsed = Rc::make_mut(&mut self.parsed);
            self.state.pop_tail(&mut parsed.blocks);
            self.state.source.push_str(suffix);
            self.state.parse_from_committed(&mut parsed.blocks);
        } else {
            self.state.reset(text);
            if let Some(parsed) = Rc::get_mut(&mut self.parsed) {
                parsed.blocks.clear();
            } else {
                self.parsed = Rc::new(ParsedMarkdown { blocks: Vec::new() });
            }
            let parsed = Rc::make_mut(&mut self.parsed);
            self.state.parse_from_committed(&mut parsed.blocks);
        }

        self.parsed.clone()
    }

    #[cfg(test)]
    pub fn parsed_lines_count(&self) -> usize {
        self.state.parsed_lines_count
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
        .child(InteractiveText::new(
            spoken_id(&parsed.plain),
            StyledText::new(parsed.plain.clone()).with_runs(runs),
        ))
}

/// Desenha um único bloco de markdown já parseado aplicando a paleta atual ao vivo.
pub fn render_block(p: &Palette, fonts: &Fonts, idx: usize, block: &ParsedBlock) -> AnyElement {
    match block {
        ParsedBlock::Heading { level, text } => {
            let (size, line_h, pt) = if *level <= 2 {
                (TEXT_HEADLINE_MD, 20., 10.)
            } else {
                (TEXT_BODY, 18., 8.)
            };
            div()
                .pt(px(pt))
                .text_size(px(size))
                .line_height(px(line_h))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.primary())
                .child(spoken(text.clone()))
                .into_any_element()
        }
        ParsedBlock::Bullet { depth, content } => div()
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
            )
            .into_any_element(),
        ParsedBlock::Numbered {
            depth,
            marker,
            content,
        } => div()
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
                    .child(spoken(marker.clone())),
            )
            .child(
                render_inline(p, fonts, content, TEXT_BODY, p.text())
                    .flex_1()
                    .min_w_0(),
            )
            .into_any_element(),
        ParsedBlock::Paragraph(t) => {
            render_inline(p, fonts, t, TEXT_BODY, p.text()).into_any_element()
        }
        ParsedBlock::Code(lines) => div()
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
                        .map(|l| div().whitespace_nowrap().child(spoken(l))),
                ),
            )
            .into_any_element(),
        ParsedBlock::Gap => div().h(px(4.)).into_any_element(),
    }
}

/// Desenha o markdown já parseado aplicando a paleta atual ao vivo.
pub fn render_parsed(p: &Palette, fonts: &Fonts, parsed: &ParsedMarkdown) -> AnyElement {
    let mut col = div().flex().flex_col().gap(px(4.)).w_full().min_w_0();
    for (idx, block) in parsed.blocks.iter().enumerate() {
        col = col.child(render_block(p, fonts, idx, block));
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

    fn realistic_sample_markdown() -> &'static str {
        concat!(
            "\n\n## Goal:\n",
            "Refactor **streaming** parser with *zero* regressions and `O(delta)` updates.\n\n",
            "### Requirements\n",
            "- Handle **bold**, *italic*, and `inline code` in paragraphs.\n",
            "  - Nested bullet with UTF-8: atenção e ação.\n",
            "\t* Tab-indented bullet.\n",
            "1. Keep `ParsedMarkdown::parse` output identical.\n",
            "  2) Support split CRLF and code fences.\n\n",
            "```rust\n",
            "fn stream_step(buf: &mut String, delta: &str) {\n",
            "\n",
            "    buf.push_str(delta);\n",
            "}\n",
            "```\n\n",
            "Trailing paragraph after fence.\n\n",
            "```\n",
            "unclosed fence line 1\n",
            "unclosed fence line 2"
        )
    }

    #[test]
    fn incremental_matches_full_parse_on_single_char_chunks() {
        let doc = realistic_sample_markdown();
        let mut inc = IncrementalMarkdown::new();
        let mut acc = String::new();
        for ch in doc.chars() {
            acc.push(ch);
            let got = inc.update(&acc);
            let expected = ParsedMarkdown::parse(&acc);
            assert_eq!(
                *got,
                expected,
                "mismatch after single-char prefix len={}",
                acc.len()
            );
        }
        // Exact match fast path returns identical result without reparsing.
        let before_lines = inc.parsed_lines_count();
        let cached = inc.update(&acc);
        assert_eq!(*cached, ParsedMarkdown::parse(&acc));
        assert_eq!(inc.parsed_lines_count(), before_lines);
    }

    #[test]
    fn incremental_matches_full_parse_on_mid_delimiter_and_crlf_chunks() {
        let chunks = [
            "\r\n## ",
            "Title:\r",
            "\nIntro **bo",
            "ld** and *it",
            "alic* and `co",
            "de`\r\n\r",
            "\n``",
            "`rust\r\n",
            "let x = 1;\r",
            "\n   \r\n",
            "let y = 2;\n``",
            "`",
            "\r\n\r\n",
            "- item 1\r\n  - sub",
            " item\r\n\r\n",
            "   ",
        ];
        let mut inc = IncrementalMarkdown::new();
        let mut acc = String::new();
        for (i, chunk) in chunks.iter().enumerate() {
            acc.push_str(chunk);
            let got = inc.update(&acc);
            let expected = ParsedMarkdown::parse(&acc);
            assert_eq!(*got, expected, "mismatch at chunk {i} ({chunk:?})");
        }
    }

    #[test]
    fn incremental_matches_full_parse_on_multiline_chunks_and_resets() {
        let doc = realistic_sample_markdown();
        let mut inc = IncrementalMarkdown::new();
        let mut acc = String::new();
        let bytes = doc.as_bytes();
        let mut pos = 0;
        while pos < bytes.len() {
            let mut end = (pos + 47).min(bytes.len());
            while end < bytes.len() && !doc.is_char_boundary(end) {
                end += 1;
            }
            acc.push_str(&doc[pos..end]);
            let got = inc.update(&acc);
            assert_eq!(*got, ParsedMarkdown::parse(&acc));
            pos = end;
        }

        // Holding an Rc clone forces safe copy-on-write without mutating the snapshot.
        let snapshot = inc.update(&acc);
        let snapshot_expected = ParsedMarkdown::parse(&acc);
        let extended = format!("{acc}\nnew line");
        let after_ext = inc.update(&extended);
        assert_eq!(*snapshot, snapshot_expected);
        assert_eq!(*after_ext, ParsedMarkdown::parse(&extended));
        drop(snapshot);
        drop(after_ext);

        // StreamEvent::Reset (empty) and non-prefix replacement fall back to full parse.
        assert_eq!(*inc.update(""), ParsedMarkdown::parse(""));
        let other = "# Fresh\n- a\n- b";
        assert_eq!(*inc.update(other), ParsedMarkdown::parse(other));
    }

    fn build_40kb_streaming_doc() -> String {
        let section = concat!(
            "## Section Heading\n",
            "This paragraph contains **bold text**, *italic emphasis*, and `inline_code()` tokens.\n",
            "- First bullet point with `cargo test --locked` verification.\n",
            "  - Nested detail explaining the incremental state machine.\n",
            "1. Step one for deterministic streaming.\n",
            "2. Step two for virtualized GPUI rendering.\n\n",
            "```rust\n",
            "fn process_chunk(acc: &mut String, chunk: &str) {\n",
            "    acc.push_str(chunk);\n",
            "}\n",
            "```\n\n",
        );
        let mut doc = String::with_capacity(42 * 1024);
        while doc.len() < 40 * 1024 {
            doc.push_str(section);
        }
        doc
    }

    fn split_into_n_chunks(doc: &str, count: usize) -> Vec<&str> {
        let mut chunks = Vec::with_capacity(count);
        let mut start = 0;
        for i in 1..=count {
            let mut end = if i == count {
                doc.len()
            } else {
                (doc.len() * i) / count
            };
            while end < doc.len() && !doc.is_char_boundary(end) {
                end += 1;
            }
            chunks.push(&doc[start..end]);
            start = end;
        }
        chunks
    }

    #[test]
    fn incremental_streaming_40kb_is_linear_not_quadratic() {
        let doc = build_40kb_streaming_doc();
        let total_lines = doc.lines().count();
        let chunks = split_into_n_chunks(&doc, 200);
        let mut inc = IncrementalMarkdown::new();
        let mut acc = String::with_capacity(doc.len());

        for chunk in &chunks {
            acc.push_str(chunk);
            let _ = inc.update(&acc);
        }

        let final_parsed = inc.update(&acc);
        assert_eq!(*final_parsed, ParsedMarkdown::parse(&doc));

        // Linear bound: each line committed once plus at most one uncommitted tail line per chunk.
        let linear_bound = total_lines + chunks.len() + 1;
        assert!(
            inc.parsed_lines_count() <= linear_bound,
            "expected O(N) parsed lines <= {linear_bound}, got {} (total_lines={total_lines})",
            inc.parsed_lines_count()
        );
    }

    #[test]
    #[ignore = "deterministic before-vs-after parse benchmark"]
    fn bench_streaming_parse() {
        let doc = build_40kb_streaming_doc();
        let chunks = split_into_n_chunks(&doc, 200);

        let t0 = std::time::Instant::now();
        let mut acc_before = String::with_capacity(doc.len());
        let mut before_blocks = 0usize;
        for chunk in &chunks {
            acc_before.push_str(chunk);
            before_blocks = ParsedMarkdown::parse(&acc_before).blocks.len();
        }
        let before_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = std::time::Instant::now();
        let mut acc_after = String::with_capacity(doc.len());
        let mut inc = IncrementalMarkdown::new();
        let mut after_blocks = 0usize;
        for chunk in &chunks {
            acc_after.push_str(chunk);
            after_blocks = inc.update(&acc_after).blocks.len();
        }
        let after_ms = t1.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(before_blocks, after_blocks);
        println!(
            "streaming_parse_40kb_200_chunks: before={before_ms:.2}ms after={after_ms:.2}ms speedup={:.1}x blocks={after_blocks}",
            before_ms / after_ms.max(0.001)
        );
    }

    #[test]
    fn single_lookup_markdown_reuse_shares_rc_without_reparsing() {
        let doc = build_40kb_streaming_doc();
        let mut inc = IncrementalMarkdown::new();

        let parsed_once = inc.update(&doc);
        let parsed_lines_after_first = inc.parsed_lines_count();
        assert!(parsed_once.blocks.len() > 20);

        // Reusing the captured Rc across visible items avoids repeated cache lookups and reparses.
        let visible_count = 12.min(parsed_once.blocks.len());
        let fonts = Fonts {
            ui: SharedString::from("Inter"),
            mono: SharedString::from("JetBrains Mono"),
        };
        for (ix, block) in parsed_once.blocks.iter().enumerate().take(visible_count) {
            let _ = render_block(&crate::theme::DARK, &fonts, ix, block);
        }

        let parsed_again = inc.update(&doc);
        assert!(Rc::ptr_eq(&parsed_once, &parsed_again));
        assert_eq!(inc.parsed_lines_count(), parsed_lines_after_first);
    }

    #[test]
    #[ignore = "deterministic before-vs-after virtualized result render benchmark"]
    fn bench_result_render_virtualized() {
        let doc = build_40kb_streaming_doc();
        let mut inc = IncrementalMarkdown::new();
        let initial = inc.update(&doc);
        let total_blocks = initial.blocks.len();
        let visible_blocks = 12.min(total_blocks);
        let frames = 60usize;
        let palette = crate::theme::DARK;
        let fonts = Fonts {
            ui: SharedString::from("Inter"),
            mono: SharedString::from("JetBrains Mono"),
        };
        drop(initial);

        let t0 = std::time::Instant::now();
        let mut before_rendered = 0usize;
        for _ in 0..frames {
            let parsed = inc.update(&doc);
            let _ = std::hint::black_box(render_parsed(&palette, &fonts, &parsed));
            for ix in 0..visible_blocks {
                let per_item = inc.update(&doc);
                if let Some(block) = per_item.blocks.get(ix) {
                    let _ = std::hint::black_box(render_block(&palette, &fonts, ix, block));
                    before_rendered += 1;
                }
            }
        }
        let before_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = std::time::Instant::now();
        let mut after_rendered = 0usize;
        for _ in 0..frames {
            let parsed = inc.update(&doc);
            for ix in 0..visible_blocks {
                if let Some(block) = parsed.blocks.get(ix) {
                    let _ = std::hint::black_box(render_block(&palette, &fonts, ix, block));
                    after_rendered += 1;
                }
            }
        }
        let after_ms = t1.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(before_rendered, frames * visible_blocks);
        assert_eq!(after_rendered, frames * visible_blocks);
        println!(
            "result_render_virtualized_40kb_{frames}f: before={before_ms:.2}ms after={after_ms:.2}ms speedup={:.1}x total_blocks={total_blocks} visible_blocks={visible_blocks}",
            before_ms / after_ms.max(0.001)
        );
    }
}
