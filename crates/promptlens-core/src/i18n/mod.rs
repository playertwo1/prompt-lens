//! Dicionário `PT-BR` e `EN` compilado no binário (nenhum arquivo é lido em tempo de execução).
//!
//! As duas tabelas têm de ter exatamente as mesmas chaves e os mesmos `{marcadores}`; os testes
//! garantem a paridade de 100%. Chave ausente devolve a própria chave (nunca quebra a UI).

mod en;
mod pt_br;

use crate::error::LlmError;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    PtBr,
    En,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::PtBr, Lang::En];

    /// `pt-BR`, `pt_br`, `pt` → PT-BR; `en`, `en-US`... → EN. Qualquer outro valor cai em PT-BR.
    pub fn from_tag(tag: &str) -> Lang {
        let t = tag.trim().to_lowercase().replace('_', "-");
        if t == "en" || t.starts_with("en-") {
            Lang::En
        } else {
            Lang::PtBr
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Lang::PtBr => "pt-BR",
            Lang::En => "en",
        }
    }

    #[cfg(test)]
    fn table(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Lang::PtBr => pt_br::ENTRIES,
            Lang::En => en::ENTRIES,
        }
    }
}

static PT: LazyLock<HashMap<&'static str, &'static str>> =
    LazyLock::new(|| pt_br::ENTRIES.iter().copied().collect());
static EN: LazyLock<HashMap<&'static str, &'static str>> =
    LazyLock::new(|| en::ENTRIES.iter().copied().collect());

fn map(lang: Lang) -> &'static HashMap<&'static str, &'static str> {
    match lang {
        Lang::PtBr => &PT,
        Lang::En => &EN,
    }
}

/// Texto da chave no idioma. Chave desconhecida volta como está.
pub fn t(lang: Lang, key: &str) -> &str {
    map(lang).get(key).copied().unwrap_or(key)
}

/// Como [`t`], trocando `{nome}` pelos valores de `args`.
pub fn tr(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    let mut text = t(lang, key).to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

pub fn has_key(key: &str) -> bool {
    PT.contains_key(key) && EN.contains_key(key)
}

/// Todas as chaves (ordem do dicionário EN).
pub fn keys() -> impl Iterator<Item = &'static str> {
    en::ENTRIES.iter().map(|(k, _)| *k)
}

