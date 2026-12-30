//! Ajuste ao orçamento e formato exato do bloco `<project_context>`
//! (port de `fitBudget` em `index.ts` e de `prompts.ts` / `images.ts`).

use super::Item;
use crate::tokens::{TokenEncoding, count_tokens, truncate_to_tokens};
use regex::Regex;
use std::sync::LazyLock;

/// Prioridade por `kind`; quanto menor, mais cedo entra no orçamento.
pub fn priority(kind: &str) -> u8 {
    match kind {
        "workspace" | "agent" => 0,
        "skill" | "rules" => 1,
        "spec" | "stack" | "mention" => 2,
        "skills" | "file" => 3,
        "git" => 4,
        "tree" => 5,
        _ => 6,
    }
}

const TRIMMED: &str = "…(trimmed to fit)";
/// Margem mínima restante em tokens para tentar aparar um item em vez de omiti-lo.
pub const MIN_TRIM_ROOM_TOKENS: usize = 100;

/// Motivo pelo qual um item foi omitido ao aplicar o orçamento de tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OmissionReason {
    /// O orçamento de tokens já havia sido esgotado por itens anteriores.
    BudgetExhausted,
    /// O item excedia o espaço restante e não havia margem mínima (> 100 tokens) para apará-lo.
    InsufficientRemainingRoom,
}

/// Registro de item descartado por `fit_budget_with_report` / `fit_budget_with_options`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OmittedItem {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub chars: usize,
    pub tokens: usize,
    pub reason: OmissionReason,
}

/// Ordena (estável) por prioridade, aplica o orçamento de tokens BPE na codificação escolhida e
/// retorna tanto os itens incluídos quanto o relatório dos itens omitidos.
pub fn fit_budget_with_options(
    mut items: Vec<Item>,
    budget_tokens: usize,
    encoding: TokenEncoding,
) -> (Vec<Item>, Vec<OmittedItem>) {
    items.sort_by_key(|i| priority(&i.kind));
    let mut out = Vec::new();
    let mut omitted = Vec::new();
    let mut used = 0usize;
    let marker = format!("\n{TRIMMED}");
    let marker_tokens = count_tokens(&marker, encoding);

    for mut item in items {
        let chars = item.content.chars().count();
        let tokens = count_tokens(&item.content, encoding);
        if used >= budget_tokens {
            omitted.push(OmittedItem {
                id: item.id,
                kind: item.kind,
                label: item.label,
                chars,
                tokens,
                reason: OmissionReason::BudgetExhausted,
            });
            continue;
        }
        if used + tokens <= budget_tokens {
            used += tokens;
            item.chars = chars;
            item.tokens = tokens;
            out.push(item);
        } else {
            let remaining = budget_tokens - used;
            if remaining > MIN_TRIM_ROOM_TOKENS && remaining >= marker_tokens {
                let mut room = remaining.saturating_sub(marker_tokens);
                let content = loop {
                    let head = truncate_to_tokens(&item.content, room, encoding);
                    let candidate = format!("{head}{marker}");
                    if count_tokens(&candidate, encoding) <= remaining || room == 0 {
                        break candidate;
                    }
                    room -= 1;
                };
                item.chars = content.chars().count();
                item.tokens = count_tokens(&content, encoding);
                item.content = content;
                item.note = Some("trimmed".to_string());
                out.push(item);
                used = budget_tokens;
            } else {
                omitted.push(OmittedItem {
                    id: item.id,
                    kind: item.kind,
                    label: item.label,
                    chars,
                    tokens,
                    reason: OmissionReason::InsufficientRemainingRoom,
                });
            }
        }
    }
    (out, omitted)
}

/// Ordena (estável) por prioridade, aplica o orçamento de tokens BPE (`o200k_base`) e retorna
/// tanto os itens incluídos quanto o relatório dos itens omitidos.
pub fn fit_budget_with_report(
    items: Vec<Item>,
    budget_tokens: usize,
) -> (Vec<Item>, Vec<OmittedItem>) {
    fit_budget_with_options(items, budget_tokens, TokenEncoding::O200kBase)
}

