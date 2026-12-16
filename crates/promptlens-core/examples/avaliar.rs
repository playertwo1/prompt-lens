//! Compara a montagem local de duas estruturas. Nenhum provedor é chamado.
use promptlens_core::{
    eval_structure::{StructureEvalReport, evaluate_structure},
    rules::Structure,
};

fn print_report(report: &StructureEvalReport) -> bool {
    for case in &report.cases {
        println!(
            "{} | {} | arquivo {} | restrição {} | idioma {} | seções {} | {} chars",
            report.structure_label,
            case.language_code,
            case.keeps_file,
            case.keeps_constraint,
            case.keeps_language,
            case.keeps_sections,
            case.system_chars
        );
    }
    report.passed()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let variants = match args.as_slice() {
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
        _ => return Err("Informe dois arquivos JSON ou nenhum".into()),
    };
    let results: Vec<_> = variants
        .iter()
        .map(evaluate_structure)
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
