//! Avaliador ao vivo em lote para casos de [`EvalCase`] usando [`crate::pipeline::run_enhance`]
//! e [`crate::fallback::Completer`] com concorrência limitada e cancelamento imediato.

use crate::context::CancellationToken;
use crate::error::ErrorCode;
use crate::eval_structure::{
    EvalCase, EvalContext, OutputAssertionReport, assemble_eval_prompt, evaluate_output_assertions,
};
use crate::fallback::{ChainOptions, ChainProfile, Completer};
use crate::pipeline::{Attachments, run_enhance};
use crate::prompts::EnhanceInput;
use crate::rules::Structure;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Instant;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// Concorrência padrão de chamadas ao vivo em lote.
pub const DEFAULT_LIVE_EVAL_CONCURRENCY: usize = 3;
/// Limite superior de concorrência para proteger provedores contra rate limits.
pub const MAX_LIVE_EVAL_CONCURRENCY: usize = 16;
/// Tamanho padrão da prévia de saída bruta no relatório.
pub const DEFAULT_OUTPUT_PREVIEW_CHARS: usize = 240;

/// Opções de execução para avaliação ao vivo em lote.
#[derive(Debug, Clone)]
pub struct LiveEvalOptions {
    pub max_concurrency: usize,
    pub chain_options: ChainOptions,
    pub output_preview_chars: usize,
}

impl Default for LiveEvalOptions {
    fn default() -> Self {
        Self {
            max_concurrency: DEFAULT_LIVE_EVAL_CONCURRENCY,
            chain_options: ChainOptions::default(),
            output_preview_chars: DEFAULT_OUTPUT_PREVIEW_CHARS,
        }
    }
}

impl LiveEvalOptions {
    pub fn effective_concurrency(&self) -> usize {
        self.max_concurrency.clamp(1, MAX_LIVE_EVAL_CONCURRENCY)
    }
}

/// Evento incremental de progresso emitido durante uma execução em lote ao vivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveEvalProgress {
    pub completed: usize,
    pub total: usize,
    pub structure_id: String,
    pub case_id: String,
}

/// Resultado da execução ao vivo e das asserções determinísticas para um único [`EvalCase`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCaseResult {
    pub case_id: String,
    pub case_label: String,
    pub request: String,
    pub language_code: String,
    pub raw_output_preview: String,
    pub output_chars: usize,
    pub latency_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub truncated: bool,
    pub assertions: OutputAssertionReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub cancelled: bool,
}

impl LiveCaseResult {
    /// `true` quando o provedor respondeu sem erro, não foi cancelado e todas as asserções passaram.
    pub fn passed(&self) -> bool {
        !self.cancelled && self.error.is_none() && self.assertions.passed()
    }
}

/// Relatório estruturado de uma avaliação ao vivo em lote para uma [`Structure`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveStructureEvalReport {
    pub structure_id: String,
    pub structure_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_label: Option<String>,
    pub cases: Vec<LiveCaseResult>,
    pub cancelled: bool,
    pub total_latency_ms: u64,
}

impl LiveStructureEvalReport {
    /// `true` quando não foi cancelado, há ao menos um caso avaliado e todos passaram.
    pub fn passed(&self) -> bool {
        !self.cancelled && !self.cases.is_empty() && self.cases.iter().all(LiveCaseResult::passed)
    }

    pub fn passed_cases_count(&self) -> usize {
        self.cases.iter().filter(|c| c.passed()).count()
    }

    pub fn failed_cases_count(&self) -> usize {
        self.cases.iter().filter(|c| !c.passed()).count()
    }

    /// Taxa de aprovação agregada em percentual (`0.0..=100.0`).
    pub fn pass_rate(&self) -> f64 {
        if self.cases.is_empty() {
            return 0.0;
        }
        (self.passed_cases_count() as f64 * 100.0) / (self.cases.len() as f64)
    }

