//! Teamwork: marcos em ordem, cada um liberado por um revisor de outro papel.

use super::call::{CallResult, Order, refs};
use super::*;
use crate::swarm::plan::{milestones, reviewer_of};
use crate::swarm::prompts;

impl Session {
    pub(super) async fn teamwork(&self, plan: &SwarmPlan) {
        let milestones = milestones(plan);
        let mut approved: Vec<SwarmArtifact> = Vec::new();
        for (index, executor) in milestones.iter().enumerate() {
            let reviewer = reviewer_of(plan, executor).filter(|r| r.role != executor.role);
            let accepted = match reviewer {
                Some(reviewer) => self.milestone(plan, executor, reviewer, &approved).await,
                None => None,
            };
            match accepted {
                Some(artifact) => approved.push(artifact),
                None => {
                    let from = index + usize::from(reviewer.is_some());
                    self.block(&milestones[from..]).await;
                    break;
                }
            }
        }
        let complete = approved.len() == milestones.len();
        self.finish(|run| Ending {
            status: if complete {
                SwarmTaskStatus::Completed
            } else {
                unapproved_status(run)
            },
            outcome: if complete {
                SwarmOutcome::Complete
            } else {
                SwarmOutcome::Partial
            },
            summary: (!approved.is_empty()).then(|| {
                let parts: Vec<&str> = approved.iter().map(|a| a.content.as_str()).collect();
                parts.join("\n\n")
            }),
            question: None,
            minority: Vec::new(),
        })
        .await;
    }

    /// Executa e revisa um marco até ser aceito ou acabarem as rodadas.
    async fn milestone(
        &self,
        plan: &SwarmPlan,
        executor: &SwarmTaskSpec,
        reviewer: &SwarmTaskSpec,
        approved: &[SwarmArtifact],
    ) -> Option<SwarmArtifact> {
        // Marco já aceito na versão atual não é refeito.
        let run = self.run()?;
        if let Some(existing) = run.latest_valid_artifact(&executor.id)
            && run
                .reviews
                .iter()
                .any(|r| approves(r, existing, reviewer.role))
        {
            return Some(existing.clone());
        }
        for iteration in 1..=plan.budget.max_iterations {
            self.use_iteration(iteration);
            let run = self.run()?;
            let open: Vec<SwarmObjection> = run
                .open_objections()
                .filter(|o| o.target_artifact_id == executor.id)
                .cloned()
                .collect();
            let previous = run.latest_valid_artifact(&executor.id);
            let delivered = self
                .call(Order {
                    spec: executor.clone(),
                    prompt: prompts::teamwork_executor(plan, executor, approved, previous, &open),
                    inputs: refs(approved),
                    step: format!("execute:{}:{iteration}", executor.id),
                    artifact_id: None,
                })
                .await;
            let CallResult::Success(artifact) = delivered else {
                return None;
            };
            let reviewed = self
                .call(Order {
                    spec: reviewer.clone(),
                    prompt: prompts::teamwork_reviewer(plan, reviewer, &artifact),
                    inputs: refs(std::slice::from_ref(&artifact)),
                    step: format!("review:{}:{iteration}", executor.id),
                    artifact_id: None,
                })
                .await;
            let CallResult::Success(response) = reviewed else {
                return None;
            };
            let review = self.record_verdict(reviewer, &artifact, &response).await?;
            if approves(&review, &artifact, reviewer.role) {
                self.resolve_objections(&artifact.id).await;
                return Some(*artifact);
            }
        }
        None
    }

    async fn block(&self, remaining: &[&SwarmTaskSpec]) {
        self.change_and_save(|run| {
            for spec in remaining {
                if let Some(task) = run.task_mut(&spec.id)
                    && task.status == SwarmTaskStatus::Pending
                {
                    task.status = SwarmTaskStatus::Blocked;
                }
            }
        })
        .await;
    }
}

/// Parecer sobre versão antiga ou do mesmo papel do autor nunca libera o marco.
fn approves(review: &SwarmReview, artifact: &SwarmArtifact, reviewer: SwarmRole) -> bool {
    !review.invalidated
        && review.verdict == Verdict::Approve
        && review.target_artifact_id == artifact.id
        && review.target_artifact_version == artifact.version
        && review.reviewer_role == reviewer
        && reviewer != artifact.author_role
}
