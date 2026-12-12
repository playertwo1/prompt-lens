//! Compara a montagem local de duas estruturas. Nenhum provedor é chamado.
use promptlens_core::{
    context::format::build_user_message,
    prompts::{SystemPromptInput, build_system_prompt},
    rules::Structure,
};

const CASES: [(&str, &str, &str, &str, &str); 2] = [
    (
        "Corrija o erro em src/ação.rs e preserve os dados.",
        "src/ação.rs",
        "preserve os dados",
        "pt",
        "Portuguese",
    ),
    (
        "Review auth.ts and do not change the public API.",
        "auth.ts",
        "do not change the public API",
        "en",
        "English",
    ),
];

fn checks(
    system: &str,
    user: &str,
    file: &str,
    constraint: &str,
    language: &str,
    sections: &[String],
) -> [bool; 4] {
    [
        user.contains(file),
        user.contains(constraint),
        system.contains(&format!("Write the final prompt in {language}.")),
        !sections.is_empty()
            && sections
                .iter()
                .all(|s| !s.trim().is_empty() && system.contains(s.trim())),
    ]
}

fn evaluate(structure: &Structure) -> bool {
    let mut passed = true;
    for (request, file, constraint, code, language) in CASES {
        let system = build_system_prompt(&SystemPromptInput {
            structure: Some(structure),
            language: code,
            request_for_lang: request,
            ..Default::default()
        });
        let user = build_user_message(&[], request, &[], &[]);
        let scores = checks(
            &system,
            &user,
            file,
            constraint,
            language,
            &structure.sections,
        );
        println!(
            "{} | {code} | arquivo {} | restrição {} | idioma {} | seções {} | {} chars",
            structure.label,
            scores[0],
            scores[1],
            scores[2],
            scores[3],
            system.chars().count()
        );
        passed &= scores.iter().all(|x| *x);
    }
    passed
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
    let results: Vec<_> = variants.iter().map(evaluate).collect();
    if results.contains(&false) {
        return Err("Falha na montagem das instruções".into());
    }
    Ok(())
}

#[test]
fn detects_lost_requirements() {
    assert_eq!(
        checks(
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
