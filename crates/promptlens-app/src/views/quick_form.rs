use std::collections::BTreeMap;
use std::ops::Range;

use promptlens_core::quick::DeliveryMode;

use crate::i18n::Lang;

/// Campo local encontrado em `{{input:nome}}`, `{{input:nome=padrão}}`, `{{input?:nome}}`,
/// `{{textarea:nome}}`, `{{textarea:nome=padrão}}`, `{{select:opção 1,opção 2}}` ou
/// `{{select:Rótulo=opção 1,opção 2}}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormField {
    Input {
        name: String,
        default: Option<String>,
        optional: bool,
        multiline: bool,
    },
    Select {
        key: String,
        label: Option<String>,
        options: Vec<String>,
    },
}

pub type FormValues = BTreeMap<String, String>;

/// Destino efetivo de entrega do formulário de Quick Prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormDelivery {
    SendDirectly,
    InsertComposer,
    AppendDraft,
}

pub fn form_delivery(mode: DeliveryMode, append: bool) -> FormDelivery {
    match (mode, append) {
        (DeliveryMode::Send, false) => FormDelivery::SendDirectly,
        (_, true) => FormDelivery::AppendDraft,
        (DeliveryMode::Insert, false) => FormDelivery::InsertComposer,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormLabels {
    pub title: &'static str,
    pub cancel: &'static str,
    pub send_action: &'static str,
    pub insert_action: &'static str,
    pub append_action: &'static str,
    pub preview_title: &'static str,
    pub missing_required_hint: &'static str,
    pub input_hint: &'static str,
    pub select_hint: &'static str,
    pub optional_badge: &'static str,
    pub default_badge: &'static str,
    pub multiline_hint: &'static str,
}

impl FormLabels {
    pub fn primary_action(self, delivery: FormDelivery) -> &'static str {
        match delivery {
            FormDelivery::SendDirectly => self.send_action,
            FormDelivery::InsertComposer => self.insert_action,
            FormDelivery::AppendDraft => self.append_action,
        }
    }
}

pub fn form_labels(lang: Lang) -> FormLabels {
    match lang {
        Lang::PtBr => FormLabels {
            title: "Preencher Quick Prompt",
            cancel: "Cancelar",
            send_action: "Enviar direto",
            insert_action: "Inserir no composer",
            append_action: "Anexar ao rascunho",
            preview_title: "Pré-visualização",
            missing_required_hint: "Campos obrigatórios pendentes destacados",
            input_hint: "Digite um valor",
            select_hint: "Escolha uma opção",
            optional_badge: "opcional",
            default_badge: "Padrão",
            multiline_hint: "Enter para nova linha · Ctrl+Enter para continuar",
        },
        Lang::En => FormLabels {
            title: "Fill Quick Prompt",
            cancel: "Cancel",
            send_action: "Send directly",
            insert_action: "Insert in composer",
            append_action: "Append to draft",
            preview_title: "Preview",
            missing_required_hint: "Missing required fields highlighted",
            input_hint: "Enter a value",
            select_hint: "Choose an option",
            optional_badge: "optional",
            default_badge: "Default",
            multiline_hint: "Enter for newline · Ctrl+Enter to continue",
        },
    }
}

struct ParsedInput<'a> {
    name: &'a str,
    default: Option<&'a str>,
    optional: bool,
    multiline: bool,
}

struct ParsedSelect<'a> {
    key: &'a str,
    label: Option<&'a str>,
    options: Vec<&'a str>,
}

fn parse_input_token(token: &str) -> Option<ParsedInput<'_>> {
    let (optional, multiline, body) = if let Some(rest) = token.strip_prefix("input:") {
        (false, false, rest)
    } else if let Some(rest) = token.strip_prefix("input?:") {
        (true, false, rest)
    } else if let Some(rest) = token.strip_prefix("textarea:") {
        (false, true, rest)
    } else {
        let rest = token.strip_prefix("textarea?:")?;
        (true, true, rest)
    };

    let (raw_name, raw_default) = match body.split_once('=') {
        Some((name, default)) => (name, Some(default)),
        None => (body, None),
    };
    let name = raw_name.trim();
    if name.is_empty() {
        return None;
    }
    let default = raw_default.map(str::trim).filter(|d| !d.is_empty());
    Some(ParsedInput {
        name,
        default,
        optional,
        multiline,
    })
}

