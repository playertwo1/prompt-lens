//! Exportação das decisões em Markdown e diferença por linha entre o original e a proposta.

use std::fmt;
use std::fmt::Write as _;

use super::interview::{Decision, DecisionStatus, Interview};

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
}

impl Interview {
    /// Decisões com motivo, alternativas descartadas e tudo o que segue em aberto.
    pub fn to_markdown(&self, labels: &InterviewExportLabels<'_>) -> String {
        let mut out = format!(
            "# {}\n\n## {}\n\n{}\n",
            labels.title, labels.goal, self.goal
        );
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
        out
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

    const LABELS: InterviewExportLabels<'static> = InterviewExportLabels {
        title: "Decisões",
        goal: "Pedido",
        decided: "Decididas",
        open: "Em aberto",
        reason: "Motivo",
        discarded: "Descartadas",
        review: "antes",
    };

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
        let text = i.to_markdown(&LABELS);
        assert!(text.contains(
            "### Quem faz a triagem?\n\nRodízio\n\n- Motivo: divide a carga\n- Descartadas: Plantão"
        ));
        assert!(text.contains("- Qual é o prazo? (antes: Um dia)"));
        assert!(text.contains("- Qual canal?"));
    }

    #[test]
    fn no_decision_creates_no_empty_section() {
        let text = interview().to_markdown(&LABELS);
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
}
