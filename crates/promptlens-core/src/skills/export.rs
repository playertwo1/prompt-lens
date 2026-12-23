//! Exportação das decisões em Markdown e diferença por linha entre o original e a proposta.

use std::fmt;
use std::fmt::Write as _;

use crate::i18n::Lang;

use super::interview::{
    AssessmentVerdict, Decision, DecisionStatus, FindingKind, Interview, QualityFinding,
};
use super::protocol::with_open_items;

/// Títulos já traduzidos do documento de decisões.
#[derive(Debug, Clone, Copy)]
pub struct InterviewExportLabels<'a> {
    pub title: &'a str,
    pub goal: &'a str,
    pub decided: &'a str,
    pub open: &'a str,
    pub reason: &'a str,
    pub discarded: &'a str,
    pub review: &'a str,
    pub assessment: &'a str,
    pub facts: &'a str,
    pub assumptions: &'a str,
    pub gaps: &'a str,
    pub experiment: &'a str,
    pub abandon: &'a str,
    pub verdict: &'a str,
    pub pending_findings: &'a str,
    pub bug_investigation: &'a str,
    pub regression_proven: &'a str,
    pub regression_missing: &'a str,
    pub bug_version: &'a str,
    pub bug_environment: &'a str,
    pub bug_steps: &'a str,
    pub bug_expected: &'a str,
    pub bug_observed: &'a str,
    pub bug_frequency: &'a str,
    pub bug_evidence: &'a str,
    pub bug_hypothesis: &'a str,
    pub bug_rival: &'a str,
    pub bug_collect: &'a str,
    pub verdict_avancar: &'a str,
    pub verdict_experimentar: &'a str,
    pub verdict_adiar: &'a str,
    pub verdict_encerrar: &'a str,
    pub kind_ausencia: &'a str,
    pub kind_ambiguidade: &'a str,
    pub kind_contradicao: &'a str,
}

impl InterviewExportLabels<'static> {
    /// Rótulos traduzidos para exportação no idioma escolhido.
    pub fn for_lang(lang: Lang) -> Self {
        match lang {
            Lang::PtBr => Self {
                title: "Decisões",
                goal: "Pedido original",
                decided: "Decididas",
                open: "Pontos em aberto",
                reason: "Motivo",
                discarded: "Descartadas",
                review: "em revisão, antes",
                assessment: "Parecer da ideia",
                facts: "Fatos com fonte citada pela IA (confira)",
                assumptions: "Suposições",
                gaps: "Lacunas",
                experiment: "Experimento sugerido",
                abandon: "Critério de abandono",
                verdict: "Sua decisão",
                pending_findings: "Pendências de qualidade",
                bug_investigation: "Investigação de bug",
                regression_proven: "Regressão comprovada na mesma configuração.",
                regression_missing: "Sem prova de regressão (exige antes falhando e depois passando na mesma configuração).",
                bug_version: "Versão",
                bug_environment: "Ambiente",
                bug_steps: "Passos mínimos",
                bug_expected: "Esperado",
                bug_observed: "Observado",
                bug_frequency: "Frequência",
                bug_evidence: "Evidências observadas",
                bug_hypothesis: "Hipótese principal",
                bug_rival: "Hipótese rival",
                bug_collect: "Instruções de coleta",
                verdict_avancar: "Avançar",
                verdict_experimentar: "Experimentar",
                verdict_adiar: "Adiar",
                verdict_encerrar: "Encerrar",
                kind_ausencia: "Ausência",
                kind_ambiguidade: "Ambiguidade",
                kind_contradicao: "Contradição",
            },
            Lang::En => Self {
                title: "Decisions",
                goal: "Original request",
                decided: "Decided",
                open: "Open points",
                reason: "Reason",
                discarded: "Discarded",
                review: "under review, before",
                assessment: "Idea assessment",
                facts: "Facts with sources cited by the AI (verify)",
                assumptions: "Assumptions",
                gaps: "Gaps",
                experiment: "Suggested experiment",
                abandon: "Abandon criterion",
                verdict: "Your decision",
                pending_findings: "Pending quality findings",
                bug_investigation: "Bug investigation",
                regression_proven: "Regression proven under the same configuration.",
                regression_missing: "No regression proof yet (requires failing before and passing after on the same configuration).",
                bug_version: "Version",
                bug_environment: "Environment",
                bug_steps: "Minimal steps",
                bug_expected: "Expected",
                bug_observed: "Observed",
                bug_frequency: "Frequency",
                bug_evidence: "Observed evidence",
                bug_hypothesis: "Primary hypothesis",
                bug_rival: "Rival hypothesis",
                bug_collect: "Collection instructions",
                verdict_avancar: "Proceed",
                verdict_experimentar: "Experiment",
                verdict_adiar: "Defer",
                verdict_encerrar: "Close",
                kind_ausencia: "Omission",
                kind_ambiguidade: "Ambiguity",
                kind_contradicao: "Contradiction",
            },
        }
    }
}

