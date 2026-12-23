//! A única porta do enxame para um modelo e a implementação sobre [`Completer`].

use super::models::AccountRef;
use super::private_debug;
use crate::context::CancellationToken;
use crate::error::{ErrorCode, LlmError};
use crate::fallback::{
    BoxFuture, ChainOptions, ChainProfile, Completer, CompletionRequest, run_chain,
};
use crate::presets::ProviderKind;
use crate::stream::{StreamEvent, stream_channel};
use std::sync::Arc;
use std::time::Duration;

/// Um pedido a um modelo, já mascarado.
#[derive(Clone, PartialEq, Eq)]
pub struct SwarmCall {
    pub request_id: String,
    pub run_id: String,
    pub account: AccountRef,
    pub model_id: String,
    pub effort: Option<String>,
    pub system: String,
    pub message: String,
}
private_debug!(SwarmCall {
    request_id,
    run_id,
    model_id
});

/// Falha classificada de uma chamada, sem o texto do provedor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwarmCallError {
    ReauthRequired,
    Forbidden,
    UsageLimit,
    /// Nada chegou a ser enviado.
    Offline,
    ServiceUnavailable,
    AccountUnavailable,
    ModelUnavailable,
    Refused,
    OutputLimit,
    RequestTooLarge,
    /// Enviada sem resposta confirmada: vira resultado desconhecido e nunca é repetida sozinha.
    OutcomeUnknown,
    Unexpected,
}

impl SwarmCallError {
    /// Chave estável gravada em `last_failure`, que a interface traduz.
    pub fn key(self) -> &'static str {
        match self {
            Self::ReauthRequired => "reauth",
            Self::Forbidden => "forbidden",
            Self::UsageLimit => "usage_limit",
            Self::Offline => "offline",
            Self::ServiceUnavailable => "service_unavailable",
            Self::AccountUnavailable => "account_unavailable",
            Self::ModelUnavailable => "model_unavailable",
            Self::Refused => "refused",
            Self::OutputLimit => "output_limit",
            Self::RequestTooLarge => "request_too_large",
            Self::OutcomeUnknown => "outcome_unknown",
            Self::Unexpected => "unexpected",
        }
    }
}

/// Chama exatamente a conta e o modelo pedidos, sem substituto.
pub trait SwarmAgent: Send + Sync {
    /// Devolve o texto completo. `partial` recebe cada trecho novo; `cancel` pede o fim da chamada.
    fn call<'a>(
        &'a self,
        call: &'a SwarmCall,
        cancel: &'a CancellationToken,
        partial: &'a (dyn Fn(&str) + Send + Sync),
    ) -> BoxFuture<'a, Result<String, SwarmCallError>>;
}

/// Acha o perfil, com a chave, de uma conta. Pode bloquear (cofre do sistema): roda fora do executor.
pub type ProfileLookup = Arc<dyn Fn(&AccountRef) -> Option<ChainProfile> + Send + Sync>;

/// [`SwarmAgent`] sobre os provedores do app. Em [`AccountRef::account`] vai o id do perfil.
pub struct CompleterAgent {
    completer: Arc<dyn Completer>,
    lookup: ProfileLookup,
    timeout: Duration,
}

impl CompleterAgent {
    /// `timeout` é o tempo máximo de cada chamada.
    pub fn new(completer: Arc<dyn Completer>, lookup: ProfileLookup, timeout: Duration) -> Self {
        Self {
            completer,
            lookup,
            timeout,
        }
    }

    async fn profile(&self, call: &SwarmCall) -> Result<ChainProfile, SwarmCallError> {
        let (lookup, account) = (Arc::clone(&self.lookup), call.account.clone());
        let mut entry = tokio::task::spawn_blocking(move || lookup(&account))
            .await
            .ok()
            .flatten()
            .filter(|e| e.profile.id == call.account.account && e.profile.enabled)
            .ok_or(SwarmCallError::AccountUnavailable)?;
        // Modelo vazio em provedor HTTP cairia no padrão do preset, que a pessoa não escolheu.
        if call.model_id.trim().is_empty() && entry.profile.provider != ProviderKind::Cli {
            return Err(SwarmCallError::ModelUnavailable);
        }
        entry.profile.model.clone_from(&call.model_id);
        if call.effort.is_some() {
            entry.profile.effort.clone_from(&call.effort);
        }
        Ok(entry)
    }
}

