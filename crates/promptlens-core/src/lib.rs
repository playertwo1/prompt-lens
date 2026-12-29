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
pub mod agent_chat;
pub mod agent_hub;
pub mod agent_session;
pub mod attachments;
pub mod autonomy;
pub mod clarify;
pub mod cli_runner;
pub mod context;
pub mod context_arch;
pub mod context_audit;
pub mod context_handoff;
pub mod context_journey_qa;
pub mod context_map;
pub mod context_premortem;
pub mod context_readiness;
pub mod context_retrospective;
pub mod context_routine;
pub mod context_validity;
pub mod error;
pub mod eval_judge;
pub mod eval_lab;
pub mod eval_live;
pub mod eval_structure;
pub mod fallback;
pub mod fidelity;
pub mod handoff;
pub mod i18n;
pub mod pipeline;
pub mod presets;
pub mod prompts;
pub mod providers;
pub mod quick;
pub mod quick_context;
pub mod quota;
pub mod remote;
pub mod rules;
pub mod runtime;
pub mod scope;
pub mod skills;
pub mod storage;
pub mod stream;
pub mod swarm;
pub mod tokens;
pub mod tools_mcp;
pub mod trigger_expander;
pub mod variables;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

#[cfg(test)]
mod evals;
