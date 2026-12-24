//! Compara a montagem local (offline) ou respostas reais (ao vivo) de duas estruturas.
//!
//! Uso offline (padrão — nenhum provedor é chamado):
//! - `cargo run --locked -p promptlens-core --example avaliar`
//! - `cargo run --locked -p promptlens-core --example avaliar -- --cases cases.json`
//! - `cargo run --locked -p promptlens-core --example avaliar -- a.json b.json [--cases cases.json]`
//!
//! Uso ao vivo (executa casos contra um provedor real e valida asserções determinísticas):
//! - `cargo run --locked -p promptlens-core --example avaliar -- --live --profile openai --cases cases.json`
//! - `cargo run --locked -p promptlens-core --example avaliar -- --live --profile p1 --profiles-file profiles.json --cases cases.json --json-out report.json`

use promptlens_core::{
    context::CancellationToken,
    eval_live::{
        DEFAULT_LIVE_EVAL_CONCURRENCY, LiveEvalOptions, LiveStructureEvalReport,
        compare_structures_live,
    },
    eval_structure::{
        EvalCase, EvalContext, StructureEvalReport, default_eval_cases, evaluate_structure,
        parse_eval_cases_json,
    },
    fallback::{ChainOptions, ChainProfile, Completer, DefaultCompleter},
    presets::{EnvKeyFallback, Profile, needs_key, preset_by_id},
    rules::Structure,
    storage::Storage,
};
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliArgs {
    structure_files: Vec<String>,
    cases_file: Option<String>,
    live: bool,
    profile_id: Option<String>,
    profiles_file: Option<String>,
    concurrency: usize,
    timeout_secs: u64,
    json_stdout: bool,
    json_out: Option<String>,
}

fn next_flag_value(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| format!("Informe um valor após {flag}"))
}