/// Chama um perfil, sem trocar de modelo nem repetir. Serve à conversa e ao enxame.
pub async fn call_profile(
    completer: &dyn Completer,
    entry: &ChainProfile,
    request: &CompletionRequest,
    timeout: Duration,
    cancel: &CancellationToken,
    partial: &(dyn Fn(&str) + Send + Sync),
) -> Result<String, SwarmCallError> {
    let options = ChainOptions {
        timeout,
        ..ChainOptions::default()
    };
    let (sender, mut events) = stream_channel();
    // Um perfil só: não há para onde a cadeia trocar.
    let chain = run_chain(
        std::slice::from_ref(entry),
        completer,
        request,
        &options,
        cancel,
        None,
        Some(&sender),
    );
    tokio::pin!(chain);
    let outcome = loop {
        tokio::select! {
            biased;
            Some(event) = events.recv() => {
                if let StreamEvent::Delta(text) = event {
                    partial(&text);
                }
            }
            outcome = &mut chain => break outcome,
        }
    };
    // O fim pode chegar junto com o último trecho.
    while let Ok(event) = events.try_recv() {
        if let StreamEvent::Delta(text) = event {
            partial(&text);
        }
    }
    match outcome.result {
        Ok(done) if done.truncated => Err(SwarmCallError::OutputLimit),
        Ok(done) => Ok(done.text),
        Err(error) => Err(classify(&error)),
    }
}

impl SwarmAgent for CompleterAgent {
    fn call<'a>(
        &'a self,
        call: &'a SwarmCall,
        cancel: &'a CancellationToken,
        partial: &'a (dyn Fn(&str) + Send + Sync),
    ) -> BoxFuture<'a, Result<String, SwarmCallError>> {
        Box::pin(async move {
            let entry = self.profile(call).await?;
            let request = CompletionRequest {
                system: call.system.clone(),
                user: call.message.clone(),
                ..CompletionRequest::default()
            };
            call_profile(
                self.completer.as_ref(),
                &entry,
                &request,
                self.timeout,
                cancel,
                partial,
            )
            .await
        })
    }
}