impl<'a> InterviewExportLabels<'a> {
    fn verdict_name(&self, verdict: AssessmentVerdict) -> &'a str {
        match verdict {
            AssessmentVerdict::Avancar => self.verdict_avancar,
            AssessmentVerdict::Experimentar => self.verdict_experimentar,
            AssessmentVerdict::Adiar => self.verdict_adiar,
            AssessmentVerdict::Encerrar => self.verdict_encerrar,
        }
    }

    fn finding_kind_name(&self, kind: FindingKind) -> &'a str {
        match kind {
            FindingKind::Ausencia => self.kind_ausencia,
            FindingKind::Ambiguidade => self.kind_ambiguidade,
            FindingKind::Contradicao => self.kind_contradicao,
        }
    }
}

impl Interview {
    /// Decisões com motivo, alternativas descartadas, avaliação (S11), pendências (S13) e bug (S14).
    pub fn to_markdown(&self, labels: &InterviewExportLabels<'_>) -> String {
        let mut out = format!(
            "# {}\n\n## {}\n\n{}\n",
            labels.title, labels.goal, self.goal
        );
        if let Some(a) = self
            .assessment
            .as_ref()
            .map(|a| a.normalized())
            .filter(|a| !a.is_empty())
        {
            let _ = write!(out, "\n## {}\n", labels.assessment);
            if let Some(v) = a.verdict {
                let _ = write!(out, "\n- {}: {}", labels.verdict, labels.verdict_name(v));
                if let Some(r) = &a.reason {
                    let _ = write!(out, " — {r}");
                }
                out.push('\n');
            }
            if !a.facts.is_empty() {
                let _ = write!(out, "\n### {}\n\n", labels.facts);
                for f in &a.facts {
                    let _ = writeln!(out, "- {} ({})", f.text, f.source);
                }
            }
            if !a.assumptions.is_empty() {
                let _ = write!(out, "\n### {}\n\n", labels.assumptions);
                for item in &a.assumptions {
                    let _ = writeln!(out, "- {item}");
                }
            }
            if !a.gaps.is_empty() {
                let _ = write!(out, "\n### {}\n\n", labels.gaps);
                for item in &a.gaps {
                    let _ = writeln!(out, "- {item}");
                }
            }
            if let Some(e) = &a.experiment {
                let _ = write!(out, "\n### {}\n\n", labels.experiment);
                if !e.action.is_empty() {
                    let _ = writeln!(out, "- {}", e.action);
                }
                if !e.abandon.is_empty() {
                    let _ = writeln!(out, "- {}: {}", labels.abandon, e.abandon);
                }
            }
        }
        let decided: Vec<&Decision> = self.decided().collect();
        if !decided.is_empty() {
            let _ = write!(out, "\n## {}\n", labels.decided);
        }
        for d in decided {
            let answer = d.answer.as_deref().unwrap_or_default();
            let _ = write!(out, "\n### {}\n\n{answer}\n", d.question);
            if let Some(reason) = &d.reason {
                let _ = write!(out, "\n- {}: {reason}\n", labels.reason);
            }
            let discarded: Vec<&str> = d.discarded().map(|o| o.title.as_str()).collect();
            if !discarded.is_empty() {
                out.push_str(if d.reason.is_none() { "\n- " } else { "- " });
                let _ = writeln!(out, "{}: {}", labels.discarded, discarded.join("; "));
            }
        }
        if self.open().next().is_some() {
            let _ = write!(out, "\n## {}\n\n", labels.open);
        }
        for d in self.open() {
            let _ = write!(out, "- {}", d.question);
            if d.status == DecisionStatus::Review {
                let answer = d.answer.as_deref().unwrap_or_default();
                let _ = write!(out, " ({}: {answer})", labels.review);
            }
            out.push('\n');
        }
        let pending: Vec<&QualityFinding> = self.pending_findings().collect();
        if !pending.is_empty() {
            let _ = write!(out, "\n## {}\n\n", labels.pending_findings);
            for f in pending {
                let _ = write!(out, "- [{}] {}", labels.finding_kind_name(f.kind), f.why);
                if !f.question.is_empty() {
                    let _ = write!(out, " — {}", f.question);
                }
                out.push('\n');
            }
        }
        if let Some(b) = self
            .bug
            .as_ref()
            .map(|b| b.normalized())
            .filter(|b| !b.is_empty())
        {
            let _ = write!(out, "\n## {}\n\n", labels.bug_investigation);
            if let Some(v) = &b.version {
                let _ = writeln!(out, "- {}: {v}", labels.bug_version);
            }
            if let Some(v) = &b.environment {
                let _ = writeln!(out, "- {}: {v}", labels.bug_environment);
            }
            if let Some(v) = &b.steps {
                let _ = writeln!(out, "- {}: {v}", labels.bug_steps);
            }
            if let Some(v) = &b.expected {
                let _ = writeln!(out, "- {}: {v}", labels.bug_expected);
            }
            if let Some(v) = &b.observed {
                let _ = writeln!(out, "- {}: {v}", labels.bug_observed);
            }
            if let Some(v) = &b.frequency {
                let _ = writeln!(out, "- {}: {v}", labels.bug_frequency);
            }
            if let Some(d) = &b.diagnosis {
                if !d.evidence.is_empty() {
                    let _ = writeln!(out, "- {}: {}", labels.bug_evidence, d.evidence.join("; "));
                }
                if let Some(h) = &d.hypothesis {
                    let _ = writeln!(out, "- {}: {h}", labels.bug_hypothesis);
                }
                if let Some(r) = &d.rival {
                    let _ = writeln!(out, "- {}: {r}", labels.bug_rival);
                }
                if !d.collect.is_empty() {
                    let _ = writeln!(out, "- {}: {}", labels.bug_collect, d.collect.join("; "));
                }
            }
            let _ = writeln!(
                out,
                "- {}",
                if b.regression_proven() {
                    labels.regression_proven
                } else {
                    labels.regression_missing
                }
            );
        }
        out
    }

