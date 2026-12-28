//! S29 — QA por jornada.
//!
//! Mapeia jornadas ponta a ponta (entrada, transições, saída e retorno ao app de origem,
//! incluindo vazio, cancelamento e interrupção), separa explicitamente o roteiro gerado das
//! observações importadas e confronta provas por passo registrando plataforma (`Android`,
//! `Windows`), ambiente, esperado, observado e estado (`Pass`, `Fail`, `NotRun`).
//! Não cria navegador nem executor e nunca aprova um fluxo apenas por compilação ou pelo roteiro.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Plataforma alvo da validação de jornada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QaPlatform {
    Android,
    Windows,
}

/// Estado de um passo ou plataforma na matriz de QA.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StepStatus {
    Pass,
    Fail,
    NotRun,
}

/// Papel de cada passo dentro da jornada ponta a ponta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JourneyStepKind {
    Entry,
    Transition,
    Output,
    ReturnToOrigin,
    EmptyInput,
    Cancel,
    Interruption,
}

/// Passo definido no roteiro de QA (separado de qualquer observação importada).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JourneyStep {
    pub id: String,
    pub order: usize,
    pub kind: JourneyStepKind,
    pub action: String,
    pub expected: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disposable_data: Option<String>,
}

/// Roteiro ponta a ponta com dados descartáveis e plataformas alvo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JourneyScript {
    pub id: String,
    pub title: String,
    pub target_platforms: Vec<QaPlatform>,
    #[serde(default)]
    pub disposable_dataset: Vec<String>,
    pub steps: Vec<JourneyStep>,
}

/// Observação importada de uma execução real/externa (mantida separada do roteiro).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedObservation {
    pub step_id: String,
    pub platform: QaPlatform,
    pub environment: String,
    pub observed: String,
    /// Marca explícita quando a saída observada veio duplicada (resulta em `Fail`).
    #[serde(default)]
    pub duplicate_output: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_ref: Option<String>,
}

/// Linha da matriz resultante do confronto entre roteiro e provas importadas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JourneyStepResult {
    pub step_id: String,
    pub order: usize,
    pub kind: JourneyStepKind,
    pub platform: QaPlatform,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    pub expected: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed: Option<String>,
    pub status: StepStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Resumo agregado por plataforma.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformQaSummary {
    pub platform: QaPlatform,
    pub pass_count: usize,
    pub fail_count: usize,
    pub not_run_count: usize,
    pub status: StepStatus,
}

/// Matriz completa de QA por jornada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JourneyQaMatrix {
    pub script_id: String,
    pub script_title: String,
    pub executor_created: bool,
    pub approved_by_script_only: bool,
    pub covers_empty_cancel_interruption: bool,
    pub results: Vec<JourneyStepResult>,
    pub platform_summaries: Vec<PlatformQaSummary>,
}