fn parse_select_token(token: &str) -> Option<ParsedSelect<'_>> {
    let raw = token.strip_prefix("select:")?;
    let key = raw.trim();
    let (label, options_raw) = match raw.split_once('=') {
        Some((lhs, rhs)) if !lhs.contains(',') && !lhs.trim().is_empty() => (Some(lhs.trim()), rhs),
        _ => (None, raw),
    };
    let options: Vec<&str> = options_raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if options.is_empty() {
        return None;
    }
    Some(ParsedSelect {
        key,
        label,
        options,
    })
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
        if let Some(parsed) = parse_input_token(token) {
            fields.push(FormField::Input {
                name: parsed.name.to_string(),
                default: parsed.default.map(str::to_string),
                optional: parsed.optional,
                multiline: parsed.multiline,
            });
        } else if let Some(parsed) = parse_select_token(token) {
            fields.push(FormField::Select {
                key: parsed.key.to_string(),
                label: parsed.label.map(str::to_string),
                options: parsed.options.into_iter().map(str::to_string).collect(),
            });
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
        let value = parse_input_token(inner)
            .and_then(|parsed| values.get(parsed.name))
            .or_else(|| parse_select_token(inner).and_then(|parsed| values.get(parsed.key)));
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

/// Texto resolvido para a pré-visualização ao vivo, junto dos intervalos de tokens pendentes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRender {
    pub text: String,
    /// Intervalos em bytes de tokens obrigatórios ainda não preenchidos (`{{input:...}}`, `{{textarea:...}}`).
    pub missing_ranges: Vec<Range<usize>>,
    /// Intervalos em bytes de variáveis vivas/estáticas mantidas como marcador (`{{clipboard}}`, etc.).
    pub runtime_ranges: Vec<Range<usize>>,
}

fn is_runtime_placeholder(inner: &str) -> bool {
    matches!(
        inner.to_ascii_lowercase().as_str(),
        "clipboard"
            | "branch"
            | "workspace"
            | "selection"
            | "date"
            | "time"
            | "datetime"
            | "cursor"
    )
}

/// Resolve os valores atuais com [`resolve_form`] e marca tokens obrigatórios ausentes e
/// marcadores estáticos (como `{{clipboard}}`) para destaque visual na pré-visualização.
pub fn build_preview(template: &str, values: &FormValues) -> PreviewRender {
    let text = resolve_form(template, values);
    let mut missing_ranges = Vec::new();
    let mut runtime_ranges = Vec::new();
    let mut offset = 0usize;
    while let Some(rel_start) = text[offset..].find("{{") {
        let start = offset + rel_start;
        let Some(rel_end) = text[start + 2..].find("}}") else {
            break;
        };
        let end = start + 2 + rel_end + 2;
        let inner = text[start + 2..end - 2].trim();
        if let Some(parsed) = parse_input_token(inner) {
            if !parsed.optional && !values.contains_key(parsed.name) {
                missing_ranges.push(start..end);
            }
        } else if is_runtime_placeholder(inner) {
            runtime_ranges.push(start..end);
        }
        offset = end;
    }
    PreviewRender {
        text,
        missing_ranges,
        runtime_ranges,
    }
}

const CONTEXT_HINT_MAX_CHARS: usize = 28;

fn trim_context_tail(raw: &str, max_chars: usize) -> Option<String> {
    let cleaned = raw
        .trim()
        .trim_end_matches(|c: char| matches!(c, ':' | '-' | '—' | '–' | '(' | '[' | '/'))
        .trim();
    if cleaned.is_empty() {
        return None;
    }
    let count = cleaned.chars().count();
    if count <= max_chars {
        return Some(cleaned.to_string());
    }
    let skip = count - max_chars;
    let tail: String = cleaned.chars().skip(skip).collect();
    let trimmed = match tail.find(char::is_whitespace) {
        Some(idx) if idx + 1 < tail.len() => tail[idx..].trim_start(),
        _ => tail.as_str(),
    };
    Some(format!("…{trimmed}"))
}

fn trim_context_head(raw: &str, max_chars: usize) -> Option<String> {
    let cleaned = raw
        .trim()
        .trim_start_matches(|c: char| {
            matches!(c, ':' | ',' | '.' | ';' | '-' | '—' | '–' | ')' | ']')
        })
        .trim();
    if cleaned.is_empty() {
        return None;
    }
    let count = cleaned.chars().count();
    if count <= max_chars {
        return Some(cleaned.to_string());
    }
    let head: String = cleaned.chars().take(max_chars).collect();
    let trimmed = match head.rfind(char::is_whitespace) {
        Some(idx) if idx > 0 => head[..idx].trim_end(),
        _ => head.as_str(),
    };
    Some(format!("{trimmed}…"))
}

