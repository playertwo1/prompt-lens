//! Núcleo portável do PromptLens.
//!
//! Sem dependência de `gpui` nem de crates Win32: tudo aqui é Rust puro e
//! testável sem interface gráfica.
//!
//! - [`context`]: motor de contexto (P1).
//! - [`prompts`], [`rules`], [`presets`]: motor de prompts fiel ao fork (P2.1).
//! - [`storage`], [`attachments`]: persistência local segura (P2.2).
//! - [`cli_runner`]: CLIs de assinatura (P2.4).
//! - [`providers`], [`fallback`], [`pipeline`]: provedores HTTP e cadeia de fallback (P2.5).
//! - [`quick`]: Quick Prompts, pastas e slots fixos 1–8 (P5).
//! - [`i18n`]: dicionário `PT-BR`/`EN` compilado no binário (P2.6).

pub mod accounts;
pub mod agent_session;
pub mod attachments;
pub mod autonomy;
pub mod cli_runner;
pub mod context;
pub mod error;
pub mod eval_structure;
pub mod fallback;
pub mod github_ops;
pub mod handoff;
pub mod i18n;
pub mod pipeline;
pub mod presets;
pub mod prompts;
pub mod providers;
pub mod quick;
pub mod quota;
pub mod routing;
pub mod rules;
pub mod runtime;
pub(crate) mod sha256;
pub mod storage;
pub mod stream;
pub mod swarm;
pub mod tools_mcp;
pub mod variables;
pub mod workspace_ops;

#[cfg(test)]
mod evals;