    /// Exporta o prompt revisado levando explicitamente todas as pendências de qualidade (S13).
    pub fn export_prompt_with_pending_findings(&self, heading: &str) -> String {
        with_open_items(&self.goal, self, heading)
    }

    /// Prompt de correção limitado ao caso e à regressão (S14).
    /// Retorna `None` enquanto o diagnóstico não tiver reprodução e aprovação explícita da pessoa.
    pub fn bug_fix_prompt(&self, lang: Lang) -> Option<String> {
        let b = self.bug.as_ref()?.normalized();
        if !b.approved || !b.has_reproduction() {
            return None;
        }
        let mut out = String::new();
        match lang {
            Lang::PtBr => {
                out.push_str("# Correção limitada ao caso\n\n## Relato\n");
                if let Some(v) = &b.version {
                    let _ = writeln!(out, "- Versão: {v}");
                }
                if let Some(v) = &b.environment {
                    let _ = writeln!(out, "- Ambiente: {v}");
                }
                let _ = writeln!(
                    out,
                    "- Passos mínimos: {}",
                    b.steps.as_deref().unwrap_or_default()
                );
                if let Some(v) = &b.expected {
                    let _ = writeln!(out, "- Esperado: {v}");
                }
                let _ = writeln!(
                    out,
                    "- Observado: {}",
                    b.observed.as_deref().unwrap_or_default()
                );
                if let Some(v) = &b.frequency {
                    let _ = writeln!(out, "- Frequência: {v}");
                }
                if let Some(d) = &b.diagnosis {
                    out.push_str("\n## Diagnóstico aprovado\n");
                    if !d.evidence.is_empty() {
                        let _ = writeln!(out, "- Evidências: {}", d.evidence.join("; "));
                    }
                    if let Some(h) = &d.hypothesis {
                        let _ = writeln!(out, "- Hipótese principal: {h}");
                    }
                    if let Some(r) = &d.rival {
                        let _ = writeln!(out, "- Hipótese rival: {r}");
                    }
                    let _ = writeln!(
                        out,
                        "- Certeza da causa: {}",
                        if d.certain { "confirmada" } else { "incerta" }
                    );
                }
                out.push_str("\n## Regressão\n");
                if b.regression_proven()
                    && let (Some(before), Some(after)) = (&b.before, &b.after)
                {
                    let _ = writeln!(
                        out,
                        "- Prova de regressão confirmada na configuração {} (antes: {}, depois: {}).",
                        before.config, before.result, after.result
                    );
                } else {
                    out.push_str("- Sem prova de regressão completa (exige antes e depois na mesma configuração, falhou antes e passou depois).\n");
                }
                out.push_str("- Restrição: limitar a correção a este caso e ao teste de regressão, sem publicar issue ou PR.");
            }
            Lang::En => {
                out.push_str("# Scoped bug fix\n\n## Report\n");
                if let Some(v) = &b.version {
                    let _ = writeln!(out, "- Version: {v}");
                }
                if let Some(v) = &b.environment {
                    let _ = writeln!(out, "- Environment: {v}");
                }
                let _ = writeln!(
                    out,
                    "- Minimal steps: {}",
                    b.steps.as_deref().unwrap_or_default()
                );
                if let Some(v) = &b.expected {
                    let _ = writeln!(out, "- Expected: {v}");
                }
                let _ = writeln!(
                    out,
                    "- Observed: {}",
                    b.observed.as_deref().unwrap_or_default()
                );
                if let Some(v) = &b.frequency {
                    let _ = writeln!(out, "- Frequency: {v}");
                }
                if let Some(d) = &b.diagnosis {
                    out.push_str("\n## Approved diagnosis\n");
                    if !d.evidence.is_empty() {
                        let _ = writeln!(out, "- Observed evidence: {}", d.evidence.join("; "));
                    }
                    if let Some(h) = &d.hypothesis {
                        let _ = writeln!(out, "- Primary hypothesis: {h}");
                    }
                    if let Some(r) = &d.rival {
                        let _ = writeln!(out, "- Rival hypothesis: {r}");
                    }
                    let _ = writeln!(
                        out,
                        "- Cause certainty: {}",
                        if d.certain { "confirmed" } else { "uncertain" }
                    );
                }
                out.push_str("\n## Regression\n");
                if b.regression_proven()
                    && let (Some(before), Some(after)) = (&b.before, &b.after)
                {
                    let _ = writeln!(
                        out,
                        "- Regression proof confirmed on configuration {} (before: {}, after: {}).",
                        before.config, before.result, after.result
                    );
                } else {
                    out.push_str("- No complete regression proof yet (requires failing before and passing after on the same configuration).\n");
                }
                out.push_str("- Constraint: limit the fix to this case and its regression test, without publishing an issue or PR.");
            }
        }
        Some(out.trim().to_string())
    }
}