/// Ordena (estável) por prioridade e aplica o orçamento de tokens BPE (`o200k_base`).
pub fn fit_budget(items: Vec<Item>, budget_tokens: usize) -> Vec<Item> {
    fit_budget_with_report(items, budget_tokens).0
}

/// Escapa um valor de atributo XML.
pub fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

static STRUCT_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)<(/?(?:item|project_context|request|previous_prompt|refinement_instruction)\b)",
    )
    .unwrap()
});

/// Neutraliza as tags estruturais dentro do conteúdo (anti prompt injection),
/// preservando código comum como `<T>` ou `<div>`.
pub fn as_material(content: &str) -> String {
    STRUCT_TAG.replace_all(content, "&lt;$1").into_owned()
}

/// Formato de exportação do bloco de contexto empacotado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ContextFormat {
    #[default]
    Xml,
    Markdown,
}

/// Opções de formatação do contexto empacotado para pré-visualização e cópia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ContextFormatOptions {
    pub format: ContextFormat,
    pub line_numbers: bool,
}

/// Prefixa cada linha com seu número 1-based (`1: ...`), alinhado à largura do total de linhas.
fn add_line_numbers(content: &str) -> String {
    if content.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = content.lines().collect();
    let width = lines.len().to_string().len();
    let mut out = String::with_capacity(content.len() + lines.len() * (width + 2));
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        use std::fmt::Write as _;
        let _ = write!(out, "{:>width$}: {line}", idx + 1);
    }
    out
}

/// Retorna o tamanho da maior sequência contígua de crases (`` ` ``) em `content`.
fn max_backtick_run(content: &str) -> usize {
    let mut max_run = 0usize;
    let mut current = 0usize;
    for byte in content.bytes() {
        if byte == b'`' {
            current += 1;
            if current > max_run {
                max_run = current;
            }
        } else {
            current = 0;
        }
    }
    max_run
}

/// Delimitador de bloco de código Markdown seguro que evita colisão com crases no conteúdo.
fn markdown_fence_for(content: &str) -> String {
    "`".repeat((max_backtick_run(content) + 1).max(3))
}

fn sanitize_heading_part(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

fn markdown_lang_hint(item: &Item) -> &'static str {
    if item.kind == "git" && item.label.contains("diff") {
        return "diff";
    }
    let ext = item
        .label
        .rsplit('.')
        .next()
        .filter(|_| item.label.contains('.'))
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("rs") => "rust",
        Some("ts") => "ts",
        Some("tsx") => "tsx",
        Some("js" | "mjs" | "cjs") => "js",
        Some("jsx") => "jsx",
        Some("py") => "python",
        Some("json") => "json",
        Some("toml") => "toml",
        Some("yml" | "yaml") => "yaml",
        Some("md" | "markdown") => "markdown",
        Some("sh" | "bash" | "zsh") => "sh",
        Some("ps1") => "powershell",
        Some("sql") => "sql",
        Some("html" | "htm") => "html",
        Some("css") => "css",
        Some("xml" | "svg") => "xml",
        Some("go") => "go",
        Some("java") => "java",
        Some("kt" | "kts") => "kotlin",
        Some("c" | "h") => "c",
        Some("cpp" | "cc" | "cxx" | "hpp") => "cpp",
        Some("cs") => "csharp",
        Some("rb") => "ruby",
        Some("php") => "php",
        _ => "",
    }
}

fn format_project_context_xml(items: &[Item], line_numbers: bool) -> String {
    let blocks: Vec<String> = items
        .iter()
        .map(|i| {
            let note = match i.note.as_deref() {
                Some(n) if !n.is_empty() => format!(" note=\"{}\"", escape_attr(n)),
                _ => String::new(),
            };
            let body = as_material(&i.content);
            let body = if line_numbers {
                add_line_numbers(&body)
            } else {
                body
            };
            format!(
                "<item kind=\"{}\" label=\"{}\"{note}>\n{body}\n</item>",
                escape_attr(&i.kind),
                escape_attr(&i.label),
            )
        })
        .collect();
    format!(
        "<project_context>\n{}\n</project_context>",
        blocks.join("\n\n")
    )
}

