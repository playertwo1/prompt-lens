//! Boost: candidato, desafiante, correção e verificação.

use super::call::{CallResult, Order, refs};
use super::*;
use crate::swarm::prompts;

impl Session {
    pub(super) async fn boost(&self, plan: &SwarmPlan) {
        use SwarmRole as R;
        let find = |wanted: &[R], not: Option<&str>| {
            plan.tasks
                .iter()
                .find(|t| wanted.contains(&t.role) && Some(t.id.as_str()) != not)
        };
        let Some(candidate) =
            find(&[R::Candidate, R::Worker, R::Executor], None).or(plan.tasks.first())
        else {
            return;
        };
        let challenger = find(
            &[R::Challenger, R::Critic, R::Reviewer],
            Some(&candidate.id),
        )
        .or_else(|| plan.tasks.iter().find(|t| t.id != candidate.id));
        let verifier =
            find(&[R::Verifier], None).filter(|v| challenger.is_some_and(|c| c.id != v.id));

        let mut previous: Option<String> = None;
        let mut approved = false;
        // Parou por falta de progresso ou de cota, não por falha.
        let mut settled = false;

        for iteration in 1..=plan.budget.max_iterations {
            self.use_iteration(iteration);
            let Some(run) = self.run() else { return };
            let open: Vec<SwarmObjection> = run.open_objections().cloned().collect();
            let last = run.latest_valid_artifact(&candidate.id);
            let result = self
                .call(Order {
                    spec: candidate.clone(),
                    prompt: prompts::boost_candidate(plan, candidate, last, &open, iteration),
                    inputs: last.map(SwarmArtifact::reference).into_iter().collect(),
                    step: format!("candidate:{iteration}"),
                    artifact_id: None,
                })
                .await;
            let CallResult::Success(artifact) = result else {
                settled = matches!(result, CallResult::QuotaExhausted);
                break;
            };

            let text = artifact.content.trim().to_string();
            if previous.as_ref() == Some(&text) {
                let recorded = self.run().is_some_and(|run| {
                    run.objections.iter().any(|o| {
                        o.target_artifact_id == artifact.id
                            && o.target_artifact_version == artifact.version
                    })
                });
                // Rodada extra depois de uma parada sem progresso: passa adiante e pede versão nova.
                if recorded && iteration < plan.budget.max_iterations {
                    continue;
                }
                if !recorded {
                    self.keep_objections_open(&artifact, open).await;
                }
                settled = true;
                break;
            }
            previous = Some(text);

            let mut accepted = true;
            let reviewers = [(challenger, "challenge", false), (verifier, "verify", true)];
            for (reviewer, step, verifying) in reviewers {
                let Some(reviewer) = reviewer else { continue };
                let result = self
                    .call(Order {
                        spec: reviewer.clone(),
                        prompt: prompts::boost_review(plan, reviewer, &artifact, verifying),
                        inputs: refs(std::slice::from_ref(&artifact)),
                        step: format!("{step}:{iteration}"),
                        artifact_id: None,
                    })
                    .await;
                let CallResult::Success(response) = result else {
                    settled = matches!(result, CallResult::QuotaExhausted);
                    return self.finish_boost(candidate, false, settled).await;
                };
                let Some(review) = self.record_verdict(reviewer, &artifact, &response).await else {
                    return;
                };
                if review.invalidated || review.verdict != Verdict::Approve {
                    accepted = false;
                    break;
                }
            }
            if accepted {
                if challenger.is_some() {
                    self.resolve_objections(&artifact.id).await;
                }
                approved = true;
                break;
            }
        }
        self.finish_boost(candidate, approved, settled).await;
    }

    async fn finish_boost(&self, candidate: &SwarmTaskSpec, approved: bool, settled: bool) {
        self.finish(|run| Ending {
            status: if approved || settled {
                SwarmTaskStatus::Completed
            } else {
                unapproved_status(run)
            },
            outcome: if approved {
                SwarmOutcome::Complete
            } else {
                SwarmOutcome::Partial
            },
            summary: run
                .latest_valid_artifact(&candidate.id)
                .map(|a| a.content.clone()),
            question: None,
            minority: Vec::new(),
        })
        .await;
    }
}