    /// Latência média (ms) entre os casos que receberam resposta.
    pub fn avg_latency_ms(&self) -> u64 {
        let measured: Vec<u64> = self
            .cases
            .iter()
            .filter(|c| !c.cancelled && c.error.is_none())
            .map(|c| c.latency_ms)
            .collect();
        if measured.is_empty() {
            return 0;
        }
        measured.iter().sum::<u64>() / (measured.len() as u64)
    }
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut chars = text.chars();
    let preview: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

/// Monta o [`EnhanceInput`] e o código de idioma resolvido para um [`EvalCase`].
pub fn build_live_enhance_input(
    structure: &Structure,
    case: &EvalCase,
    ctx: &EvalContext,
) -> (EnhanceInput, String) {
    let assembled = assemble_eval_prompt(structure, case, ctx);
    let bypass = if assembled.request_body.trim().is_empty() {
        assembled.active_command.clone()
    } else {
        None
    };

    (
        EnhanceInput {
            system: assembled.system,
            user: assembled.user,
            active_command: assembled.active_command,
            request: assembled.request_body,
            bypass,
            continuation_prefix: None,
            command_collision: None,
        },
        assembled.resolved_lang_code,
    )
}

fn cancelled_case_result(case: &EvalCase, language_code: String) -> LiveCaseResult {
    LiveCaseResult {
        case_id: case.id.clone(),
        case_label: case.display_label().to_string(),
        request: case.request.clone(),
        language_code,
        raw_output_preview: String::new(),
        output_chars: 0,
        latency_ms: 0,
        profile_id: None,
        model: None,
        truncated: false,
        assertions: OutputAssertionReport::default(),
        error: Some("cancelled".to_string()),
        cancelled: true,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Executor interno compartilha semáforo, contador de progresso e token de cancelamento entre casos."
)]
async fn evaluate_structure_live_with_shared(
    structure: &Structure,
    cases: &[EvalCase],
    ctx: &EvalContext,
    chain: &[ChainProfile],
    completer: Arc<dyn Completer>,
    opts: &LiveEvalOptions,
    cancel: &CancellationToken,
    semaphore: Arc<Semaphore>,
    completed_counter: Arc<AtomicUsize>,
    total_cases: usize,
    progress: Option<mpsc::Sender<LiveEvalProgress>>,
) -> LiveStructureEvalReport {
    let started = Instant::now();
    let enabled_cases: Vec<EvalCase> = cases
        .iter()
        .filter(|c| c.enabled && !c.request.trim().is_empty())
        .cloned()
        .collect();

    let primary_profile = chain.first().map(|c| &c.profile);
    let profile_id = primary_profile.map(|p| p.id.clone());
    let profile_label = primary_profile.map(|p| p.label.clone());

    let mut ordered: Vec<Option<LiveCaseResult>> = vec![None; enabled_cases.len()];
    let mut join_set: JoinSet<(usize, LiveCaseResult)> = JoinSet::new();

    for (idx, case) in enabled_cases.into_iter().enumerate() {
        let (input, lang_code) = build_live_enhance_input(structure, &case, ctx);
        if cancel.is_cancelled() {
            ordered[idx] = Some(cancelled_case_result(&case, lang_code));
            continue;
        }
        let sem = semaphore.clone();
        let chain_owned = chain.to_vec();
        let completer_owned = completer.clone();
        let chain_opts = opts.chain_options.clone();
        let preview_chars = opts.output_preview_chars;
        let cancel_owned = cancel.clone();
        let counter = completed_counter.clone();
        let progress_tx = progress.clone();
        let structure_id = structure.id.clone();

        join_set.spawn(async move {
            let permit = tokio::select! {
                biased;
                _ = cancel_owned.cancelled() => {
                    return (idx, cancelled_case_result(&case, lang_code));
                }
                acquired = sem.acquire_owned() => {
                    match acquired {
                        Ok(p) => p,
                        Err(_) => return (idx, cancelled_case_result(&case, lang_code)),
                    }
                }
            };

            if cancel_owned.is_cancelled() {
                drop(permit);
                return (idx, cancelled_case_result(&case, lang_code));
            }

            let res = run_enhance(
                &input,
                &chain_owned,
                completer_owned.as_ref(),
                &Attachments::default(),
                &chain_opts,
                &cancel_owned,
                None,
                None,
            )
            .await;
            drop(permit);

            let case_result = match res {
                Ok(out) => {
                    let assertions =
                        evaluate_output_assertions(&out.text, out.ms, &case.output_assertions);
                    let output_chars = out.text.chars().count();
                    LiveCaseResult {
                        case_id: case.id.clone(),
                        case_label: case.display_label().to_string(),
                        request: case.request.clone(),
                        language_code: lang_code,
                        raw_output_preview: truncate_preview(&out.text, preview_chars),
                        output_chars,
                        latency_ms: out.ms,
                        profile_id: out.profile_id,
                        model: out.model,
                        truncated: out.truncated,
                        assertions,
                        error: None,
                        cancelled: false,
                    }
                }
                Err(err) => {
                    if err.error.code == ErrorCode::Cancelled || cancel_owned.is_cancelled() {
                        cancelled_case_result(&case, lang_code)
                    } else {
                        let detail = match &err.error.detail {
                            Some(d) if !d.is_empty() => format!("{} ({d})", err.error.message),
                            _ => err.error.message.clone(),
                        };
                        LiveCaseResult {
                            case_id: case.id.clone(),
                            case_label: case.display_label().to_string(),
                            request: case.request.clone(),
                            language_code: lang_code,
                            raw_output_preview: String::new(),
                            output_chars: 0,
                            latency_ms: 0,
                            profile_id: None,
                            model: None,
                            truncated: false,
                            assertions: OutputAssertionReport::default(),
                            error: Some(detail),
                            cancelled: false,
                        }
                    }
                }
            };

            let done = counter.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some(tx) = progress_tx {
                let _ = tx.send(LiveEvalProgress {
                    completed: done,
                    total: total_cases,
                    structure_id,
                    case_id: case_result.case_id.clone(),
                });
            }

            (idx, case_result)
        });
    }

    while let Some(joined) = join_set.join_next().await {
        if let Ok((idx, result)) = joined {
            ordered[idx] = Some(result);
        }
    }

    let results: Vec<LiveCaseResult> = ordered.into_iter().flatten().collect();
    let any_cancelled = cancel.is_cancelled() || results.iter().any(|r| r.cancelled);

    LiveStructureEvalReport {
        structure_id: structure.id.clone(),
        structure_label: structure.label.clone(),
        profile_id,
        profile_label,
        cases: results,
        cancelled: any_cancelled,
        total_latency_ms: started.elapsed().as_millis() as u64,
    }
}

/// Executa todos os casos habilitados contra uma [`Structure`] usando `completer` com
/// concorrência limitada e cancelamento imediato via [`CancellationToken`].
#[expect(
    clippy::too_many_arguments,
    reason = "API pública de avaliação ao vivo recebe estrutura, casos, contexto, cadeia, completer, opções, cancelamento e progresso."
)]
pub async fn evaluate_structure_live(
    structure: &Structure,
    cases: &[EvalCase],
    ctx: &EvalContext,
    chain: &[ChainProfile],
    completer: Arc<dyn Completer>,
    opts: &LiveEvalOptions,
    cancel: &CancellationToken,
    progress: Option<mpsc::Sender<LiveEvalProgress>>,
) -> LiveStructureEvalReport {
    let total = cases
        .iter()
        .filter(|c| c.enabled && !c.request.trim().is_empty())
        .count();
    let semaphore = Arc::new(Semaphore::new(opts.effective_concurrency()));
    let counter = Arc::new(AtomicUsize::new(0));
    evaluate_structure_live_with_shared(
        structure, cases, ctx, chain, completer, opts, cancel, semaphore, counter, total, progress,
    )
    .await
}

