use std::collections::BTreeMap;

use crate::i18n::Lang;

/// Campo local encontrado em `{{input:nome}}` ou `{{select:opção 1,opção 2}}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormField {
    Input { name: String },
    Select { key: String, options: Vec<String> },
}

pub type FormValues = BTreeMap<String, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormLabels {
    pub title: &'static str,
    pub cancel: &'static str,
    pub continue_label: &'static str,
    pub input_hint: &'static str,
    pub select_hint: &'static str,
}

pub fn form_labels(lang: Lang) -> FormLabels {
    match lang {
        Lang::PtBr => FormLabels {
            title: "Preencher Quick Prompt",
            cancel: "Cancelar",
            continue_label: "Continuar",
            input_hint: "Digite um valor",
            select_hint: "Escolha uma opção",
        },
        Lang::En => FormLabels {
            title: "Fill Quick Prompt",
            cancel: "Cancel",
            continue_label: "Continue",
            input_hint: "Enter a value",
            select_hint: "Choose an option",
        },
    }
}

/// Lê os campos em ordem de aparição. Placeholders inválidos/desconhecidos permanecem texto
/// normal e não criam uma pergunta.
pub fn form_fields(template: &str) -> Vec<FormField> {
    let mut fields = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find("}}") else { break };
        let token = rest[..end].trim();
        if let Some(name) = token
            .strip_prefix("input:")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            fields.push(FormField::Input {
                name: name.to_string(),
            });
        } else if let Some(raw) = token.strip_prefix("select:") {
            let options: Vec<String> = raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            if !options.is_empty() {
                fields.push(FormField::Select {
                    key: raw.trim().to_string(),
                    options,
                });
            }
        }
        rest = &rest[end + 2..];
    }
    fields
}

/// Substitui apenas campos preenchidos. Campos ausentes ficam visíveis como token, evitando
/// descartar instruções caso uma integração invoque a continuação sem todos os valores.
pub fn resolve_form(template: &str, values: &FormValues) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find("}}") else {
            out.push_str(rest);
            return out;
        };
        let token = &rest[..end + 2];
        let inner = rest[2..end].trim();
        let key = inner.strip_prefix("input:").map(str::trim);
        let value = key.and_then(|name| values.get(name)).or_else(|| {
            inner
                .strip_prefix("select:")
                .and_then(|raw| values.get(raw.trim()))
        });
        if let Some(value) = value {
            out.push_str(value);
        } else {
            out.push_str(token);
        }
        rest = &rest[end + 2..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_text_and_choice_fields_in_order() {
        assert_eq!(
            form_fields("Revise {{input:modulo}} com prioridade {{select:Alta,Média,Baixa}}"),
            vec![
                FormField::Input {
                    name: "modulo".into()
                },
                FormField::Select {
                    key: "Alta,Média,Baixa".into(),
                    options: vec!["Alta".into(), "Média".into(), "Baixa".into()]
                },
            ]
        );
    }

    #[test]
    fn resolves_only_filled_form_fields_and_preserves_other_variables() {
        let values = FormValues::from([
            ("modulo".into(), "sync".into()),
            ("Alta,Média,Baixa".into(), "Alta".into()),
        ]);
        assert_eq!(
            resolve_form(
                "Revise {{input:modulo}} ({{select:Alta,Média,Baixa}}) {{branch}}",
                &values
            ),
            "Revise sync (Alta) {{branch}}"
        );
        assert_eq!(
            resolve_form("{{input:ausente}}", &FormValues::new()),
            "{{input:ausente}}"
        );
    }

    #[test]
    fn legacy_templates_do_not_acquire_form_fields() {
        assert!(form_fields("Revisar {{branch}} em {{workspace}}: {{clipboard}}").is_empty());
    }

    #[test]
    fn labels_are_available_inline_in_both_languages() {
        assert_eq!(form_labels(Lang::PtBr).cancel, "Cancelar");
        assert_eq!(form_labels(Lang::En).cancel, "Cancel");
    }
}
