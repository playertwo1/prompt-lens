//! Compara a montagem local de duas estruturas. Nenhum provedor é chamado.
//!
//! Uso:
//! - `cargo run --locked -p promptlens-core --example avaliar`
//! - `cargo run --locked -p promptlens-core --example avaliar -- --cases cases.json`
//! - `cargo run --locked -p promptlens-core --example avaliar -- a.json b.json [--cases cases.json]`

use promptlens_core::{
    eval_structure::{
        EvalCase, EvalContext, StructureEvalReport, default_eval_cases, evaluate_structure,
        parse_eval_cases_json,
    },
    rules::Structure,
};

struct CliArgs {
    structure_files: Vec<String>,
    cases_file: Option<String>,
}

fn parse_args(args: &[String]) -> Result<CliArgs, String> {
    let mut structure_files = Vec::new();
    let mut cases_file = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cases" => {
                i += 1;
                let path = args
                    .get(i)
                    .ok_or_else(|| "Informe o caminho após --cases <arquivo.json>".to_string())?;
                cases_file = Some(path.clone());
            }
            flag if flag.starts_with("--cases=") => {
                let path = flag.trim_start_matches("--cases=").trim();
                if path.is_empty() {
                    return Err("Informe o caminho após --cases=<arquivo.json>".to_string());
                }
                cases_file = Some(path.to_string());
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
    Ok(CliArgs {
        structure_files,
        cases_file,
    })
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