/// Deriva uma dica curta do texto ao redor de um `{{select:...}}` legado sem rótulo,
/// útil quando há múltiplos grupos de opções no mesmo template.
pub fn select_context_hint(template: &str, key: &str) -> Option<String> {
    let mut offset = 0usize;
    let mut found = None;
    while let Some(rel_start) = template[offset..].find("{{") {
        let start = offset + rel_start;
        let Some(rel_end) = template[start + 2..].find("}}") else {
            break;
        };
        let end = start + 2 + rel_end + 2;
        let inner = template[start + 2..end - 2].trim();
        if let Some(parsed) = parse_select_token(inner)
            && parsed.key == key
        {
            found = Some((start, end));
            break;
        }
        offset = end;
    }
    let (start, end) = found?;

    let before_line = template[..start].rsplit('\n').next().unwrap_or_default();
    let before_segment = before_line.rsplit("}}").next().unwrap_or(before_line);
    if let Some(hint) = trim_context_tail(before_segment, CONTEXT_HINT_MAX_CHARS) {
        return Some(hint);
    }

    let after_line = template[end..].split('\n').next().unwrap_or_default();
    let after_segment = after_line.split("{{").next().unwrap_or(after_line);
    trim_context_head(after_segment, CONTEXT_HINT_MAX_CHARS)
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
                    name: "modulo".into(),
                    default: None,
                    optional: false,
                    multiline: false,
                },
                FormField::Select {
                    key: "Alta,Média,Baixa".into(),
                    label: None,
                    options: vec!["Alta".into(), "Média".into(), "Baixa".into()]
                },
            ]
        );
    }

    #[test]
    fn parses_named_select_labels_and_preserves_legacy_selects() {
        let template =
            "Review {{select:Focus=Regression,Performance}} with {{select:Alta,Média,Baixa}}";
        assert_eq!(
            form_fields(template),
            vec![
                FormField::Select {
                    key: "Focus=Regression,Performance".into(),
                    label: Some("Focus".into()),
                    options: vec!["Regression".into(), "Performance".into()],
                },
                FormField::Select {
                    key: "Alta,Média,Baixa".into(),
                    label: None,
                    options: vec!["Alta".into(), "Média".into(), "Baixa".into()],
                },
            ]
        );

        let values = FormValues::from([
            ("Focus=Regression,Performance".into(), "Performance".into()),
            ("Alta,Média,Baixa".into(), "Alta".into()),
        ]);
        assert_eq!(
            resolve_form(template, &values),
            "Review Performance with Alta"
        );
    }

    #[test]
    fn handles_named_select_edge_cases_and_distinct_labels_with_same_options() {
        let template = concat!(
            "{{select: Focus = Regression , Performance }} ",
            "{{select:Tests=Yes,No}} ",
            "{{select:Docs=Yes,No}} ",
            "{{select:Opt1,env=prod}} ",
            "{{select:Empty=}}"
        );
        assert_eq!(
            form_fields(template),
            vec![
                FormField::Select {
                    key: "Focus = Regression , Performance".into(),
                    label: Some("Focus".into()),
                    options: vec!["Regression".into(), "Performance".into()],
                },
                FormField::Select {
                    key: "Tests=Yes,No".into(),
                    label: Some("Tests".into()),
                    options: vec!["Yes".into(), "No".into()],
                },
                FormField::Select {
                    key: "Docs=Yes,No".into(),
                    label: Some("Docs".into()),
                    options: vec!["Yes".into(), "No".into()],
                },
                FormField::Select {
                    key: "Opt1,env=prod".into(),
                    label: None,
                    options: vec!["Opt1".into(), "env=prod".into()],
                },
            ]
        );

        let values = FormValues::from([
            ("Tests=Yes,No".into(), "Yes".into()),
            ("Docs=Yes,No".into(), "No".into()),
        ]);
        assert_eq!(
            resolve_form(
                "Tests: {{select:Tests=Yes,No}}, Docs: {{select:Docs=Yes,No}}",
                &values
            ),
            "Tests: Yes, Docs: No"
        );
    }

    #[test]
    fn parses_defaults_optional_inputs_and_multiline_textareas() {
        let template = concat!(
            "{{input:module=auth}} ",
            "{{input?:ticket}} ",
            "{{input:filter=env=prod}} ",
            "{{textarea:code=fn main()}} ",
            "{{textarea?:notes}}"
        );
        assert_eq!(
            form_fields(template),
            vec![
                FormField::Input {
                    name: "module".into(),
                    default: Some("auth".into()),
                    optional: false,
                    multiline: false,
                },
                FormField::Input {
                    name: "ticket".into(),
                    default: None,
                    optional: true,
                    multiline: false,
                },
                FormField::Input {
                    name: "filter".into(),
                    default: Some("env=prod".into()),
                    optional: false,
                    multiline: false,
                },
                FormField::Input {
                    name: "code".into(),
                    default: Some("fn main()".into()),
                    optional: false,
                    multiline: true,
                },
                FormField::Input {
                    name: "notes".into(),
                    default: None,
                    optional: true,
                    multiline: true,
                },
            ]
        );
    }

    #[test]
    fn resolves_defaults_optional_and_textarea_tokens() {
        let values = FormValues::from([
            ("module".into(), "billing".into()),
            ("ticket".into(), String::new()),
            ("code".into(), "line 1\nline 2".into()),
        ]);
        assert_eq!(
            resolve_form(
                "Module: {{input:module=auth}}\nTicket: {{input?:ticket}}\nCode:\n{{textarea:code=default}}\n{{date}}",
                &values
            ),
            "Module: billing\nTicket: \nCode:\nline 1\nline 2\n{{date}}"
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
        let pt = form_labels(Lang::PtBr);
        let en = form_labels(Lang::En);
        assert_eq!(pt.cancel, "Cancelar");
        assert_eq!(en.cancel, "Cancel");
        assert_eq!(
            pt.primary_action(FormDelivery::SendDirectly),
            "Enviar direto"
        );
        assert_eq!(
            en.primary_action(FormDelivery::SendDirectly),
            "Send directly"
        );
        assert_eq!(
            pt.primary_action(FormDelivery::InsertComposer),
            "Inserir no composer"
        );
        assert_eq!(
            en.primary_action(FormDelivery::InsertComposer),
            "Insert in composer"
        );
        assert_eq!(
            pt.primary_action(FormDelivery::AppendDraft),
            "Anexar ao rascunho"
        );
        assert_eq!(
            en.primary_action(FormDelivery::AppendDraft),
            "Append to draft"
        );
    }

    #[test]
    fn form_delivery_maps_mode_and_append_state() {
        assert_eq!(
            form_delivery(DeliveryMode::Send, false),
            FormDelivery::SendDirectly
        );
        assert_eq!(
            form_delivery(DeliveryMode::Send, true),
            FormDelivery::AppendDraft
        );
        assert_eq!(
            form_delivery(DeliveryMode::Insert, false),
            FormDelivery::InsertComposer
        );
        assert_eq!(
            form_delivery(DeliveryMode::Insert, true),
            FormDelivery::AppendDraft
        );
    }

    #[test]
    fn build_preview_highlights_missing_required_and_runtime_placeholders() {
        let template = "Fix {{input:module}} ({{select:Priority=High,Low}})\nNotes: {{input?:notes}}\nClip: {{clipboard}}";
        let values = FormValues::from([
            ("Priority=High,Low".into(), "High".into()),
            ("notes".into(), String::new()),
        ]);
        let preview = build_preview(template, &values);
        assert_eq!(
            preview.text,
            "Fix {{input:module}} (High)\nNotes: \nClip: {{clipboard}}"
        );
        assert_eq!(preview.missing_ranges.len(), 1);
        assert_eq!(
            &preview.text[preview.missing_ranges[0].clone()],
            "{{input:module}}"
        );
        assert_eq!(preview.runtime_ranges.len(), 1);
        assert_eq!(
            &preview.text[preview.runtime_ranges[0].clone()],
            "{{clipboard}}"
        );

        let mut filled = values.clone();
        filled.insert("module".into(), "auth".into());
        let resolved = build_preview(template, &filled);
        assert_eq!(
            resolved.text,
            "Fix auth (High)\nNotes: \nClip: {{clipboard}}"
        );
        assert!(resolved.missing_ranges.is_empty());
        assert_eq!(resolved.runtime_ranges.len(), 1);
    }

    #[test]
    fn derives_context_hint_for_unnamed_legacy_selects() {
        let template = "Priority: {{select:High,Medium,Low}}\nTone: {{select:Brief,Detailed}}";
        assert_eq!(
            select_context_hint(template, "High,Medium,Low").as_deref(),
            Some("Priority")
        );
        assert_eq!(
            select_context_hint(template, "Brief,Detailed").as_deref(),
            Some("Tone")
        );

        let after_only = "{{select:A,B}} para o módulo";
        assert_eq!(
            select_context_hint(after_only, "A,B").as_deref(),
            Some("para o módulo")
        );

        let bare = "{{select:A,B}} {{select:C,D}}";
        assert_eq!(select_context_hint(bare, "A,B"), None);
        assert_eq!(select_context_hint(bare, "C,D"), None);
    }
}