/// Mensagem de erro traduzida, com o detalhe do provedor/CLI no fim quando houver.
pub fn error_text(lang: Lang, e: &LlmError) -> String {
    let used_wait_in_base = e.message == "error.http_rate_limited" && e.retry_after_secs.is_some();
    let base = if let Some(secs) = e.retry_after_secs.filter(|_| used_wait_in_base) {
        tr(
            lang,
            "error.http_rate_limited_wait",
            &[("secs", &secs.to_string())],
        )
    } else {
        t(lang, &e.message).to_string()
    };
    let wait_hint = e
        .retry_after_secs
        .filter(|_| !used_wait_in_base)
        .map(|secs| tr(lang, "error.wait_secs", &[("secs", &secs.to_string())]));
    let prefix = match (e.status, wait_hint) {
        (Some(s), Some(w)) => Some(format!("{s} · {w}")),
        (Some(s), None) => Some(s.to_string()),
        (None, Some(w)) => Some(w),
        (None, None) => None,
    };
    match (&e.detail, prefix) {
        (Some(d), Some(p)) => format!("{base} ({p}: {d})"),
        (Some(d), None) => format!("{base} ({d})"),
        (None, Some(p)) => format!("{base} ({p})"),
        (None, None) => base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use std::collections::BTreeSet;

    fn placeholders(text: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let Some(len) = rest[start..].find('}') else {
                break;
            };
            out.insert(rest[start + 1..start + len].to_string());
            rest = &rest[start + len + 1..];
        }
        out
    }

    #[test]
    fn both_dictionaries_have_exactly_the_same_keys() {
        let en: BTreeSet<&str> = en::ENTRIES.iter().map(|(k, _)| *k).collect();
        let pt: BTreeSet<&str> = pt_br::ENTRIES.iter().map(|(k, _)| *k).collect();
        let only_en: Vec<_> = en.difference(&pt).collect();
        let only_pt: Vec<_> = pt.difference(&en).collect();
        assert!(only_en.is_empty(), "faltam em PT-BR: {only_en:?}");
        assert!(only_pt.is_empty(), "faltam em EN: {only_pt:?}");
        assert_eq!(en.len(), pt.len());
        assert!(en.len() >= 100, "dicionário completo: {} chaves", en.len());
    }

    #[test]
    fn no_duplicate_keys_in_either_table() {
        for lang in Lang::ALL {
            let table = lang.table();
            let unique: BTreeSet<&str> = table.iter().map(|(k, _)| *k).collect();
            assert_eq!(unique.len(), table.len(), "chaves repetidas em {lang:?}");
        }
    }

    #[test]
    fn every_translation_is_filled_and_keeps_the_same_placeholders() {
        for (key, en_text) in en::ENTRIES {
            let pt_text = t(Lang::PtBr, key);
            assert!(!en_text.trim().is_empty(), "EN vazio: {key}");
            assert!(!pt_text.trim().is_empty(), "PT-BR vazio: {key}");
            assert_ne!(pt_text, *key, "PT-BR sem tradução: {key}");
            assert_eq!(
                placeholders(en_text),
                placeholders(pt_text),
                "marcadores diferentes em {key}"
            );
        }
    }

    #[test]
    fn keys_are_well_formed_lowercase_dotted_identifiers() {
        for key in keys() {
            assert!(key.split('.').count() >= 2, "{key}");
            assert!(
                key.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_'),
                "{key}"
            );
        }
    }

    #[test]
    fn every_error_and_note_key_used_by_the_core_is_translated() {
        // chaves emitidas por providers, cli_runner, fallback, pipeline e context
        let used = [
            "error.https_only",
            "error.key_in_url",
            "error.invalid_url",
            "error.no_key",
            "error.no_key_env",
            "error.refused",
            "error.cut_off",
            "error.empty_answer",
            "error.http",
            "error.http_auth",
            "error.http_not_found",
            "error.http_rate_limited",
            "error.http_rate_limited_wait",
            "error.http_server",
            "error.connection_refused",
            "error.wait_secs",
            "error.class_timeout",
            "error.class_rate_limited",
            "error.class_server",
            "error.class_auth",
            "error.class_cancelled",
            "error.class_other",
            "error.network",
            "error.bad_response",
            "error.model_timeout",
            "error.cancelled",
            "error.no_model_ran",
            "error.not_api_profile",
            "error.not_cli_profile",
            "error.cli_empty",
            "error.cli_sign_in",
            "error.cli_failed",
            "error.cli_not_found",
            "error.cli_unsafe_arg",
            "note.command_only",
            "note.project_files_off",
            "note.no_project",
        ];
        for key in used {
            assert!(has_key(key), "sem tradução: {key}");
        }
    }

    #[test]
    fn style_and_structure_labels_cover_the_engine() {
        for s in crate::prompts::Style::ALL {
            assert!(has_key(&format!("style.{}", s.as_str())), "{}", s.as_str());
        }
        for s in crate::rules::built_in_structures() {
            assert!(has_key(&format!("structure.{}", s.id)), "{}", s.id);
        }
        assert_eq!(
            t(Lang::En, "style.detailed"),
            crate::prompts::Style::Detailed.label()
        );
        assert_eq!(t(Lang::En, "structure.spec"), "Feature spec (SDD)");
        for lvl in ["off", "basic", "standard", "deep", "max"] {
            assert!(has_key(&format!("context.level.{lvl}")), "{lvl}");
        }
    }

    #[test]
    fn lookup_and_interpolation() {
        assert_eq!(t(Lang::En, "nav.history"), "History");
        assert_eq!(t(Lang::PtBr, "nav.history"), "Histórico");
        assert_eq!(t(Lang::En, "no.such.key"), "no.such.key");
        assert_eq!(
            tr(
                Lang::En,
                "improve.used_model",
                &[("model", "gpt-4.1-mini"), ("ms", "812")]
            ),
            "Model: gpt-4.1-mini (812 ms)"
        );
        assert_eq!(
            tr(
                Lang::PtBr,
                "context.attach_limit",
                &[("max", "4"), ("mb", "5")]
            ),
            "Até 4 imagens, 5 MB cada"
        );
        assert_eq!(
            tr(Lang::En, "history.no_results", &[("query", "login")]),
            "No results for “login”"
        );
    }

    #[test]
    fn language_tags() {
        assert_eq!(Lang::from_tag("pt-BR"), Lang::PtBr);
        assert_eq!(Lang::from_tag("pt_br"), Lang::PtBr);
        assert_eq!(Lang::from_tag("EN-us"), Lang::En);
        assert_eq!(Lang::from_tag("en"), Lang::En);
        assert_eq!(Lang::from_tag("fr"), Lang::PtBr);
        assert_eq!(Lang::En.tag(), "en");
        assert_eq!(Lang::default(), Lang::PtBr);
    }

    #[test]
    fn error_text_adds_status_and_detail() {
        let e = LlmError::new(ErrorCode::RateLimited, "error.http")
            .with_status(429)
            .with_detail("quota");
        assert_eq!(
            error_text(Lang::En, &e),
            "The provider returned an error. (429: quota)"
        );
        assert_eq!(
            error_text(
                Lang::PtBr,
                &LlmError::new(ErrorCode::Timeout, "error.model_timeout")
            ),
            "O modelo demorou demais para responder."
        );
        assert_eq!(
            error_text(
                Lang::En,
                &LlmError::new(ErrorCode::ActionFailed, "error.unknown_key")
            ),
            "error.unknown_key"
        );
    }

    #[test]
    fn error_text_formats_rate_limit_wait_and_status_guidance() {
        let rate = LlmError::new(ErrorCode::RateLimited, "error.http_rate_limited")
            .with_status(429)
            .with_retry_after_secs(15)
            .with_detail("quota exceeded");
        assert_eq!(
            error_text(Lang::En, &rate),
            "Rate limit reached. Wait 15s or switch models. (429: quota exceeded)"
        );
        assert_eq!(
            error_text(Lang::PtBr, &rate),
            "Limite de requisições atingido. Aguarde 15s ou troque de modelo. (429: quota exceeded)"
        );

        let auth = LlmError::new(ErrorCode::ActionFailed, "error.http_auth").with_status(401);
        assert_eq!(
            error_text(Lang::En, &auth),
            "Invalid or expired API key. (401)"
        );

        let refused = LlmError::new(ErrorCode::Unavailable, "error.connection_refused");
        assert_eq!(
            error_text(Lang::PtBr, &refused),
            "Conexão recusada. Verifique se o servidor local está em execução e acessível."
        );
    }
}