fn format_project_context_markdown(items: &[Item], line_numbers: bool) -> String {
    let blocks: Vec<String> = items
        .iter()
        .map(|i| {
            let kind = sanitize_heading_part(&i.kind);
            let label = sanitize_heading_part(&i.label);
            let heading = match i.note.as_deref() {
                Some(n) if !n.is_empty() => {
                    format!("## [{kind}] {label} ({})", sanitize_heading_part(n))
                }
                _ => format!("## [{kind}] {label}"),
            };
            let body = if line_numbers {
                add_line_numbers(&i.content)
            } else {
                i.content.clone()
            };
            let fence = markdown_fence_for(&body);
            let lang = markdown_lang_hint(i);
            if body.is_empty() {
                format!("{heading}\n\n{fence}{lang}\n{fence}")
            } else {
                format!("{heading}\n\n{fence}{lang}\n{body}\n{fence}")
            }
        })
        .collect();
    format!("# Project Context\n\n{}", blocks.join("\n\n"))
}

/// Formata o contexto empacotado no estilo selecionado (XML ou Markdown) e com numeração opcional.
pub fn format_project_context_with(items: &[Item], options: ContextFormatOptions) -> String {
    if items.is_empty() {
        return String::new();
    }
    match options.format {
        ContextFormat::Xml => format_project_context_xml(items, options.line_numbers),
        ContextFormat::Markdown => format_project_context_markdown(items, options.line_numbers),
    }
}

/// `<project_context>…</project_context>`; vazio se não há itens.
pub fn format_project_context(items: &[Item]) -> String {
    format_project_context_with(items, ContextFormatOptions::default())
}