/// Confronta o roteiro `script` com as `observations` importadas, produzindo a matriz por passo e
/// por plataforma sem criar executor nem aprovar apenas pela existência do roteiro.
#[must_use]
pub fn evaluate_journey_qa(
    script: &JourneyScript,
    observations: &[ImportedObservation],
) -> JourneyQaMatrix {
    let mut grouped: BTreeMap<(&str, QaPlatform), Vec<&ImportedObservation>> = BTreeMap::new();
    for obs in observations {
        grouped
            .entry((obs.step_id.as_str(), obs.platform))
            .or_default()
            .push(obs);
    }

    let mut steps_sorted = script.steps.clone();
    steps_sorted.sort_by_key(|s| s.order);

    let has_empty = steps_sorted
        .iter()
        .any(|s| s.kind == JourneyStepKind::EmptyInput);
    let has_cancel = steps_sorted
        .iter()
        .any(|s| s.kind == JourneyStepKind::Cancel);
    let has_interruption = steps_sorted
        .iter()
        .any(|s| s.kind == JourneyStepKind::Interruption);

    let mut results = Vec::new();
    let mut platform_summaries = Vec::new();

    for &platform in &script.target_platforms {
        let mut pass_count = 0usize;
        let mut fail_count = 0usize;
        let mut not_run_count = 0usize;

        for step in &steps_sorted {
            let matching = grouped
                .get(&(step.id.as_str(), platform))
                .map(Vec::as_slice)
                .unwrap_or(&[]);

            let row = if matching.is_empty() {
                not_run_count += 1;
                JourneyStepResult {
                    step_id: step.id.clone(),
                    order: step.order,
                    kind: step.kind,
                    platform,
                    environment: None,
                    expected: step.expected.clone(),
                    observed: None,
                    status: StepStatus::NotRun,
                    reason: Some("Sem observação importada para esta plataforma.".into()),
                }
            } else if matching.len() > 1 || matching.iter().any(|o| o.duplicate_output) {
                fail_count += 1;
                let first = matching[0];
                let combined_observed = matching
                    .iter()
                    .map(|o| o.observed.as_str())
                    .collect::<Vec<_>>()
                    .join(" | ");
                JourneyStepResult {
                    step_id: step.id.clone(),
                    order: step.order,
                    kind: step.kind,
                    platform,
                    environment: Some(first.environment.clone()),
                    expected: step.expected.clone(),
                    observed: Some(combined_observed),
                    status: StepStatus::Fail,
                    reason: Some("Saída duplicada detectada para o mesmo passo.".into()),
                }
            } else {
                let obs = matching[0];
                if normalize(&obs.observed) == normalize(&step.expected) {
                    pass_count += 1;
                    JourneyStepResult {
                        step_id: step.id.clone(),
                        order: step.order,
                        kind: step.kind,
                        platform,
                        environment: Some(obs.environment.clone()),
                        expected: step.expected.clone(),
                        observed: Some(obs.observed.clone()),
                        status: StepStatus::Pass,
                        reason: None,
                    }
                } else {
                    fail_count += 1;
                    JourneyStepResult {
                        step_id: step.id.clone(),
                        order: step.order,
                        kind: step.kind,
                        platform,
                        environment: Some(obs.environment.clone()),
                        expected: step.expected.clone(),
                        observed: Some(obs.observed.clone()),
                        status: StepStatus::Fail,
                        reason: Some("Resultado observado diverge do esperado.".into()),
                    }
                }
            };
            results.push(row);
        }

        let status = if fail_count > 0 {
            StepStatus::Fail
        } else if not_run_count > 0 || steps_sorted.is_empty() {
            StepStatus::NotRun
        } else {
            StepStatus::Pass
        };

        platform_summaries.push(PlatformQaSummary {
            platform,
            pass_count,
            fail_count,
            not_run_count,
            status,
        });
    }

    JourneyQaMatrix {
        script_id: script.id.clone(),
        script_title: script.title.clone(),
        executor_created: false,
        approved_by_script_only: false,
        covers_empty_cancel_interruption: has_empty && has_cancel && has_interruption,
        results,
        platform_summaries,
    }
}

