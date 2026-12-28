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
//!
//! `--live` sempre imprime antes o número de chamadas e o tamanho aproximado; sem `--confirmar`
//! sai sem chamar o provedor.
//!
//! Comparação de duas versões do prompt-base (R1), com repetição e juiz cego opcional:
//! - `... --example avaliar -- --live --profile p1 --base-b candidata.txt --repeat 3 --judge-profile p2 --cases docs/qa/refinamento/casos-melhorar.json --json-out report.json [--confirmar]`
//!
//! `--base-a`/`--base-b` omitidos usam o prompt-base embutido. Este modo usa o estilo padrão (sem
//! estruturas), chama um modelo por vez e ignora `--concurrency`.

use promptlens_core::{
    context::CancellationToken,
    eval_judge::{
        ASSUMED_OUTPUT_TOKENS, BaseVersion, CallEstimate, ComparisonOptions, ComparisonReport,
        FreshReaderReport, FreshReaderVerdict, MAX_REPEAT, Verdict, approx_tokens, compare_bases,
        estimate_comparison, estimate_fresh_reader, parse_fresh_reader_cases_json,
        run_fresh_reader_pilot,
    },
    eval_live::{
        DEFAULT_LIVE_EVAL_CONCURRENCY, LiveEvalOptions, LiveStructureEvalReport,
        build_live_enhance_input, compare_structures_live,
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
    confirmed: bool,
    base_a: Option<String>,
    base_b: Option<String>,
    repeat: Option<usize>,
    judge_profile: Option<String>,
    fresh_reader_file: Option<String>,
}

impl CliArgs {
    fn compares_bases(&self) -> bool {
        self.fresh_reader_file.is_none()
            && (self.base_a.is_some()
                || self.base_b.is_some()
                || self.repeat.is_some()
                || self.judge_profile.is_some())
    }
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
    let mut confirmed = false;
    let mut base_a = None;
    let mut base_b = None;
    let mut repeat = None;
    let mut judge_profile = None;
    let mut fresh_reader_file = None;
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            "--live" => live = true,
            "--confirmar" => confirmed = true,
            "--base-a" => base_a = Some(next_flag_value(args, &mut i, "--base-a <arquivo>")?),
            "--base-b" => base_b = Some(next_flag_value(args, &mut i, "--base-b <arquivo>")?),
            "--judge-profile" => {
                judge_profile = Some(next_flag_value(args, &mut i, "--judge-profile <id>")?);
            }
            "--fresh-reader" => {
                fresh_reader_file = Some(next_flag_value(
                    args,
                    &mut i,
                    "--fresh-reader <arquivo.json>",
                )?);
            }
            flag if flag.starts_with("--fresh-reader=") => {
                let path = flag.trim_start_matches("--fresh-reader=").trim();
                if path.is_empty() {
                    return Err("Informe o caminho após --fresh-reader=<arquivo.json>".to_string());
                }
                fresh_reader_file = Some(path.to_string());
            }
            "--repeat" => {
                let raw = next_flag_value(args, &mut i, "--repeat <n>")?;
                repeat = Some(
                    raw.parse::<usize>()
                        .ok()
                        .filter(|n| (1..=MAX_REPEAT).contains(n))
                        .ok_or_else(|| {
                            format!("--repeat deve ficar entre 1 e {MAX_REPEAT}: {raw}")
                        })?,
                );
            }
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

    let parsed = CliArgs {
        structure_files,
        cases_file,
        live,
        profile_id,
        profiles_file,
        concurrency,
        timeout_secs,
        json_stdout,
        json_out,
        confirmed,
        base_a,
        base_b,
        repeat,
        judge_profile,
        fresh_reader_file,
    };
    if parsed.fresh_reader_file.is_some() {
        if !parsed.live {
            return Err("--fresh-reader exige --live".into());
        }
        if parsed.base_a.is_some() || parsed.base_b.is_some() {
            return Err("--fresh-reader não pode ser combinado com --base-a ou --base-b".into());
        }
        if !parsed.structure_files.is_empty() {
            return Err("--fresh-reader não aceita arquivos de estrutura".into());
        }
    }
    if parsed.compares_bases() {
        if !parsed.live {
            return Err("--base-a, --base-b, --repeat e --judge-profile exigem --live".into());
        }
        if !parsed.structure_files.is_empty() {
            return Err("A comparação de bases não aceita arquivos de estrutura".into());
        }
    }
    Ok(parsed)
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

fn print_estimate(e: &CallEstimate) {
    println!(
        "ESTIMATIVA | {} chamadas (geração {}, juiz {}) | ~{} chars de entrada, ~{} de saída | ~{} tokens",
        e.total_calls(),
        e.generation_calls,
        e.judge_calls,
        e.input_chars,
        e.output_chars,
        e.approx_tokens,
    );
}

/// Imprime a estimativa e diz se pode chamar o provedor.
fn confirm(estimate: &CallEstimate, confirmed: bool) -> bool {
    print_estimate(estimate);
    if !confirmed {
        println!("Nenhum provedor foi chamado. Repita com --confirmar para executar.");
    }
    confirmed
}

/// Estimativa da comparação de estruturas. Casos que são só um comando não chamam modelo.
fn estimate_structures(
    variants: &[Structure],
    cases: &[EvalCase],
    ctx: &EvalContext,
) -> CallEstimate {
    let mut e = CallEstimate::default();
    for structure in variants {
        for case in cases
            .iter()
            .filter(|c| c.enabled && !c.request.trim().is_empty())
        {
            let input = build_live_enhance_input(structure, case, ctx).0;
            if input.bypass.is_none() {
                e.generation_calls += 1;
                e.input_chars += input.system.chars().count() + input.user.chars().count();
                e.output_chars += promptlens_core::eval_judge::ASSUMED_OUTPUT_CHARS;
                e.approx_tokens += approx_tokens(&input.system)
                    + approx_tokens(&input.user)
                    + ASSUMED_OUTPUT_TOKENS;
            }
        }
    }
    e
}

fn load_base(path: Option<&str>) -> Result<BaseVersion, Box<dyn std::error::Error>> {
    let Some(path) = path else {
        return Ok(BaseVersion::default());
    };
    let text = std::fs::read_to_string(path)?;
    if text.trim().is_empty() {
        return Err("Arquivo de prompt-base vazio".into());
    }
    Ok(BaseVersion { text })
}

fn print_comparison(report: &ComparisonReport) {
    for case in &report.cases {
        for run in &case.runs {
            let judged = match &run.judgement {
                Some(j) => format!("{:?} (1={:?}) {}", j.verdict, j.shown_first, j.reason),
                None => "sem juiz".into(),
            };
            println!(
                "{} #{} | A {}/{} | B {}/{} | {judged}",
                case.case_label,
                run.repetition,
                run.a.assertions_passed,
                run.a.assertions_total,
                run.b.assertions_passed,
                run.b.assertions_total,
            );
            for (name, version) in [("A", &run.a), ("B", &run.b)] {
                if let Some(err) = &version.error {
                    println!("  -> erro {name}: {err}");
                }
            }
        }
    }
    for case in &report.cases {
        let mut wins_a = 0usize;
        let mut wins_b = 0usize;
        let mut ties = 0usize;
        let mut none = 0usize;
        for run in &case.runs {
            match run.judgement.as_ref().map(|j| j.verdict) {
                Some(Verdict::A) => wins_a += 1,
                Some(Verdict::B) => wins_b += 1,
                Some(Verdict::Tie) => ties += 1,
                Some(Verdict::Invalid) | None => none += 1,
            }
        }
        println!(
            "CASE | {} | A {wins_a} B {wins_b} Empate {ties} Sem {none}",
            case.case_id
        );
    }
    for (name, t) in [("A", &report.a), ("B", &report.b)] {
        println!(
            "SUMMARY | {name} {} | vitórias {} empates {} derrotas {} inválidos {} | execuções {}/{} | asserções {}/{}",
            &t.base_sha256[..12],
            t.wins,
            t.ties,
            t.losses,
            t.invalid,
            t.passed_runs,
            t.total_runs,
            t.assertions_passed,
            t.assertions_total,
        );
    }
    let c = &report.consumption;
    println!(
        "CONSUMO | {} chamadas | ~{} tokens{}",
        c.generation_calls + c.judge_calls,
        c.approx_tokens,
        if report.cancelled { " | CANCELADO" } else { "" },
    );
}

fn print_fresh_reader(report: &FreshReaderReport) {
    for case in &report.cases {
        let mut drift = 0usize;
        let mut faithful = 0usize;
        let mut invalid = 0usize;
        for run in &case.runs {
            match run.verdict {
                FreshReaderVerdict::Drift => drift += 1,
                FreshReaderVerdict::Faithful => faithful += 1,
                FreshReaderVerdict::Invalid => invalid += 1,
            }
        }
        let kind = if case.has_drift { "desvio" } else { "fiel" };
        println!(
            "CASE | {} ({kind}, {}) | Desvio {drift} Fiel {faithful} Inválido {invalid}",
            case.case_id, case.language
        );
    }
    println!(
        "DETECCAO | {:.1}% ({}/{})",
        report.drift_detected_rate * 100.0,
        report.drift_detected_runs,
        report.drift_runs
    );
    println!(
        "ALARME_FALSO | {:.1}% ({}/{})",
        report.false_alarm_rate * 100.0,
        report.false_alarm_runs,
        report.faithful_runs
    );
    println!(
        "VEREDITO: {}",
        if report.passed { "PASSOU" } else { "REPROVOU" }
    );
}

fn run_fresh_reader(
    args: &CliArgs,
    reader_chain: &[ChainProfile],
    judge_chain: &[ChainProfile],
    completer: &dyn Completer,
    cancel: &CancellationToken,
) -> Result<(), Box<dyn std::error::Error>> {
    let path = args.fresh_reader_file.as_deref().unwrap_or_default();
    let raw = std::fs::read_to_string(path)?;
    let cases = parse_fresh_reader_cases_json(&raw)?;
    if cases.is_empty() {
        return Err("Arquivo de leitor novo não contém nenhum caso válido".into());
    }
    let repeat = args.repeat.unwrap_or(1);
    let estimate = estimate_fresh_reader(&cases, repeat);
    if !confirm(&estimate, args.confirmed) {
        return Ok(());
    }
    let opts = ComparisonOptions {
        repeat,
        chain_options: chain_options(args.timeout_secs),
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let report = rt.block_on(run_fresh_reader_pilot(
        &cases,
        reader_chain,
        judge_chain,
        completer,
        &opts,
        cancel,
    ));
    if let Some(out) = &args.json_out {
        std::fs::write(out, serde_json::to_string_pretty(&report)?)?;
    }
    if args.json_stdout {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_fresh_reader(&report);
    }
    if !report.passed {
        return Err("Piloto do leitor novo (R13) reprovado".into());
    }
    Ok(())
}

fn run_base_comparison(
    args: &CliArgs,
    cases: &[EvalCase],
    ctx: &EvalContext,
    chain: &[ChainProfile],
    judge: Option<&[ChainProfile]>,
    completer: &dyn Completer,
    cancel: &CancellationToken,
) -> Result<(), Box<dyn std::error::Error>> {
    let a = load_base(args.base_a.as_deref())?;
    let b = load_base(args.base_b.as_deref())?;
    let repeat = args.repeat.unwrap_or(1);
    let estimate = estimate_comparison(cases, ctx, &a, &b, repeat, judge.is_some());
    if !confirm(&estimate, args.confirmed) {
        return Ok(());
    }
    let opts = ComparisonOptions {
        repeat,
        chain_options: chain_options(args.timeout_secs),
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let report = rt.block_on(compare_bases(
        cases, ctx, &a, &b, chain, judge, completer, &opts, cancel,
    ));
    if let Some(out) = &args.json_out {
        std::fs::write(out, serde_json::to_string_pretty(&report)?)?;
    }
    if args.json_stdout {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_comparison(&report);
    }
    if !report.passed() {
        return Err("Falha nas asserções de avaliação ao vivo".into());
    }
    Ok(())
}

fn chain_options(timeout_secs: u64) -> ChainOptions {
    ChainOptions {
        timeout: Duration::from_secs(timeout_secs.max(5)),
        ..ChainOptions::default()
    }
}

/// Executa o modo ao vivo. Nada é chamado sem `--confirmar`.
fn run_live(
    args: &CliArgs,
    variants: &[Structure],
    cases: &[EvalCase],
    ctx: &EvalContext,
    completer: Arc<dyn Completer>,
) -> Result<(), Box<dyn std::error::Error>> {
    let profiles_file = args.profiles_file.as_deref();
    let chain = resolve_live_chain(
        args.profile_id.as_deref().unwrap_or_default(),
        profiles_file,
    )?;
    if args.fresh_reader_file.is_some() {
        let judge = match args.judge_profile.as_deref() {
            Some(id) => resolve_live_chain(id, profiles_file)?,
            None => chain.clone(),
        };
        return run_fresh_reader(
            args,
            &chain,
            &judge,
            completer.as_ref(),
            &CancellationToken::new(),
        );
    }
    if args.compares_bases() {
        let judge = match args.judge_profile.as_deref() {
            Some(id) => Some(resolve_live_chain(id, profiles_file)?),
            None => None,
        };
        return run_base_comparison(
            args,
            cases,
            ctx,
            &chain,
            judge.as_deref(),
            completer.as_ref(),
            &CancellationToken::new(),
        );
    }
    if !confirm(&estimate_structures(variants, cases, ctx), args.confirmed) {
        return Ok(());
    }
    let opts = LiveEvalOptions {
        max_concurrency: args.concurrency,
        chain_options: chain_options(args.timeout_secs),
        ..LiveEvalOptions::default()
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(run_live_evaluation(
        variants,
        cases,
        ctx,
        &chain,
        completer,
        &opts,
        LiveOutputConfig {
            json_stdout: args.json_stdout,
            json_out: args.json_out.as_deref(),
        },
    ))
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
        let completer = Arc::new(DefaultCompleter::new()?);
        return run_live(&parsed, &variants, &cases, &ctx, completer);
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

#[test]
fn parses_comparison_flags_and_limits_repeat() {
    let args = |list: &[&str]| parse_args(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let parsed = args(&[
        "--live",
        "--profile",
        "openai",
        "--base-b",
        "b.txt",
        "--repeat",
        "10",
        "--judge-profile",
        "p2",
    ])
    .unwrap();
    assert!(parsed.compares_bases() && !parsed.confirmed);
    assert_eq!(parsed.repeat, Some(10));
    assert_eq!(parsed.judge_profile.as_deref(), Some("p2"));
    for bad in ["0", "11"] {
        assert!(args(&["--live", "--profile", "x", "--repeat", bad]).is_err());
    }
    assert!(args(&["--repeat", "2"]).is_err());
    let fr = args(&[
        "--live",
        "--profile",
        "openai",
        "--fresh-reader",
        "docs/qa/refinamento/leitor-novo-casos.json",
        "--repeat",
        "2",
        "--judge-profile",
        "p2",
    ])
    .unwrap();
    assert!(!fr.compares_bases());
    assert_eq!(
        fr.fresh_reader_file.as_deref(),
        Some("docs/qa/refinamento/leitor-novo-casos.json")
    );
    assert!(args(&["--fresh-reader", "x.json"]).is_err());
    assert!(
        args(&[
            "--live",
            "--profile",
            "x",
            "--base-b",
            "b.txt",
            "--fresh-reader",
            "x.json"
        ])
        .is_err()
    );
}

#[test]
fn live_without_confirmation_calls_no_provider() {
    use promptlens_core::error::LlmError;
    use promptlens_core::fallback::{BoxFuture, CompletionOutput, CompletionRequest, StreamSender};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Counter(AtomicUsize);
    impl Completer for Counter {
        fn complete<'a>(
            &'a self,
            _profile: &'a Profile,
            _key: Option<&'a str>,
            _req: &'a CompletionRequest,
            _limit: Duration,
            _cancel: &'a CancellationToken,
            _stream: Option<&'a StreamSender>,
        ) -> BoxFuture<'a, Result<CompletionOutput, LlmError>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(CompletionOutput::complete("ok")) })
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let profiles = dir.path().join("profiles.json");
    std::fs::write(
        &profiles,
        r#"[{"id":"p","preset":"ollama","provider":"openai","model":"m"}]"#,
    )
    .unwrap();
    let cases = default_eval_cases();
    let variants = vec![
        Structure {
            id: "a".into(),
            label: "A".into(),
            sections: vec!["Goal".into()],
        },
        Structure {
            id: "b".into(),
            label: "B".into(),
            sections: vec!["Tests".into()],
        },
    ];
    let counter = Arc::new(Counter::default());
    let run = |extra: &[&str]| {
        let mut list = vec![
            "--live".to_string(),
            "--profile".into(),
            "p".into(),
            "--profiles-file".into(),
            profiles.to_str().unwrap().into(),
        ];
        list.extend(extra.iter().map(|s| s.to_string()));
        run_live(
            &parse_args(&list).unwrap(),
            &variants,
            &cases,
            &EvalContext::default(),
            counter.clone(),
        )
    };

    run(&[]).unwrap();
    run(&["--repeat", "3", "--judge-profile", "p"]).unwrap();
    assert_eq!(counter.0.load(Ordering::SeqCst), 0);

    let expected = estimate_structures(&variants, &cases, &EvalContext::default());
    run(&["--confirmar"]).unwrap();
    assert_eq!(counter.0.load(Ordering::SeqCst), expected.total_calls());
}