#[derive(Debug, Clone)]
pub struct AttachedImage {
    pub path: String,
    pub name: String,
    pub bytes: u64,
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// Mensagem final do usuário: contexto (se houver), `<request>`, instrução e
/// blocos opcionais de imagens e arquivos anexados, separados por linha em branco.
pub fn build_user_message(
    context: &[Item],
    prompt: &str,
    images: &[AttachedImage],
    other_files: &[String],
) -> String {
    build_user_message_with_refinement(context, prompt, images, other_files, None, None, false)
}

/// Mensagem final do usuário com suporte opcional a refinamento iterativo
/// (`<previous_prompt>` e `<refinement_instruction>`) ou continuação de rascunho truncado.
pub fn build_user_message_with_refinement(
    context: &[Item],
    prompt: &str,
    images: &[AttachedImage],
    other_files: &[String],
    prior_result: Option<&str>,
    refinement: Option<&str>,
    continuation: bool,
) -> String {
    build_user_message_for_target(
        context,
        prompt,
        images,
        other_files,
        prior_result,
        refinement,
        continuation,
        crate::prompts::OptimizationTarget::UserPrompt,
    )
}

/// Mensagem final do usuário com suporte a alvo de otimização (`UserPrompt` ou `SystemPrompt`),
/// refinamento iterativo (`<previous_prompt>` e `<refinement_instruction>`) e continuação.
#[expect(
    clippy::too_many_arguments,
    reason = "Espelha a assinatura pública de build_user_message_with_refinement adicionando apenas o alvo de otimização."
)]
pub fn build_user_message_for_target(
    context: &[Item],
    prompt: &str,
    images: &[AttachedImage],
    other_files: &[String],
    prior_result: Option<&str>,
    refinement: Option<&str>,
    continuation: bool,
    target: crate::prompts::OptimizationTarget,
) -> String {
    let mut sections: Vec<String> = Vec::new();
    let ctx = format_project_context(context);
    if !ctx.is_empty() {
        sections.push(ctx);
    }
    sections.push(format!("<request>\n{}\n</request>", prompt.trim()));
    let prior = prior_result.map(str::trim).filter(|s| !s.is_empty());
    let refine = refinement.map(str::trim).filter(|s| !s.is_empty());
    let (rewrite_instruction, refine_instruction, continue_instruction) = match target {
        crate::prompts::OptimizationTarget::UserPrompt => (
            "Rewrite the request above into the final prompt.",
            "Revise the previous prompt above according to the refinement instruction, while staying faithful to the original request and project context.",
            "The previous prompt above was cut off at the token limit. Continue immediately from where it stopped and output only the missing remainder to finish the prompt. Do not repeat any text already present in <previous_prompt>, and do not add any preamble or explanation.",
        ),
        crate::prompts::OptimizationTarget::SystemPrompt => (
            "Rewrite the request above into the final reusable system prompt.",
            "Revise the previous system prompt above according to the refinement instruction, while staying faithful to the original intent and project context.",
            "The previous system prompt above was cut off at the token limit. Continue immediately from where it stopped and output only the missing remainder to finish the system prompt. Do not repeat any text already present in <previous_prompt>, and do not add any preamble or explanation.",
        ),
    };
    if continuation {
        if let Some(prior) = prior {
            sections.push(format!(
                "<previous_prompt>\n{}\n</previous_prompt>",
                as_material(prior)
            ));
            sections.push(continue_instruction.to_string());
        } else {
            sections.push(rewrite_instruction.to_string());
        }
    } else if let (Some(prior), Some(refine)) = (prior, refine) {
        sections.push(format!(
            "<previous_prompt>\n{}\n</previous_prompt>",
            as_material(prior)
        ));
        sections.push(format!(
            "<refinement_instruction>\n{}\n</refinement_instruction>",
            as_material(refine)
        ));
        sections.push(refine_instruction.to_string());
    } else {
        sections.push(rewrite_instruction.to_string());
    }
    if !images.is_empty() {
        let lines: Vec<String> = images
            .iter()
            .enumerate()
            .map(|(i, im)| {
                format!(
                    "{}. {} ({}, {})",
                    i + 1,
                    im.path,
                    im.name,
                    megabytes(im.bytes)
                )
            })
            .collect();
        sections.push(format!(
            "<attached_images>\n{}\n</attached_images>",
            lines.join("\n")
        ));
    }
    if !other_files.is_empty() {
        let lines: Vec<String> = other_files
            .iter()
            .enumerate()
            .map(|(i, p)| format!("{}. {p}", i + 1))
            .collect();
        sections.push(format!(
            "<attached_files>\n{}\n</attached_files>",
            lines.join("\n")
        ));
    }
    sections.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_items_return_empty_string_for_all_format_options() {
        for format in [ContextFormat::Xml, ContextFormat::Markdown] {
            for line_numbers in [false, true] {
                let opts = ContextFormatOptions {
                    format,
                    line_numbers,
                };
                assert_eq!(format_project_context_with(&[], opts), "");
            }
        }
        assert_eq!(format_project_context(&[]), "");
    }

    #[test]
    fn xml_single_item_preserves_unnumbered_default_and_supports_line_numbers() {
        let items = vec![
            Item::new(
                "file:src/main.rs",
                "file",
                "src/main.rs",
                "fn main() {\n    println!(\"<item>hi</item>\");\n}".into(),
            )
            .with_note("keyword match"),
        ];

        let unnumbered = format_project_context(&items);
        assert_eq!(
            unnumbered,
            format_project_context_with(
                &items,
                ContextFormatOptions {
                    format: ContextFormat::Xml,
                    line_numbers: false,
                }
            )
        );
        assert_eq!(
            unnumbered,
            "<project_context>\n<item kind=\"file\" label=\"src/main.rs\" note=\"keyword match\">\nfn main() {\n    println!(\"&lt;item>hi&lt;/item>\");\n}\n</item>\n</project_context>"
        );

        let numbered = format_project_context_with(
            &items,
            ContextFormatOptions {
                format: ContextFormat::Xml,
                line_numbers: true,
            },
        );
        assert_eq!(
            numbered,
            "<project_context>\n<item kind=\"file\" label=\"src/main.rs\" note=\"keyword match\">\n1: fn main() {\n2:     println!(\"&lt;item>hi&lt;/item>\");\n3: }\n</item>\n</project_context>"
        );
    }

    #[test]
    fn markdown_single_and_multi_item_render_headings_notes_and_fences() {
        let items = vec![
            Item::new(
                "file:src/lib.rs",
                "file",
                "src/lib.rs",
                "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}".into(),
            ),
            Item::new("git:diff", "git", "git diff", "+let x = 1;".into()).with_note("trimmed"),
        ];

        let single = format_project_context_with(
            &items[..1],
            ContextFormatOptions {
                format: ContextFormat::Markdown,
                line_numbers: false,
            },
        );
        assert_eq!(
            single,
            "# Project Context\n\n## [file] src/lib.rs\n\n```rust\npub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n```"
        );

        let multi = format_project_context_with(
            &items,
            ContextFormatOptions {
                format: ContextFormat::Markdown,
                line_numbers: true,
            },
        );
        assert_eq!(
            multi,
            "# Project Context\n\n## [file] src/lib.rs\n\n```rust\n1: pub fn add(a: i32, b: i32) -> i32 {\n2:     a + b\n3: }\n```\n\n## [git] git diff (trimmed)\n\n```diff\n1: +let x = 1;\n```"
        );
    }

    #[test]
    fn markdown_escapes_backtick_fences_safely() {
        let triple = vec![Item::new(
            "rules:AGENTS.md",
            "rules",
            "AGENTS.md",
            "Example:\n```rust\nfn demo() {}\n```".into(),
        )];
        let rendered_triple = format_project_context_with(
            &triple,
            ContextFormatOptions {
                format: ContextFormat::Markdown,
                line_numbers: false,
            },
        );
        assert_eq!(
            rendered_triple,
            "# Project Context\n\n## [rules] AGENTS.md\n\n````markdown\nExample:\n```rust\nfn demo() {}\n```\n````"
        );

        let quadruple = vec![Item::new(
            "file:doc.md",
            "file",
            "doc.md",
            "Nested ```` fence".into(),
        )];
        let rendered_quadruple = format_project_context_with(
            &quadruple,
            ContextFormatOptions {
                format: ContextFormat::Markdown,
                line_numbers: false,
            },
        );
        assert!(rendered_quadruple.contains("\n`````markdown\nNested ```` fence\n`````"));
    }

    #[test]
    fn line_numbers_align_multi_digit_lines_and_handle_empty_bodies() {
        let ten_lines = (1..=10)
            .map(|n| format!("line_{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let items = vec![
            Item::new("file:ten.txt", "file", "ten.txt", ten_lines),
            Item::new("file:empty.rs", "file", "empty.rs", String::new()),
        ];

        let md = format_project_context_with(
            &items,
            ContextFormatOptions {
                format: ContextFormat::Markdown,
                line_numbers: true,
            },
        );
        assert!(md.contains(" 1: line_1\n 2: line_2\n"));
        assert!(md.contains("\n10: line_10\n```"));
        assert!(md.contains("## [file] empty.rs\n\n```rust\n```"));

        let xml = format_project_context_with(
            &items,
            ContextFormatOptions {
                format: ContextFormat::Xml,
                line_numbers: true,
            },
        );
        assert!(xml.contains("<item kind=\"file\" label=\"ten.txt\">\n 1: line_1\n"));
        assert!(xml.contains("\n10: line_10\n</item>"));
        assert!(xml.contains("<item kind=\"file\" label=\"empty.rs\">\n\n</item>"));
    }

    #[test]
    fn build_user_message_with_refinement_keeps_unnumbered_xml() {
        let items = vec![Item::new(
            "file:a.rs",
            "file",
            "a.rs",
            "fn a() {}\nfn b() {}".into(),
        )];
        let msg =
            build_user_message_with_refinement(&items, "fix bug", &[], &[], None, None, false);
        assert!(msg.starts_with("<project_context>\n<item kind=\"file\" label=\"a.rs\">\nfn a() {}\nfn b() {}\n</item>\n</project_context>"));
        assert!(!msg.contains("1: fn a()"));
    }
}
