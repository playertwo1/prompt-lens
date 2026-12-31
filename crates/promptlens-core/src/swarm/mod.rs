//! Colaboração entre agentes: Paralelo, Boost, Teamwork e Debate.
//!
//! - [`models`]: plano, papéis, contas e limites;
//! - [`plan`]: validação, equipe padrão e edição do plano;
//! - [`run`]: estado da execução e leitura de pareceres;
//! - [`codec`] e [`store`]: JSON versionado e arquivos no aparelho;
//! - [`agent`]: a única porta para o modelo;
//! - [`engine`]: uma execução; [`hub`]: todas elas e o plano em montagem;
//! - [`enhance`]: motor dinâmico que gera o prompt de enxame com IA, sem executar agentes.

pub mod advisor;
pub mod agent;
pub mod codec;
pub mod contracts;
pub mod engine;
pub mod enhance;
pub mod hub;
pub mod models;
pub mod pilots;
pub mod plan;
mod prompts;
pub mod routine;
pub mod run;
pub mod store;
pub mod templates;
pub mod variant;

#[cfg(test)]
mod tests;

pub use advisor::*;
pub use agent::{CompleterAgent, SwarmAgent, SwarmCall, SwarmCallError, call_profile};
pub use codec::Decoded;
pub use contracts::*;
pub use engine::{SwarmAccess, SwarmEngine, SwarmServices, SwarmSnapshot};
pub use enhance::{
    SwarmContextBlock, SwarmEnhanceError, SwarmEnhanceRequest, SwarmEnhanceResult,
    SwarmSelectionMode, build_swarm_enhance_prompt, enhance_with_swarm,
    parse_swarm_enhance_response, swarm_context_blocks, try_build_swarm_system_directive,
    try_build_swarm_system_directive_with_contracts,
};
pub use hub::{SwarmDraft, SwarmHub, SwarmStart};
pub use models::*;
pub use pilots::*;
pub use plan::*;
pub use routine::*;
pub use run::*;
pub use store::{SwarmFileStore, SwarmLoad, SwarmStore};
pub use templates::{
    SwarmContextNote, SwarmPromptDraft, SwarmPromptSpec, SwarmRenderMode, SwarmTarget,
    SwarmTemplateGroup, SwarmTemplateId, TeamworkPath, WorkerSlice, WorkspaceIsolation,
    all_swarm_template_specs, render_swarm_prompt, render_swarm_prompt_with_mode,
    sanitize_subagent_target, swarm_template_spec,
};
pub use variant::*;

/// `Debug` só com os campos listados: conteúdo da pessoa ou do modelo nunca chega a um log.
macro_rules! private_debug {
    ($type:ident { $($field:ident),* }) => {
        impl std::fmt::Debug for $type {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($type))
                    $(.field(stringify!($field), &self.$field))*
                    .finish_non_exhaustive()
            }
        }
    };
}
use private_debug;
