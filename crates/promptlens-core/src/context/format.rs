//! Ajuste ao orçamento e formato exato do bloco `<project_context>`
//! (port de `fitBudget` em `index.ts` e de `prompts.ts` / `images.ts`).

use super::Item;
use regex::Regex;
use std::sync::LazyLock;

/// Prioridade por `kind`; quanto menor, mais cedo entra no orçamento.
pub fn priority(kind: &str) -> u8 {
    match kind {
        "workspace" | "agent" => 0,
        "skill" | "rules" => 1,
        "spec" | "stack" => 2,
        "skills" | "file" => 3,
        "git" => 4,
        "tree" => 5,
        _ => 6,
    }
}

const TRIMMED: &str = "…(trimmed to fit)";

/// Motivo pelo qual um item foi omitido ao aplicar o orçamento de caracteres.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OmissionReason {
    /// O orçamento de caracteres já havia sido esgotado por itens anteriores.
    BudgetExhausted,
    /// O item excedia o espaço restante e não havia margem mínima (> 400 chars) para apará-lo.
    InsufficientRemainingRoom,
}

/// Registro de item descartado por `fit_budget_with_report`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OmittedItem {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub chars: usize,
    pub reason: OmissionReason,
}

/// Ordena (estável) por prioridade, aplica o orçamento de caracteres e retorna
/// tanto os itens incluídos quanto o relatório dos itens omitidos.
pub fn fit_budget_with_report(
    mut items: Vec<Item>,
    budget: usize,
) -> (Vec<Item>, Vec<OmittedItem>) {
    items.sort_by_key(|i| priority(&i.kind));
    let mut out = Vec::new();
    let mut omitted = Vec::new();
    let mut used = 0usize;
    for mut item in items {
        let chars = item.content.chars().count();
        if used >= budget {
            omitted.push(OmittedItem {
                id: item.id,
                kind: item.kind,
                label: item.label,
                chars,
                reason: OmissionReason::BudgetExhausted,
            });
            continue;
        }
        if used + chars <= budget {
            used += chars;
            item.chars = chars;
            out.push(item);
        } else if budget - used > 400 {
            let room = budget - used - TRIMMED.chars().count() - 1;
            let head: String = item.content.chars().take(room).collect();
            let content = format!("{head}\n{TRIMMED}");
            item.chars = content.chars().count();
            item.content = content;
            item.note = Some("trimmed".to_string());
            out.push(item);
            used = budget;
        } else {
            omitted.push(OmittedItem {
                id: item.id,
                kind: item.kind,
                label: item.label,
                chars,
                reason: OmissionReason::InsufficientRemainingRoom,
            });
        }
    }
    (out, omitted)
}

/// Ordena (estável) por prioridade e aplica o orçamento de caracteres.
pub fn fit_budget(items: Vec<Item>, budget: usize) -> Vec<Item> {
    fit_budget_with_report(items, budget).0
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

/// `<project_context>…</project_context>`; vazio se não há itens.
pub fn format_project_context(items: &[Item]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let blocks: Vec<String> = items
        .iter()
        .map(|i| {
            let note = match i.note.as_deref() {
                Some(n) if !n.is_empty() => format!(" note=\"{}\"", escape_attr(n)),
                _ => String::new(),
            };
            format!(
                "<item kind=\"{}\" label=\"{}\"{note}>\n{}\n</item>",
                escape_attr(&i.kind),
                escape_attr(&i.label),
                as_material(&i.content)
            )
        })
        .collect();
    format!(
        "<project_context>\n{}\n</project_context>",
        blocks.join("\n\n")
    )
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
    let mut sections: Vec<String> = Vec::new();
    let ctx = format_project_context(context);
    if !ctx.is_empty() {
        sections.push(ctx);
    }
    sections.push(format!("<request>\n{}\n</request>", prompt.trim()));
    let prior = prior_result.map(str::trim).filter(|s| !s.is_empty());
    let refine = refinement.map(str::trim).filter(|s| !s.is_empty());
    if continuation {
        if let Some(prior) = prior {
            sections.push(format!(
                "<previous_prompt>\n{}\n</previous_prompt>",
                as_material(prior)
            ));
            sections.push(
                "The previous prompt above was cut off at the token limit. Continue immediately from where it stopped and output only the missing remainder to finish the prompt. Do not repeat any text already present in <previous_prompt>, and do not add any preamble or explanation."
                    .to_string(),
            );
        } else {
            sections.push("Rewrite the request above into the final prompt.".to_string());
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
        sections.push(
            "Revise the previous prompt above according to the refinement instruction, while staying faithful to the original request and project context."
                .to_string(),
        );
    } else {
        sections.push("Rewrite the request above into the final prompt.".to_string());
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