fn normalize(text: &str) -> String {
    text.split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cps29_script() -> JourneyScript {
        JourneyScript {
            id: "journey-cps29".into(),
            title: "Selecionar -> projeto -> refinar -> responder -> devolver".into(),
            target_platforms: vec![QaPlatform::Android, QaPlatform::Windows],
            disposable_dataset: vec![
                "Texto descartável de teste para refinar".into(),
                "Projeto descartável sandbox-qa".into(),
            ],
            steps: vec![
                JourneyStep {
                    id: "step-select".into(),
                    order: 1,
                    kind: JourneyStepKind::Entry,
                    action: "Selecionar texto descartável no aplicativo de origem".into(),
                    expected: "Texto selecionado entra no editor do PromptLens".into(),
                    disposable_data: Some("Texto descartável de teste".into()),
                },
                JourneyStep {
                    id: "step-project".into(),
                    order: 2,
                    kind: JourneyStepKind::Transition,
                    action: "Escolher projeto descartável sandbox-qa".into(),
                    expected: "Contexto do projeto sandbox-qa aplicado".into(),
                    disposable_data: Some("sandbox-qa".into()),
                },
                JourneyStep {
                    id: "step-refine".into(),
                    order: 3,
                    kind: JourneyStepKind::Transition,
                    action: "Refinar o prompt no modo padrão".into(),
                    expected: "Prompt refinado exibido sem alterar o original".into(),
                    disposable_data: None,
                },
                JourneyStep {
                    id: "step-respond".into(),
                    order: 4,
                    kind: JourneyStepKind::Output,
                    action: "Gerar resposta única a partir do prompt refinado".into(),
                    expected: "Resposta única pronta para devolução".into(),
                    disposable_data: None,
                },
                JourneyStep {
                    id: "step-return".into(),
                    order: 5,
                    kind: JourneyStepKind::ReturnToOrigin,
                    action: "Devolver texto final ao aplicativo de origem".into(),
                    expected: "Texto devolvido uma única vez ao campo de origem".into(),
                    disposable_data: None,
                },
                JourneyStep {
                    id: "step-empty".into(),
                    order: 6,
                    kind: JourneyStepKind::EmptyInput,
                    action: "Acionar fluxo com seleção vazia".into(),
                    expected: "Avisa que falta texto e permanece sem enviar".into(),
                    disposable_data: Some(String::new()),
                },
                JourneyStep {
                    id: "step-cancel".into(),
                    order: 7,
                    kind: JourneyStepKind::Cancel,
                    action: "Cancelar antes de devolver".into(),
                    expected: "Retorna ao aplicativo de origem sem alterar o campo".into(),
                    disposable_data: None,
                },
                JourneyStep {
                    id: "step-interrupt".into(),
                    order: 8,
                    kind: JourneyStepKind::Interruption,
                    action: "Simular interrupção do sistema antes da devolução".into(),
                    expected: "Rascunho preservado sem devolução duplicada ao retomar".into(),
                    disposable_data: None,
                },
            ],
        }
    }

    #[test]
    fn cps29_full_journey_with_interruption_android_proof_leaves_windows_not_run() {
        let script = cps29_script();

        // Sem observações importadas, roteiro sozinho não aprova nenhuma plataforma.
        let script_only = evaluate_journey_qa(&script, &[]);
        assert!(!script_only.executor_created);
        assert!(!script_only.approved_by_script_only);
        assert!(script_only.covers_empty_cancel_interruption);
        assert!(
            script_only
                .platform_summaries
                .iter()
                .all(|s| s.status == StepStatus::NotRun)
        );

        // Importa provas apenas do Android cobrindo todos os 8 passos (incluindo interrupção).
        let android_obs: Vec<ImportedObservation> = script
            .steps
            .iter()
            .map(|step| ImportedObservation {
                step_id: step.id.clone(),
                platform: QaPlatform::Android,
                environment: "Android 15 API 35 (Pixel 8)".into(),
                observed: step.expected.clone(),
                duplicate_output: false,
                evidence_ref: Some(format!("android-log-{}.txt", step.id)),
            })
            .collect();

        let matrix = evaluate_journey_qa(&script, &android_obs);
        let android_summary = matrix
            .platform_summaries
            .iter()
            .find(|s| s.platform == QaPlatform::Android)
            .unwrap();
        let windows_summary = matrix
            .platform_summaries
            .iter()
            .find(|s| s.platform == QaPlatform::Windows)
            .unwrap();

        assert_eq!(android_summary.status, StepStatus::Pass);
        assert_eq!(android_summary.pass_count, 8);
        assert_eq!(android_summary.fail_count, 0);
        assert_eq!(android_summary.not_run_count, 0);

        // Prova só do Android deixa Windows estritamente NotRun.
        assert_eq!(windows_summary.status, StepStatus::NotRun);
        assert_eq!(windows_summary.pass_count, 0);
        assert_eq!(windows_summary.fail_count, 0);
        assert_eq!(windows_summary.not_run_count, 8);
        assert!(
            matrix
                .results
                .iter()
                .filter(|r| r.platform == QaPlatform::Windows)
                .all(|r| r.status == StepStatus::NotRun && r.observed.is_none())
        );
    }

    #[test]
    fn cps29_duplicate_output_results_in_fail() {
        let script = cps29_script();

        // Caso A: flag explícita `duplicate_output: true` no passo de devolução.
        let mut obs = vec![ImportedObservation {
            step_id: "step-return".into(),
            platform: QaPlatform::Android,
            environment: "Android 15 API 35".into(),
            observed: "Texto devolvido duas vezes no campo de origem".into(),
            duplicate_output: true,
            evidence_ref: Some("dup-1.png".into()),
        }];

        // Caso B: duas observações duplicadas para o mesmo passo no Windows.
        obs.push(ImportedObservation {
            step_id: "step-return".into(),
            platform: QaPlatform::Windows,
            environment: "Windows 11 24H2".into(),
            observed: "Texto devolvido uma única vez ao campo de origem".into(),
            duplicate_output: false,
            evidence_ref: Some("win-dup-a.txt".into()),
        });
        obs.push(ImportedObservation {
            step_id: "step-return".into(),
            platform: QaPlatform::Windows,
            environment: "Windows 11 24H2".into(),
            observed: "Texto devolvido uma única vez ao campo de origem".into(),
            duplicate_output: false,
            evidence_ref: Some("win-dup-b.txt".into()),
        });

        let matrix = evaluate_journey_qa(&script, &obs);
        for platform in [QaPlatform::Android, QaPlatform::Windows] {
            let return_row = matrix
                .results
                .iter()
                .find(|r| r.step_id == "step-return" && r.platform == platform)
                .unwrap();
            assert_eq!(return_row.status, StepStatus::Fail);
            assert!(
                return_row
                    .reason
                    .as_deref()
                    .is_some_and(|r| r.contains("duplicada"))
            );

            let summary = matrix
                .platform_summaries
                .iter()
                .find(|s| s.platform == platform)
                .unwrap();
            assert_eq!(summary.status, StepStatus::Fail);
            assert_eq!(summary.fail_count, 1);
        }
    }
}