/// Tipo de uma linha da comparação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Same,
    Removed,
    Added,
}

/// Uma linha da comparação.
#[derive(Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
}

impl fmt::Debug for DiffLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiffLine")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

const MAX_DIFF_CELLS: usize = 1_000_000;

/// Diferença por linha. Textos muito longos caem em remoção e inclusão inteiras.
pub fn line_diff(before: &str, after: &str) -> Vec<DiffLine> {
    let split = |text| str::split(text, '\n').map(|l: &str| l.trim_end_matches('\r'));
    let a: Vec<&str> = split(before.trim()).collect();
    let b: Vec<&str> = split(after.trim()).collect();
    let line = |kind, text: &str| DiffLine {
        kind,
        text: text.to_string(),
    };
    if a.len().saturating_mul(b.len()) > MAX_DIFF_CELLS {
        let removed = a.iter().map(|t| line(DiffKind::Removed, t));
        return removed
            .chain(b.iter().map(|t| line(DiffKind::Added, t)))
            .collect();
    }
    let width = b.len() + 1;
    // Tamanho da maior subsequência comum a partir de (i, j).
    let mut common = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i * width + j] = if a[i] == b[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            out.push(line(DiffKind::Same, a[i]));
            i += 1;
            j += 1;
        } else if j >= b.len()
            || (i < a.len() && common[(i + 1) * width + j] >= common[i * width + j + 1])
        {
            out.push(line(DiffKind::Removed, a[i]));
            i += 1;
        } else {
            out.push(line(DiffKind::Added, b[j]));
            j += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::catalog::SkillRef;
    use crate::skills::interview::DecisionOption;
    use crate::skills::interview::tests::q;

    fn labels_pt() -> InterviewExportLabels<'static> {
        InterviewExportLabels {
            goal: "Pedido",
            open: "Em aberto",
            review: "antes",
            ..InterviewExportLabels::for_lang(Lang::PtBr)
        }
    }

    fn interview() -> Interview {
        let skill = SkillRef {
            id: "questionario".into(),
            version: 1,
            digest: None,
        };
        let mut i = Interview::new(skill, "Organizar a triagem");
        let options = ["Plantão", "Rodízio"]
            .map(|t| DecisionOption {
                title: t.into(),
                detail: String::new(),
            })
            .to_vec();
        i.decisions = vec![
            Decision {
                question: "Quem faz a triagem?".into(),
                options,
                ..q("dono", &[])
            },
            Decision {
                question: "Qual é o prazo?".into(),
                ..q("prazo", &["dono"])
            },
            Decision {
                question: "Qual canal?".into(),
                ..q("canal", &[])
            },
        ];
        i
    }

    #[test]
    fn exports_reason_discarded_review_and_open() {
        let mut i = interview();
        i.answer("dono", "Plantão", Some("já existe escala"));
        i.answer("prazo", "Um dia", None);
        i.answer("dono", "Rodízio", Some("divide a carga"));
        let text = i.to_markdown(&labels_pt());
        assert!(text.contains(
            "### Quem faz a triagem?\n\nRodízio\n\n- Motivo: divide a carga\n- Descartadas: Plantão"
        ));
        assert!(text.contains("- Qual é o prazo? (antes: Um dia)"));
        assert!(text.contains("- Qual canal?"));
    }

    #[test]
    fn no_decision_creates_no_empty_section() {
        let text = interview().to_markdown(&labels_pt());
        assert!(!text.contains("## Decididas"));
        assert!(text.starts_with("# Decisões\n\n## Pedido\n\nOrganizar a triagem\n"));
    }

    fn joined(diff: &[DiffLine], skip: DiffKind) -> String {
        let kept = diff
            .iter()
            .filter(|l| l.kind != skip)
            .map(|l| l.text.as_str());
        kept.collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn line_diff_preserves_both_texts() {
        let (before, after) = ("a\nb\nc", "a\nx\nc\nd");
        let diff = line_diff(before, after);
        assert_eq!(joined(&diff, DiffKind::Added), before);
        assert_eq!(joined(&diff, DiffKind::Removed), after);
        assert_eq!(diff.iter().filter(|l| l.kind == DiffKind::Same).count(), 2);
    }

    #[test]
    fn a_very_long_text_still_shows_both_sides() {
        let before = (0..2_000)
            .map(|n| format!("a{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let diff = line_diff(&before, &format!("{before}\nfim"));
        assert_eq!(
            diff.iter().filter(|l| l.kind == DiffKind::Removed).count(),
            2_000
        );
        assert_eq!(
            diff.iter().filter(|l| l.kind == DiffKind::Added).count(),
            2_001
        );
    }

    #[test]
    fn exports_s11_s13_s14_in_english_with_english_labels_only() {
        use crate::skills::interview::{
            AssessmentExperiment, AssessmentFact, BugDiagnosis, BugInvestigation, FindingStatus,
            IdeaAssessment, RegressionProof,
        };

        let mut i = interview();
        i.assessment = Some(IdeaAssessment {
            facts: vec![AssessmentFact {
                text: "Local storage".into(),
                source: "App history".into(),
            }],
            assumptions: vec!["Users switch devices".into()],
            gaps: vec!["No demand proof".into()],
            experiment: Some(AssessmentExperiment {
                action: "Track exports".into(),
                abandon: "Under 20%".into(),
            }),
            recommendation: Some(AssessmentVerdict::Experimentar),
            verdict: Some(AssessmentVerdict::Experimentar),
            reason: Some("Validate first".into()),
            based_on: 0,
            spec_session_id: None,
        });
        i.findings = vec![QualityFinding {
            id: "deadline".into(),
            kind: FindingKind::Ausencia,
            domain: "criteria".into(),
            quote: None,
            why: "Missing deadline".into(),
            question: "What is the max delay?".into(),
            status: FindingStatus::Pendente,
            note: None,
        }];
        i.bug = Some(BugInvestigation {
            version: Some("1.4.0".into()),
            environment: Some("Windows 11".into()),
            steps: Some("1. Send\n2. Restart".into()),
            expected: Some("Reply kept".into()),
            observed: Some("Reply lost".into()),
            frequency: Some("always".into()),
            diagnosis: Some(BugDiagnosis {
                evidence: vec!["flush skipped".into()],
                hypothesis: Some("unflushed write".into()),
                rival: Some("private mode".into()),
                certain: true,
                collect: vec!["capture shutdown log".into()],
            }),
            approved: true,
            before: None,
            after: Some(RegressionProof {
                config: "Win11".into(),
                result: "pass".into(),
            }),
        });

        let md = i.to_markdown(&InterviewExportLabels::for_lang(Lang::En));
        assert!(md.contains("## Idea assessment"));
        assert!(md.contains("- Your decision: Experiment — Validate first"));
        assert!(md.contains("### Facts with sources cited by the AI (verify)"));
        assert!(md.contains("### Assumptions"));
        assert!(md.contains("### Gaps"));
        assert!(md.contains("### Suggested experiment"));
        assert!(md.contains("- Abandon criterion: Under 20%"));
        assert!(md.contains("## Pending quality findings"));
        assert!(md.contains("- [Omission] Missing deadline — What is the max delay?"));
        assert!(md.contains("## Bug investigation"));
        assert!(md.contains("- Version: 1.4.0"));
        assert!(md.contains("- Minimal steps: 1. Send\n2. Restart"));
        assert!(md.contains("No regression proof yet"));
        // Nenhum rótulo em português deve vazar na exportação em inglês.
        for pt in [
            "Parecer da ideia",
            "Fatos com fonte citada pela IA (confira)",
            "Suposições",
            "Pendências de qualidade",
            "Investigação de bug",
            "Passos mínimos",
            "Sem prova de regressão",
        ] {
            assert!(
                !md.contains(pt),
                "Portuguese label leaked into EN export: {pt}"
            );
        }

        let prompt_en = i.bug_fix_prompt(Lang::En).expect("approved fix prompt");
        assert!(prompt_en.contains("# Scoped bug fix"));
        assert!(prompt_en.contains("No complete regression proof yet"));

        let prompt_with_pending = i.export_prompt_with_pending_findings("Open points");
        assert!(prompt_with_pending.contains("What is the max delay?"));
    }
}