fn parse_args(args: &[String]) -> Result<CliArgs, String> {
    let mut structure_files = Vec::new();
    let mut cases_file = None;
    let mut live = false;
    let mut profile_id = None;
    let mut profiles_file = None;
    let mut concurrency = DEFAULT_LIVE_EVAL_CONCURRENCY;
    let mut timeout_secs = 60u64;
    let mut json_stdout = false;
    let mut json_out = None;
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            "--live" => live = true,
            "--json" => json_stdout = true,
            "--cases" => {
                cases_file = Some(next_flag_value(args, &mut i, "--cases <arquivo.json>")?);
            }
            flag if flag.starts_with("--cases=") => {
                let path = flag.trim_start_matches("--cases=").trim();
                if path.is_empty() {
                    return Err("Informe o caminho após --cases=<arquivo.json>".to_string());
                }
                cases_file = Some(path.to_string());
            }
            "--profile" => {
                profile_id = Some(next_flag_value(args, &mut i, "--profile <id>")?);
            }
            flag if flag.starts_with("--profile=") => {
                let id = flag.trim_start_matches("--profile=").trim();
                if id.is_empty() {
                    return Err("Informe o identificador após --profile=<id>".to_string());
                }
                profile_id = Some(id.to_string());
            }
            "--profiles-file" => {
                profiles_file = Some(next_flag_value(
                    args,
                    &mut i,
                    "--profiles-file <arquivo.json>",
                )?);
            }
            flag if flag.starts_with("--profiles-file=") => {
                let path = flag.trim_start_matches("--profiles-file=").trim();
                if path.is_empty() {
                    return Err("Informe o caminho após --profiles-file=<arquivo.json>".to_string());
                }
                profiles_file = Some(path.to_string());
            }
            "--concurrency" => {
                let raw = next_flag_value(args, &mut i, "--concurrency <n>")?;
                concurrency = raw
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("Valor inválido para --concurrency: {raw}"))?;
            }
            flag if flag.starts_with("--concurrency=") => {
                let raw = flag.trim_start_matches("--concurrency=").trim();
                concurrency = raw
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("Valor inválido para --concurrency: {raw}"))?;
            }
            "--timeout" => {
                let raw = next_flag_value(args, &mut i, "--timeout <segundos>")?;
                timeout_secs = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("Valor inválido para --timeout: {raw}"))?;
            }
            flag if flag.starts_with("--timeout=") => {
                let raw = flag.trim_start_matches("--timeout=").trim();
                timeout_secs = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("Valor inválido para --timeout: {raw}"))?;
            }
            "--json-out" => {
                json_out = Some(next_flag_value(args, &mut i, "--json-out <arquivo.json>")?);
            }
            flag if flag.starts_with("--json-out=") => {
                let path = flag.trim_start_matches("--json-out=").trim();
                if path.is_empty() {
                    return Err("Informe o caminho após --json-out=<arquivo.json>".to_string());
                }
                json_out = Some(path.to_string());
            }
            other if other.starts_with('-') => {
                return Err(format!("Flag desconhecida: {other}"));
            }
            positional => structure_files.push(positional.to_string()),
        }
        i += 1;
    }

    if !structure_files.is_empty() && structure_files.len() != 2 {
        return Err("Informe dois arquivos JSON de estrutura ou nenhum".to_string());
    }
    if live && profile_id.is_none() {
        return Err("Modo --live exige --profile <id>".to_string());
    }

    Ok(CliArgs {
        structure_files,
        cases_file,
        live,
        profile_id,
        profiles_file,
        concurrency,
        timeout_secs,
        json_stdout,
        json_out,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LiveCliJsonReport {
    mode: &'static str,
    passed: bool,
    reports: Vec<LiveStructureEvalReport>,
}

fn print_report(report: &StructureEvalReport) -> bool {
    for case in &report.cases {
        let status = if case.passed() { "PASS" } else { "FAIL" };
        let budget = match case.max_chars {
            Some(max) => format!("{}/{} chars", case.prompt_chars, max),
            None => format!("{} chars", case.prompt_chars),
        };
        println!(
            "{status} | {} | {} ({}) | termos {} | proibidos {} | cmd {} | regras {} | idioma {} | seções {} | limite {} | {budget}",
            report.structure_label,
            case.case_label,
            case.language_code,
            case.keeps_terms,
            case.no_forbidden,
            case.keeps_lead_command,
            case.keeps_rules,
            case.keeps_language,
            case.keeps_sections,
            case.within_budget,
        );
        if !case.missing_terms.is_empty() {
            println!("  -> termos ausentes: {}", case.missing_terms.join(", "));
        }
        if !case.matched_forbidden.is_empty() {
            println!(
                "  -> padrões proibidos encontrados: {}",
                case.matched_forbidden.join(", ")
            );
        }
        if !case.invalid_patterns.is_empty() {
            println!("  -> regex inválidas: {}", case.invalid_patterns.join(", "));
        }
        if let Some(cmd) = &case.lead_command_mismatch {
            println!("  -> comando esperado ausente: {cmd}");
        }
        if !case.missing_rules.is_empty() {
            println!("  -> regras ausentes: {}", case.missing_rules.join(", "));
        }
        if !case.within_budget
            && let Some(max) = case.max_chars
        {
            println!(
                "  -> orçamento excedido: {} > {max} chars",
                case.prompt_chars
            );
        }
    }
    report.passed()
}

fn print_live_report(report: &LiveStructureEvalReport) -> bool {
    for case in &report.cases {
        let status = if case.cancelled {
            "CANCEL"
        } else if case.passed() {
            "PASS"
        } else {
            "FAIL"
        };
        let assertions_summary = format!(
            "{}/{} asserções",
            case.assertions.passed_count(),
            case.assertions.total_count()
        );
        println!(
            "{status} | {} | {} ({}) | {} | {} ms | {} chars",
            report.structure_label,
            case.case_label,
            case.language_code,
            assertions_summary,
            case.latency_ms,
            case.output_chars,
        );
        if let Some(err) = &case.error {
            println!("  -> erro: {err}");
        }
        for reason in case.assertions.failure_reasons() {
            println!("  -> falha: {reason}");
        }
    }
    println!(
        "SUMMARY | {} | {}/{} ({:.0}%) | média {} ms",
        report.structure_label,
        report.passed_cases_count(),
        report.cases.len(),
        report.pass_rate(),
        report.avg_latency_ms(),
    );
    report.passed()
}

fn load_cases(path: Option<&str>) -> Result<Vec<EvalCase>, Box<dyn std::error::Error>> {
    match path {
        Some(file) => {
            let raw = std::fs::read_to_string(file)?;
            let cases = parse_eval_cases_json(&raw)?;
            if cases.is_empty() {
                return Err("Arquivo de casos não contém nenhum caso válido".into());
            }
            Ok(cases)
        }
        None => Ok(default_eval_cases()),
    }
}

fn load_profiles(path: Option<&str>) -> Result<Vec<Profile>, Box<dyn std::error::Error>> {
    if let Some(file) = path {
        let raw = std::fs::read_to_string(file)?;
        let value: serde_json::Value = serde_json::from_str(&raw)?;
        let profiles: Vec<Profile> = if value.is_array() {
            serde_json::from_value(value)?
        } else if let Some(inner) = value.get("profiles") {
            serde_json::from_value(inner.clone())?
        } else {
            vec![serde_json::from_value(value)?]
        };
        return Ok(profiles);
    }
    match Storage::open(Storage::default_dir()) {
        Ok(storage) => Ok(storage.profiles().unwrap_or_default()),
        Err(_) => Ok(Vec::new()),
    }
}

fn resolve_live_chain(
    profile_id: &str,
    profiles_file: Option<&str>,
) -> Result<Vec<ChainProfile>, Box<dyn std::error::Error>> {
    let profiles = load_profiles(profiles_file)?;
    let profile = profiles
        .into_iter()
        .find(|p| p.id == profile_id || p.label.eq_ignore_ascii_case(profile_id))
        .or_else(|| preset_by_id(profile_id).map(|_| Profile::from_preset(profile_id, profile_id)))
        .ok_or_else(|| format!("Perfil não encontrado: {profile_id}"))?;

    let env = EnvKeyFallback::new(true);
    let key = if needs_key(&profile) {
        let preset_key = preset_by_id(&profile.preset)
            .filter(|p| !p.env.is_empty())
            .and_then(|p| env.get(p.env));
        preset_key.or_else(|| {
            std::env::var("PROMPTLENS_API_KEY")
                .ok()
                .filter(|v| !v.trim().is_empty())
        })
    } else {
        None
    };

    Ok(vec![ChainProfile { profile, key }])
}

struct LiveOutputConfig<'a> {
    json_stdout: bool,
    json_out: Option<&'a str>,
}

async fn run_live_evaluation(
    variants: &[Structure],
    cases: &[EvalCase],
    ctx: &EvalContext,
    chain: &[ChainProfile],
    completer: Arc<dyn Completer>,
    opts: &LiveEvalOptions,
    output: LiveOutputConfig<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    let cancel = CancellationToken::new();
    let (rep_a, rep_b) = compare_structures_live(
        &variants[0],
        &variants[1],
        cases,
        ctx,
        chain,
        completer,
        opts,
        &cancel,
        None,
    )
    .await;

    let all_passed = rep_a.passed() && rep_b.passed();
    let payload = LiveCliJsonReport {
        mode: "live",
        passed: all_passed,
        reports: vec![rep_a, rep_b],
    };

    if let Some(out_path) = output.json_out {
        let serialized = serde_json::to_string_pretty(&payload)?;
        std::fs::write(out_path, serialized)?;
    }

    if output.json_stdout {
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        for report in &payload.reports {
            print_live_report(report);
        }
    }

    if !all_passed {
        return Err("Falha nas asserções de avaliação ao vivo".into());
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let parsed = parse_args(&args).map_err(std::io::Error::other)?;
    let cases = load_cases(parsed.cases_file.as_deref())?;
    let variants = match parsed.structure_files.as_slice() {
        [] => vec![
            Structure {
                id: "a".into(),
                label: "A".into(),
                sections: vec!["Goal".into(), "Steps".into()],
            },
            Structure {
                id: "b".into(),
                label: "B".into(),
                sections: vec!["Goal".into(), "Constraints".into(), "Tests".into()],
            },
        ],
        [a, b] => vec![
            serde_json::from_slice(&std::fs::read(a)?)?,
            serde_json::from_slice(&std::fs::read(b)?)?,
        ],
        _ => unreachable!(),
    };
    let ctx = EvalContext::default();

    if parsed.live {
        let profile_id = parsed.profile_id.as_deref().unwrap_or_default();
        let chain = resolve_live_chain(profile_id, parsed.profiles_file.as_deref())?;
        let completer = Arc::new(DefaultCompleter::new()?);
        let opts = LiveEvalOptions {
            max_concurrency: parsed.concurrency,
            chain_options: ChainOptions {
                timeout: Duration::from_secs(parsed.timeout_secs.max(5)),
                ..ChainOptions::default()
            },
            ..LiveEvalOptions::default()
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        return rt.block_on(run_live_evaluation(
            &variants,
            &cases,
            &ctx,
            &chain,
            completer,
            &opts,
            LiveOutputConfig {
                json_stdout: parsed.json_stdout,
                json_out: parsed.json_out.as_deref(),
            },
        ));
    }

    let results: Vec<_> = variants
        .iter()
        .map(|s| evaluate_structure(s, &cases, &ctx))
        .map(|report| print_report(&report))
        .collect();
    if results.contains(&false) {
        return Err("Falha na montagem das instruções".into());
    }
    Ok(())
}

#[test]
fn detects_lost_requirements() {
    assert_eq!(
        promptlens_core::eval_structure::check_prompt_assembly(
            "Goal",
            "auth.ts",
            "auth.ts",
            "preserve",
            "English",
            &["Goal".into()]
        ),
        [true, false, false, true]
    );
}

#[test]
fn parses_cli_cases_flag() {
    let parsed = parse_args(&["--cases".into(), "suite.json".into()]).unwrap();
    assert!(parsed.structure_files.is_empty());
    assert_eq!(parsed.cases_file.as_deref(), Some("suite.json"));
    assert!(!parsed.live);

    let parsed_eq = parse_args(&[
        "a.json".into(),
        "b.json".into(),
        "--cases=suite.json".into(),
    ])
    .unwrap();
    assert_eq!(parsed_eq.structure_files, vec!["a.json", "b.json"]);
    assert_eq!(parsed_eq.cases_file.as_deref(), Some("suite.json"));

    assert!(parse_args(&["--cases".into()]).is_err());
    assert!(parse_args(&["only-one.json".into()]).is_err());
}

#[test]
fn parses_live_cli_flags_and_requires_profile() {
    assert!(parse_args(&["--live".into()]).is_err());

    let parsed = parse_args(&[
        "--live".into(),
        "--profile".into(),
        "openai".into(),
        "--profiles-file=profiles.json".into(),
        "--concurrency".into(),
        "4".into(),
        "--timeout=30".into(),
        "--json".into(),
        "--json-out".into(),
        "out.json".into(),
        "--cases".into(),
        "suite.json".into(),
    ])
    .unwrap();
    assert!(parsed.live);
    assert_eq!(parsed.profile_id.as_deref(), Some("openai"));
    assert_eq!(parsed.profiles_file.as_deref(), Some("profiles.json"));
    assert_eq!(parsed.concurrency, 4);
    assert_eq!(parsed.timeout_secs, 30);
    assert!(parsed.json_stdout);
    assert_eq!(parsed.json_out.as_deref(), Some("out.json"));
    assert_eq!(parsed.cases_file.as_deref(), Some("suite.json"));
}

#[test]
fn live_cli_runner_writes_json_report_and_returns_err_on_assertion_failure() {
    use promptlens_core::error::LlmError;
    use promptlens_core::eval_structure::OutputAssertions;
    use promptlens_core::fallback::{BoxFuture, CompletionOutput, CompletionRequest, StreamSender};
    use promptlens_core::presets::ProviderKind;

    struct StaticCompleter(String);
    impl Completer for StaticCompleter {
        fn complete<'a>(
            &'a self,
            _profile: &'a Profile,
            _key: Option<&'a str>,
            _req: &'a CompletionRequest,
            _limit: Duration,
            _cancel: &'a CancellationToken,
            _stream: Option<&'a StreamSender>,
        ) -> BoxFuture<'a, Result<CompletionOutput, LlmError>> {
            let text = self.0.clone();
            Box::pin(async move { Ok(CompletionOutput::complete(text)) })
        }
    }

    let variants = vec![
        Structure {
            id: "a".into(),
            label: "A".into(),
            sections: vec!["Goal".into()],
        },
        Structure {
            id: "b".into(),
            label: "B".into(),
            sections: vec!["Goal".into(), "Tests".into()],
        },
    ];
    let chain = vec![ChainProfile {
        profile: Profile {
            id: "mock".into(),
            label: "Mock".into(),
            preset: "openai".into(),
            provider: ProviderKind::OpenAi,
            model: "gpt-4o-mini".into(),
            base_url: "https://api.openai.com/v1".into(),
            command: String::new(),
            custom_args: String::new(),
            enabled: true,
            max_tokens: 256,
            effort: None,
        },
        key: Some("k".into()),
    }];
    let cases = vec![EvalCase {
        id: "c1".into(),
        name: "JSON check".into(),
        request: "Return JSON".into(),
        language: "en".into(),
        must_keep: Vec::new(),
        forbidden_patterns: Vec::new(),
        expected_lead_command: None,
        max_chars: None,
        enabled: true,
        output_assertions: OutputAssertions {
            must_be_json: true,
            contains: vec!["ok".into()],
            ..Default::default()
        },
    }];

    let dir = tempfile::tempdir().unwrap();
    let pass_out = dir.path().join("pass.json");
    let fail_out = dir.path().join("fail.json");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    // Passing response writes JSON report and succeeds.
    rt.block_on(run_live_evaluation(
        &variants,
        &cases,
        &EvalContext::default(),
        &chain,
        Arc::new(StaticCompleter(r#"{"status":"ok"}"#.into())),
        &LiveEvalOptions::default(),
        LiveOutputConfig {
            json_stdout: false,
            json_out: Some(pass_out.to_str().unwrap()),
        },
    ))
    .expect("valid JSON response should pass");
    let pass_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&pass_out).unwrap()).unwrap();
    assert_eq!(pass_json["passed"], true);
    assert_eq!(pass_json["reports"].as_array().unwrap().len(), 2);

    // Failing response writes JSON report and returns Err (non-zero CLI exit).
    let fail_res = rt.block_on(run_live_evaluation(
        &variants,
        &cases,
        &EvalContext::default(),
        &chain,
        Arc::new(StaticCompleter("plain text without json".into())),
        &LiveEvalOptions::default(),
        LiveOutputConfig {
            json_stdout: false,
            json_out: Some(fail_out.to_str().unwrap()),
        },
    ));
    assert!(fail_res.is_err());
    let fail_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&fail_out).unwrap()).unwrap();
    assert_eq!(fail_json["passed"], false);
}
