//! Roteiros guiados (Brainstorm, Grill Me, Questionário, Planejar e Revisar).
//!
//! - [`catalog`]: skills do app e importadas (`SKILL.md`).
//! - [`interview`]: registro das decisões e seu JSON versionado.
//! - [`protocol`]: prompt de sistema e leitura da resposta do modelo.
//! - [`session`]: ações da pessoa em uma conversa; diz quando chamar o modelo.
//! - [`export`]: Markdown e diferença por linha.
//! - [`enhance`]: motor dinâmico de geração/refinamento de prompts com Skills.
//! - [`origins`]: registro único de origem das instruções (S15).
//! - [`sections`]: personalização de seção por projeto (S16).

pub mod catalog;
pub mod enhance;
pub mod export;
pub mod interview;
pub mod origins;
pub mod protocol;
pub mod sections;
pub mod session;

use serde_json::Value;

/// Por que um JSON guardado não pôde ser lido. O original não é tocado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// Não é o formato esperado.
    Invalid,
    /// Gravado por uma versão mais nova: não sobrescreva.
    Future(u64),
}

fn versioned(text: &str, supported: u32) -> Result<Value, DecodeError> {
    let value: Value = serde_json::from_str(text).map_err(|_| DecodeError::Invalid)?;
    match value.get("schema").and_then(Value::as_u64) {
        Some(version) if version > u64::from(supported) => Err(DecodeError::Future(version)),
        Some(version) if version >= 1 => Ok(value),
        _ => Err(DecodeError::Invalid),
    }
}

/// Troca cada sequência de caracteres recusados por um `-`, apara e limita.
fn dashed(text: &str, keep: impl Fn(char) -> bool, max: usize) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in text.chars() {
        if keep(c) {
            if gap {
                out.push('-');
            }
            out.push(c);
        }
        gap = !keep(c);
    }
    if gap {
        out.push('-');
    }
    out.trim_matches('-').chars().take(max).collect()
}
