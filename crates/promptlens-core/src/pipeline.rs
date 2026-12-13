//! "Melhorar" ponta a ponta sem UI: prompt montado → cadeia de fallback → saída limpa.

use crate::context::CancellationToken;
use crate::error::{ErrorCode, LlmError};
use crate::fallback::{
    Attempt, ChainOptions, ChainProfile, Completer, CompletionRequest, StreamSender, Telemetry,
    run_chain,
};
use crate::prompts::{EnhanceInput, finish_output};
use crate::providers::ImageData;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq)]
pub struct EnhanceOutput {
    pub text: String,
    /// `true` quando o provedor atingiu o limite de tokens e o texto parcial foi preservado.
    pub truncated: bool,
    /// `None` quando o prompt era só um comando e nenhum modelo foi chamado.
    pub profile_id: Option<String>,
    pub model: Option<String>,
    pub bypassed: bool,
    pub attempts: Vec<Attempt>,
    pub ms: u64,
}

#[derive(Debug, Clone)]
pub struct EnhanceError {
    pub error: LlmError,
    pub attempts: Vec<Attempt>,
}

/// Anexos por modelo: `data` (base64) para APIs e caminhos para o Codex.
#[derive(Debug, Clone, Default)]
pub struct Attachments {
    pub images: Vec<ImageData>,
    pub image_paths: Vec<String>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "Pipeline recebe entradas, cadeia, anexos, opções, cancelamento, telemetria e canal de streaming."
)]
pub async fn run_enhance(
    input: &EnhanceInput,
    chain: &[ChainProfile],
    completer: &dyn Completer,
    attachments: &Attachments,
    opts: &ChainOptions,
    cancel: &CancellationToken,
    telemetry: Option<&Mutex<Telemetry>>,
    stream: Option<&StreamSender>,
) -> Result<EnhanceOutput, EnhanceError> {
    if let Some(text) = &input.bypass {
        return Ok(EnhanceOutput {
            text: text.clone(),
            truncated: false,
            profile_id: None,
            model: None,
            bypassed: true,
            attempts: Vec::new(),
            ms: 0,
        });
    }
    let req = CompletionRequest {
        system: input.system.clone(),
        user: input.user.clone(),
        images: attachments.images.clone(),
        image_paths: attachments.image_paths.clone(),
    };
    let outcome = run_chain(chain, completer, &req, opts, cancel, telemetry, stream).await;
    match outcome.result {
        Ok(success) => match finish_output(&success.text, input.active_command.as_deref()) {
            Some(text) => Ok(EnhanceOutput {
                text,
                truncated: success.truncated,
                profile_id: Some(success.profile_id),
                model: Some(success.model),
                bypassed: false,
                attempts: outcome.attempts,
                ms: success.ms,
            }),
            None => Err(EnhanceError {
                error: LlmError::new(ErrorCode::ActionFailed, "error.empty_answer"),
                attempts: outcome.attempts,
            }),
        },
        Err(error) => Err(EnhanceError {
            error,
            attempts: outcome.attempts,
        }),
    }
}