/// Compara duas [`Structure`]s ao vivo usando o mesmo conjunto de casos, perfil e limite de concorrência.
#[expect(
    clippy::too_many_arguments,
    reason = "Comparação ao vivo recebe as duas estruturas, casos, contexto, cadeia, completer, opções, cancelamento e progresso."
)]
pub async fn compare_structures_live(
    a: &Structure,
    b: &Structure,
    cases: &[EvalCase],
    ctx: &EvalContext,
    chain: &[ChainProfile],
    completer: Arc<dyn Completer>,
    opts: &LiveEvalOptions,
    cancel: &CancellationToken,
    progress: Option<mpsc::Sender<LiveEvalProgress>>,
) -> (LiveStructureEvalReport, LiveStructureEvalReport) {
    let enabled_count = cases
        .iter()
        .filter(|c| c.enabled && !c.request.trim().is_empty())
        .count();
    let total = enabled_count.saturating_mul(2);
    let semaphore = Arc::new(Semaphore::new(opts.effective_concurrency()));
    let counter = Arc::new(AtomicUsize::new(0));

    let (rep_a, rep_b) = tokio::join!(
        evaluate_structure_live_with_shared(
            a,
            cases,
            ctx,
            chain,
            completer.clone(),
            opts,
            cancel,
            semaphore.clone(),
            counter.clone(),
            total,
            progress.clone(),
        ),
        evaluate_structure_live_with_shared(
            b, cases, ctx, chain, completer, opts, cancel, semaphore, counter, total, progress,
        ),
    );
    (rep_a, rep_b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::LlmError;
    use crate::eval_structure::{AssertionKind, OutputAssertions};
    use crate::fallback::{BoxFuture, CompletionOutput, CompletionRequest, StreamSender};
    use crate::presets::{Profile, ProviderKind};
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    struct MockCompleter {
        response: String,
        delay: Duration,
        in_flight: AtomicUsize,
        peak_in_flight: AtomicUsize,
        calls: AtomicUsize,
    }

    impl MockCompleter {
        fn new(response: impl Into<String>, delay: Duration) -> Self {
            Self {
                response: response.into(),
                delay,
                in_flight: AtomicUsize::new(0),
                peak_in_flight: AtomicUsize::new(0),
                calls: AtomicUsize::new(0),
            }
        }
    }

    impl Completer for MockCompleter {
        fn complete<'a>(
            &'a self,
            _profile: &'a Profile,
            _key: Option<&'a str>,
            _req: &'a CompletionRequest,
            _limit: Duration,
            cancel: &'a CancellationToken,
            _stream: Option<&'a StreamSender>,
        ) -> BoxFuture<'a, Result<CompletionOutput, LlmError>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                let active = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                self.peak_in_flight.fetch_max(active, Ordering::SeqCst);

                let outcome = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled")),
                    _ = tokio::time::sleep(self.delay) => Ok(CompletionOutput::complete(self.response.clone())),
                };

                self.in_flight.fetch_sub(1, Ordering::SeqCst);
                outcome
            })
        }
    }

    fn test_chain() -> Vec<ChainProfile> {
        vec![ChainProfile {
            profile: Profile {
                id: "mock-1".into(),
                label: "Mock GPT".into(),
                preset: "openai".into(),
                provider: ProviderKind::OpenAi,
                model: "gpt-4o-mini".into(),
                base_url: "https://api.openai.com/v1".into(),
                command: String::new(),
                custom_args: String::new(),
                enabled: true,
                max_tokens: 512,
                effort: None,
            },
            key: Some("test-key".into()),
        }]
    }

    fn test_structure(id: &str) -> Structure {
        Structure {
            id: id.into(),
            label: format!("Structure {id}"),
            sections: vec!["Goal".into(), "Verification".into()],
        }
    }

    fn sample_case(id: &str, assertions: OutputAssertions) -> EvalCase {
        EvalCase {
            id: id.into(),
            name: format!("Case {id}"),
            request: format!("Fix issue in {id}.rs"),
            language: "en".into(),
            must_keep: Vec::new(),
            forbidden_patterns: Vec::new(),
            expected_lead_command: None,
            max_chars: None,
            enabled: true,
            output_assertions: assertions,
        }
    }

    #[tokio::test]
    async fn live_runner_evaluates_assertions_and_preserves_case_order() {
        let completer = Arc::new(MockCompleter::new(
            "## Goal\nFix issue cleanly.\n\n## Verification\nRun cargo test.",
            Duration::from_millis(5),
        ));
        let cases = vec![
            sample_case(
                "c1",
                OutputAssertions {
                    contains: vec!["Fix issue".into()],
                    required_sections: vec!["Goal".into(), "Verification".into()],
                    max_chars: Some(200),
                    max_latency_ms: Some(5000),
                    ..Default::default()
                },
            ),
            sample_case(
                "c2",
                OutputAssertions {
                    must_be_json: true,
                    ..Default::default()
                },
            ),
        ];

        let report = evaluate_structure_live(
            &test_structure("a"),
            &cases,
            &EvalContext::default(),
            &test_chain(),
            completer,
            &LiveEvalOptions::default(),
            &CancellationToken::new(),
            None,
        )
        .await;

        assert!(!report.cancelled);
        assert!(!report.passed());
        assert_eq!(report.cases.len(), 2);
        assert_eq!(report.cases[0].case_id, "c1");
        assert!(report.cases[0].passed());
        assert_eq!(report.cases[1].case_id, "c2");
        assert!(!report.cases[1].passed());
        assert_eq!(
            report.cases[1].assertions.checks[0].kind,
            AssertionKind::ValidJson
        );
        assert_eq!(report.passed_cases_count(), 1);
        assert_eq!(report.failed_cases_count(), 1);
        assert!((report.pass_rate() - 50.0).abs() < f64::EPSILON);
    }

    #[tokio::test]
    async fn live_runner_enforces_bounded_concurrency() {
        let completer = Arc::new(MockCompleter::new("ok", Duration::from_millis(30)));
        let cases: Vec<EvalCase> = (0..6)
            .map(|i| sample_case(&format!("c{i}"), OutputAssertions::default()))
            .collect();
        let opts = LiveEvalOptions {
            max_concurrency: 2,
            ..Default::default()
        };

        let report = evaluate_structure_live(
            &test_structure("a"),
            &cases,
            &EvalContext::default(),
            &test_chain(),
            completer.clone(),
            &opts,
            &CancellationToken::new(),
            None,
        )
        .await;

        assert!(report.passed());
        assert_eq!(report.cases.len(), 6);
        assert!(
            completer.peak_in_flight.load(Ordering::SeqCst) <= 2,
            "peak concurrency exceeded limit: {}",
            completer.peak_in_flight.load(Ordering::SeqCst)
        );
    }

    #[tokio::test]
    async fn live_runner_honors_cancellation_and_skips_pending_cases() {
        let completer = Arc::new(MockCompleter::new("slow", Duration::from_millis(250)));
        let cases: Vec<EvalCase> = (0..6)
            .map(|i| sample_case(&format!("c{i}"), OutputAssertions::default()))
            .collect();
        let opts = LiveEvalOptions {
            max_concurrency: 1,
            ..Default::default()
        };
        let cancel = CancellationToken::new();
        let cancel_trigger = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            cancel_trigger.cancel();
        });

        let report = evaluate_structure_live(
            &test_structure("a"),
            &cases,
            &EvalContext::default(),
            &test_chain(),
            completer.clone(),
            &opts,
            &cancel,
            None,
        )
        .await;

        assert!(report.cancelled);
        assert!(!report.passed());
        assert!(report.cases.iter().any(|c| c.cancelled));
        assert!(
            completer.calls.load(Ordering::SeqCst) <= 2,
            "pending cases should not have been invoked after cancel; calls={}",
            completer.calls.load(Ordering::SeqCst)
        );
    }

    #[tokio::test]
    async fn compare_structures_live_emits_progress_for_both_structures() {
        let completer = Arc::new(MockCompleter::new("## Goal\nok", Duration::from_millis(5)));
        let cases = vec![
            sample_case(
                "c1",
                OutputAssertions {
                    required_sections: vec!["Goal".into()],
                    ..Default::default()
                },
            ),
            sample_case(
                "c2",
                OutputAssertions {
                    contains: vec!["ok".into()],
                    ..Default::default()
                },
            ),
        ];
        let (tx, rx) = mpsc::channel();
        let (rep_a, rep_b) = compare_structures_live(
            &test_structure("a"),
            &test_structure("b"),
            &cases,
            &EvalContext::default(),
            &test_chain(),
            completer,
            &LiveEvalOptions::default(),
            &CancellationToken::new(),
            Some(tx),
        )
        .await;

        assert!(rep_a.passed());
        assert!(rep_b.passed());
        let mut events = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            events.push(ev);
        }
        assert_eq!(events.len(), 4);
        assert!(events.iter().all(|e| e.total == 4));
    }

    #[test]
    fn build_live_enhance_input_matches_assemble_eval_prompt() {
        let structure = test_structure("parity");
        let base_ctx = EvalContext {
            output_language: "  es  ".into(),
            custom_instructions: "Keep answers concise.".into(),
            rules: vec!["Preserve file paths.".into()],
            ..EvalContext::default()
        };

        // 1. Lead command with request body + explicit language with surrounding whitespace
        let mut lead_case = sample_case("lead", OutputAssertions::default());
        lead_case.request = "  /review   Check auth.rs carefully  ".into();
        lead_case.language = "  pt-BR  ".into();
        lead_case.expected_lead_command = Some("/review".into());

        let assembled = assemble_eval_prompt(&structure, &lead_case, &base_ctx);
        let (input, lang_code) = build_live_enhance_input(&structure, &lead_case, &base_ctx);
        assert_eq!(input.system, assembled.system);
        assert_eq!(input.user, assembled.user);
        assert_eq!(input.active_command, assembled.active_command);
        assert_eq!(input.request, assembled.request_body);
        assert_eq!(lang_code, assembled.resolved_lang_code);
        assert_eq!(input.active_command.as_deref(), Some("/review"));
        assert_eq!(input.request, "Check auth.rs carefully");
        assert_eq!(input.bypass, None);
        assert_eq!(input.continuation_prefix, None);
        assert_eq!(lang_code, "pt-BR");

        // 2. Lead command with empty body sets bypass to the active command
        let mut bypass_case = sample_case("bypass", OutputAssertions::default());
        bypass_case.request = "  /review   ".into();
        bypass_case.language = "en".into();
        bypass_case.expected_lead_command = Some("/review".into());

        let assembled = assemble_eval_prompt(&structure, &bypass_case, &base_ctx);
        let (input, lang_code) = build_live_enhance_input(&structure, &bypass_case, &base_ctx);
        assert_eq!(input.system, assembled.system);
        assert_eq!(input.user, assembled.user);
        assert_eq!(input.active_command, assembled.active_command);
        assert_eq!(input.request, assembled.request_body);
        assert_eq!(lang_code, assembled.resolved_lang_code);
        assert_eq!(input.bypass.as_deref(), Some("/review"));

        // 3. Case language "auto" falls back to ctx.output_language (trimmed)
        let mut ctx_fallback_case = sample_case("ctx-lang", OutputAssertions::default());
        ctx_fallback_case.request = "Explain the caching strategy".into();
        ctx_fallback_case.language = " auto ".into();

        let assembled = assemble_eval_prompt(&structure, &ctx_fallback_case, &base_ctx);
        let (input, lang_code) =
            build_live_enhance_input(&structure, &ctx_fallback_case, &base_ctx);
        assert_eq!(input.system, assembled.system);
        assert_eq!(input.user, assembled.user);
        assert_eq!(input.active_command, assembled.active_command);
        assert_eq!(input.request, assembled.request_body);
        assert_eq!(lang_code, assembled.resolved_lang_code);
        assert_eq!(assembled.effective_lang, "es");
        assert_eq!(lang_code, "es");

        // 4. Both case.language and ctx.output_language empty/"auto" fall back to auto detection
        let auto_ctx = EvalContext {
            output_language: "   ".into(),
            ..EvalContext::default()
        };
        let mut auto_case = sample_case("auto", OutputAssertions::default());
        auto_case.request = "Explique como corrigir a falha no módulo de autenticação".into();
        auto_case.language = String::new();

        let assembled = assemble_eval_prompt(&structure, &auto_case, &auto_ctx);
        let (input, lang_code) = build_live_enhance_input(&structure, &auto_case, &auto_ctx);
        assert_eq!(input.system, assembled.system);
        assert_eq!(input.user, assembled.user);
        assert_eq!(input.active_command, assembled.active_command);
        assert_eq!(input.request, assembled.request_body);
        assert_eq!(lang_code, assembled.resolved_lang_code);
        assert_eq!(assembled.effective_lang, "auto");
        assert_eq!(input.bypass, None);
    }
}
