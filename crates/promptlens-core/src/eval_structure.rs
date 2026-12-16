//! Avaliador determinístico e 100% offline de estruturas de prompt.
//!
//! Monta os prompts `system` e `user` para casos sintéticos em português e inglês e verifica
//! se nomes de arquivos, restrições, instruções de idioma e todas as seções obrigatórias
//! permanecem intactos — sem realizar nenhuma chamada de rede ou invocar provedores.

use crate::context::format::build_user_message;
use crate::prompts::{SystemPromptInput, build_system_prompt};
use crate::rules::Structure;

/// Caso sintético usado na avaliação offline de estruturas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvalCase {
    pub request: &'static str,
    pub file: &'static str,
    pub constraint: &'static str,
    pub language_code: &'static str,
    pub language_name: &'static str,
}

/// Casos sintéticos padrão (PT-BR e EN).
pub const SYNTHETIC_CASES: [EvalCase; 2] = [
    EvalCase {
        request: "Corrija o erro em src/ação.rs e preserve os dados.",
        file: "src/ação.rs",
        constraint: "preserve os dados",
        language_code: "pt",
        language_name: "Portuguese",
    },
    EvalCase {
        request: "Review auth.ts and do not change the public API.",
        file: "auth.ts",
        constraint: "do not change the public API",
        language_code: "en",
        language_name: "English",
    },
];

/// Resultado das 4 verificações determinísticas para um caso sintético.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseCheckResult {
    pub language_code: &'static str,
    pub language_name: &'static str,
    pub keeps_file: bool,
    pub keeps_constraint: bool,
    pub keeps_language: bool,
    pub keeps_sections: bool,
    pub system_chars: usize,
}

impl CaseCheckResult {
    /// `true` quando todas as 4 verificações passaram.
    pub fn passed(&self) -> bool {
        self.keeps_file && self.keeps_constraint && self.keeps_language && self.keeps_sections
    }

    /// Quantidade de verificações aprovadas (0..=4).
    pub fn passed_count(&self) -> usize {
        [
            self.keeps_file,
            self.keeps_constraint,
            self.keeps_language,
            self.keeps_sections,
        ]
        .into_iter()
        .filter(|ok| *ok)
        .count()
    }
}

/// Relatório completo da avaliação offline de uma [`Structure`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureEvalReport {
    pub structure_id: String,
    pub structure_label: String,
    pub cases: Vec<CaseCheckResult>,
}

impl StructureEvalReport {
    /// `true` quando todos os casos sintéticos passaram integralmente.
    pub fn passed(&self) -> bool {
        !self.cases.is_empty() && self.cases.iter().all(CaseCheckResult::passed)
    }

    /// Comprimento médio em caracteres do prompt de sistema montado.
    pub fn avg_system_chars(&self) -> usize {
        if self.cases.is_empty() {
            return 0;
        }
        let total: usize = self.cases.iter().map(|c| c.system_chars).sum();
        total / self.cases.len()
    }
}

/// Verifica se o prompt montado preserva arquivo, restrição, idioma e seções da estrutura.
pub fn check_prompt_assembly(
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

/// Avalia uma estrutura de prompt contra todos os [`SYNTHETIC_CASES`] sem chamadas de rede.
pub fn evaluate_structure(structure: &Structure) -> StructureEvalReport {
    let cases = SYNTHETIC_CASES
        .iter()
        .map(|case| {
            let system = build_system_prompt(&SystemPromptInput {
                structure: Some(structure),
                language: case.language_code,
                request_for_lang: case.request,
                ..Default::default()
            });
            let user = build_user_message(&[], case.request, &[], &[]);
            let scores = check_prompt_assembly(
                &system,
                &user,
                case.file,
                case.constraint,
                case.language_name,
                &structure.sections,
            );
            CaseCheckResult {
                language_code: case.language_code,
                language_name: case.language_name,
                keeps_file: scores[0],
                keeps_constraint: scores[1],
                keeps_language: scores[2],
                keeps_sections: scores[3],
                system_chars: system.chars().count(),
            }
        })
        .collect();

    StructureEvalReport {
        structure_id: structure.id.clone(),
        structure_label: structure.label.clone(),
        cases,
    }
}

/// Avalia duas estruturas lado a lado offline.
pub fn compare_structures(
    a: &Structure,
    b: &Structure,
) -> (StructureEvalReport, StructureEvalReport) {
    (evaluate_structure(a), evaluate_structure(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::built_in_structures;

    #[test]
    fn detects_lost_requirements() {
        assert_eq!(
            check_prompt_assembly(
                "Goal",
                "auth.ts",
                "auth.ts",
                "preserve",
                "English",
                &["Goal".into()],
            ),
            [true, false, false, true]
        );
    }

    #[test]
    fn built_in_structures_pass_all_synthetic_cases() {
        for structure in built_in_structures() {
            let report = evaluate_structure(&structure);
            assert!(
                report.passed(),
                "built-in structure '{}' failed: {:?}",
                structure.id,
                report.cases
            );
            assert_eq!(report.cases.len(), SYNTHETIC_CASES.len());
            assert!(report.avg_system_chars() > 0);
            for case in &report.cases {
                assert_eq!(case.passed_count(), 4);
                assert!(case.system_chars > 0);
            }
        }
    }

    #[test]
    fn empty_or_blank_sections_fail_sections_check() {
        let empty = Structure {
            id: "empty".into(),
            label: "Empty".into(),
            sections: vec![],
        };
        let report = evaluate_structure(&empty);
        assert!(!report.passed());
        for case in &report.cases {
            assert!(case.keeps_file);
            assert!(case.keeps_constraint);
            assert!(case.keeps_language);
            assert!(!case.keeps_sections);
            assert_eq!(case.passed_count(), 3);
        }

        let blank = Structure {
            id: "blank".into(),
            label: "Blank".into(),
            sections: vec!["Goal".into(), "   ".into()],
        };
        let blank_report = evaluate_structure(&blank);
        assert!(!blank_report.passed());
        assert!(blank_report.cases.iter().all(|c| !c.keeps_sections));
    }

    #[test]
    fn compare_structures_reports_both_variants_with_char_counts() {
        let short = Structure {
            id: "a".into(),
            label: "Short".into(),
            sections: vec!["Goal".into(), "Steps".into()],
        };
        let detailed = Structure {
            id: "b".into(),
            label: "Detailed".into(),
            sections: vec![
                "Goal".into(),
                "Constraints".into(),
                "Edge Cases".into(),
                "Tests".into(),
            ],
        };
        let (rep_a, rep_b) = compare_structures(&short, &detailed);
        assert!(rep_a.passed());
        assert!(rep_b.passed());
        assert_eq!(rep_a.structure_id, "a");
        assert_eq!(rep_b.structure_id, "b");
        assert!(rep_b.avg_system_chars() > rep_a.avg_system_chars());
    }
}