/// Na dúvida entre "não saiu" e "saiu sem resposta", o resultado é desconhecido.
fn classify(error: &LlmError) -> SwarmCallError {
    use SwarmCallError as E;
    match error.message.as_str() {
        "error.no_key" | "error.cli_sign_in" => return E::ReauthRequired,
        "error.refused" => return E::Refused,
        "error.cut_off" => return E::OutputLimit,
        "error.connection_refused" => return E::Offline,
        "error.cli_not_found" => return E::AccountUnavailable,
        "error.bad_response" | "error.network" => return E::OutcomeUnknown,
        _ => {}
    }
    match error.status {
        Some(401) => E::ReauthRequired,
        Some(402 | 403) => E::Forbidden,
        Some(404) => E::ModelUnavailable,
        Some(408) => E::OutcomeUnknown,
        Some(413) => E::RequestTooLarge,
        Some(429) => E::UsageLimit,
        Some(500..) => E::ServiceUnavailable,
        _ => match error.code {
            ErrorCode::RateLimited => E::UsageLimit,
            ErrorCode::Timeout | ErrorCode::Cancelled => E::OutcomeUnknown,
            ErrorCode::Unavailable => E::ServiceUnavailable,
            ErrorCode::InvalidParams | ErrorCode::ActionFailed => E::Unexpected,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fallback::CompletionOutput;
    use crate::presets::Profile;
    use crate::stream::StreamSender;
    use std::sync::Mutex;

    struct Fake {
        reply: Result<CompletionOutput, LlmError>,
        seen: Mutex<Vec<(String, String)>>,
    }

    impl Completer for Fake {
        fn complete<'a>(
            &'a self,
            profile: &'a Profile,
            _key: Option<&'a str>,
            _req: &'a CompletionRequest,
            _limit: Duration,
            _cancel: &'a CancellationToken,
            stream: Option<&'a StreamSender>,
        ) -> BoxFuture<'a, Result<CompletionOutput, LlmError>> {
            Box::pin(async move {
                let seen = (profile.id.clone(), profile.model.clone());
                self.seen.lock().unwrap().push(seen);
                stream
                    .unwrap()
                    .send(StreamEvent::Delta("par".into()))
                    .unwrap();
                self.reply.clone()
            })
        }
    }

    async fn call(
        reply: Result<CompletionOutput, LlmError>,
        model: &str,
        known: bool,
    ) -> (
        Result<String, SwarmCallError>,
        Vec<(String, String)>,
        String,
    ) {
        let fake = Arc::new(Fake {
            reply,
            seen: Mutex::default(),
        });
        let lookup: ProfileLookup = Arc::new(move |account| {
            known.then(|| ChainProfile {
                profile: Profile::from_preset(&account.account, "openai"),
                key: Some("k".into()),
            })
        });
        let agent = CompleterAgent::new(fake.clone(), lookup, Duration::from_secs(30));
        let request = SwarmCall {
            request_id: "r".into(),
            run_id: "e".into(),
            account: AccountRef {
                provider: "openai".into(),
                account: "perfil-1".into(),
                organization: None,
            },
            model_id: model.into(),
            effort: None,
            system: "SEGREDO".into(),
            message: "SEGREDO".into(),
        };
        assert!(!format!("{request:?}").contains("SEGREDO"));
        let partial = Mutex::new(String::new());
        let result = agent
            .call(&request, &CancellationToken::new(), &|t| {
                partial.lock().unwrap().push_str(t);
            })
            .await;
        let seen = fake.seen.lock().unwrap().clone();
        (result, seen, partial.into_inner().unwrap())
    }

    #[tokio::test]
    async fn uses_exactly_the_requested_account_and_model() {
        let (result, seen, partial) =
            call(Ok(CompletionOutput::complete("ok")), "modelo-x", true).await;
        assert_eq!(result.as_deref(), Ok("ok"));
        assert_eq!(seen, [("perfil-1".to_string(), "modelo-x".to_string())]);
        assert_eq!(partial, "par");
    }

    #[tokio::test]
    async fn missing_account_or_model_is_never_replaced() {
        let ok = || Ok(CompletionOutput::complete("ok"));
        let (result, seen, _) = call(ok(), "modelo-x", false).await;
        assert_eq!(result, Err(SwarmCallError::AccountUnavailable));
        assert!(seen.is_empty());
        let (result, seen, _) = call(ok(), " ", true).await;
        assert_eq!(result, Err(SwarmCallError::ModelUnavailable));
        assert!(seen.is_empty());
    }

    #[tokio::test]
    async fn failures_are_classified_and_never_retried() {
        let http =
            |status| LlmError::new(ErrorCode::ActionFailed, "error.http").with_status(status);
        for (error, expected) in [
            (http(401), SwarmCallError::ReauthRequired),
            (http(403), SwarmCallError::Forbidden),
            (http(404), SwarmCallError::ModelUnavailable),
            (http(413), SwarmCallError::RequestTooLarge),
            (http(429), SwarmCallError::UsageLimit),
            (http(503), SwarmCallError::ServiceUnavailable),
            (
                LlmError::new(ErrorCode::Timeout, "x"),
                SwarmCallError::OutcomeUnknown,
            ),
            (
                LlmError::new(ErrorCode::Unavailable, "error.network"),
                SwarmCallError::OutcomeUnknown,
            ),
            (
                LlmError::new(ErrorCode::Unavailable, "error.connection_refused"),
                SwarmCallError::Offline,
            ),
        ] {
            let (result, seen, _) = call(Err(error), "m", true).await;
            assert_eq!(result, Err(expected));
            assert_eq!(seen.len(), 1);
        }
        let (result, ..) = call(Ok(CompletionOutput::truncated("meio")), "m", true).await;
        assert_eq!(result, Err(SwarmCallError::OutputLimit));
    }
}
