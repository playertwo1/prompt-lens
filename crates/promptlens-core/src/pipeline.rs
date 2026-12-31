//! "Melhorar" ponta a ponta sem UI: prompt montado → cadeia de fallback → saída limpa.

use crate::context::CancellationToken;
use crate::error::{ErrorCode, LlmError};
use crate::fallback::{
    Attempt, ChainOptions, ChainProfile, Completer, CompletionRequest, StreamSender, Telemetry,
    run_chain,
};
use crate::prompts::{EnhanceInput, finish_continuation_output, finish_output};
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
        history: Vec::new(),
        user: input.user.clone(),
        images: attachments.images.clone(),
        image_paths: attachments.image_paths.clone(),
    };
    let outcome = run_chain(chain, completer, &req, opts, cancel, telemetry, stream).await;
    match outcome.result {
        Ok(success) => {
            let finished = match input.continuation_prefix.as_deref() {
                Some(prefix) => finish_continuation_output(
                    prefix,
                    &success.text,
                    input.active_command.as_deref(),
                ),
                None => finish_output(&success.text, input.active_command.as_deref()),
            };
            match finished {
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
            }
        }
        Err(error) => Err(EnhanceError {
            error,
            attempts: outcome.attempts,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{CapKind, Capability, ContextBlock, Item};
    use crate::fallback::CompletionOutput;
    use crate::presets::{Profile, ProviderKind};
    use crate::prompts::{EnhanceParams, build_enhance_input};
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Mutex as StdMutex;

    struct CaptureCompleter {
        response: String,
        seen_users: StdMutex<Vec<String>>,
    }

    impl Completer for CaptureCompleter {
        fn complete<'a>(
            &'a self,
            _profile: &'a Profile,
            _key: Option<&'a str>,
            req: &'a CompletionRequest,
            _limit: std::time::Duration,
            _cancel: &'a CancellationToken,
            _stream: Option<&'a StreamSender>,
        ) -> Pin<Box<dyn Future<Output = Result<CompletionOutput, LlmError>> + Send + 'a>> {
            self.seen_users.lock().unwrap().push(req.user.clone());
            let text = self.response.clone();
            Box::pin(async move {
                Ok(CompletionOutput {
                    text,
                    truncated: false,
                })
            })
        }
    }

    fn test_chain() -> Vec<ChainProfile> {
        vec![ChainProfile {
            profile: Profile {
                id: "p1".into(),
                label: "Test".into(),
                preset: "openai".into(),
                provider: ProviderKind::OpenAi,
                model: "gpt-4o".into(),
                base_url: "https://api.openai.com/v1".into(),
                command: String::new(),
                custom_args: String::new(),
                enabled: true,
                max_tokens: 1024,
                effort: None,
            },
            key: Some("sk-test".into()),
        }]
    }

    #[tokio::test]
    async fn run_enhance_stitches_continuation_suffix_without_duplicating_command() {
        let ctx = ContextBlock {
            items: vec![Item::new("stack", "stack", "Stack", "Rust".into())],
            capabilities: vec![Capability {
                kind: CapKind::Skill,
                name: "tdd".into(),
                trigger: "/tdd".into(),
                declared_name: None,
                argument_hint: None,
                scope: String::new(),
                description: String::new(),
                path: ".claude/skills/tdd/SKILL.md".into(),
                priority: 0,
                personal: false,
            }],
            ..Default::default()
        };
        let mut params = EnhanceParams::new("/tdd fix login timeout", &ctx);
        params.prior_result = Some("/tdd ## Goal\nFix login timeout when token expires");
        params.continuation = true;
        let input = build_enhance_input(&params);
        assert_eq!(input.active_command.as_deref(), Some("/tdd"));
        assert_eq!(
            input.continuation_prefix.as_deref(),
            Some("/tdd ## Goal\nFix login timeout when token expires")
        );

        let completer = CaptureCompleter {
            response: "when token expires.\n\n## Verification\n- Run cargo test".into(),
            seen_users: StdMutex::new(Vec::new()),
        };
        let out = run_enhance(
            &input,
            &test_chain(),
            &completer,
            &Attachments::default(),
            &ChainOptions::default(),
            &CancellationToken::new(),
            None,
            None,
        )
        .await
        .expect("continuation should succeed");

        assert_eq!(
            out.text,
            "/tdd ## Goal\nFix login timeout when token expires.\n\n## Verification\n- Run cargo test"
        );
        assert_eq!(out.text.matches("/tdd").count(), 1);
        let seen = completer.seen_users.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains("<previous_prompt>"));
        assert!(seen[0].contains("output only the missing remainder"));
    }
}
