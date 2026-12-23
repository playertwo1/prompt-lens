//! Debate: hipóteses às cegas, críticas cruzadas e árbitro.

use super::call::{CallResult, Order, refs};
use super::*;
use crate::swarm::prompts;

impl Session {
    pub(super) async fn debate(&self, plan: Arc<SwarmPlan>) {
        use SwarmRole as R;
        let with = |roles: &[R]| -> Vec<&SwarmTaskSpec> {
            plan.tasks
                .iter()
                .filter(|t| roles.contains(&t.role))
                .collect()
        };
        let debaters = with(&[R::Debater, R::Worker, R::Candidate]);
        let critics = with(&[R::Critic]);
        let arbiter = with(&[R::Arbiter, R::Integrator, R::Verifier])
            .first()
            .copied();

        let orders = debaters.iter().map(|debater| Order {
            spec: (*debater).clone(),
            prompt: prompts::debate_hypothesis(&plan, debater),
            inputs: Vec::new(),
            step: format!("hypothesis:{}", debater.id),
            artifact_id: None,
        });
        let hypotheses = self.call_all(orders.collect()).await;

        // Falta uma hipótese: criticar ou julgar agora gastaria chamadas que a repetição dela descartaria.
        let proposed = !hypotheses.is_empty() && hypotheses.len() == debaters.len();
        let orders: Vec<Order> = if !proposed {
            Vec::new()
        } else if !critics.is_empty() {
            critics
                .iter()
                .map(|critic| critique(&plan, critic, hypotheses.clone(), None))
                .collect()
        } else if debaters.len() > 1 {
            debaters
                .iter()
                .map(|debater| {
                    let others = hypotheses
                        .iter()
                        .filter(|h| h.task_id != debater.id)
                        .cloned()
                        .collect();
                    let id = format!("{}:critique", debater.id);
                    critique(&plan, debater, others, Some(id))
                })
                .collect()
        } else {
            Vec::new()
        };
        let expected = orders.len();
        let critiques = self.call_all(orders).await;

        let Some(run) = self.run() else { return };
        let mut review = None;
        let mut summary = None;
        if let (Some(arbiter), Some(first)) = (arbiter, hypotheses.first())
            && proposed
            && critiques.len() == expected
        {
            let inputs: Vec<SwarmArtifact> = hypotheses.iter().chain(&critiques).cloned().collect();
            let answers = &run.owner_answers;
            let result = self
                .call(Order {
                    spec: arbiter.clone(),
                    prompt: prompts::debate_arbiter(
                        &plan,
                        arbiter,
                        &hypotheses,
                        &critiques,
                        answers,
                    ),
                    inputs: refs(&inputs),
                    step: format!("arbiter:{}:{}", answers.len(), step_key(&inputs)),
                    artifact_id: None,
                })
                .await;
            if let CallResult::Success(response) = result {
                review = self.record_verdict(arbiter, first, &response).await;
                // A minoria fica à parte; a tela a junta ao texto no idioma do app.
                summary = parse_verdict(&response.content)
                    .summary
                    .or(Some(response.content));
            }
        }
        self.finish(|run| ending(run, review, summary)).await;
    }
}

fn critique(
    plan: &SwarmPlan,
    critic: &SwarmTaskSpec,
    targets: Vec<SwarmArtifact>,
    artifact_id: Option<String>,
) -> Order {
    Order {
        spec: critic.clone(),
        prompt: prompts::debate_critique(plan, critic, &targets),
        inputs: refs(&targets),
        step: format!("critique:{}:{}", critic.id, step_key(&targets)),
        artifact_id,
    }
}

fn step_key(artifacts: &[SwarmArtifact]) -> String {
    let keys: Vec<String> = artifacts.iter().map(SwarmArtifact::key).collect();
    keys.join(",")
}

fn ending(run: &SwarmRun, review: Option<SwarmReview>, summary: Option<String>) -> Ending {
    let all_done = run
        .tasks
        .iter()
        .all(|t| t.status == SwarmTaskStatus::Completed);
    let (outcome, question, minority) = match review {
        None => (SwarmOutcome::Partial, None, Vec::new()),
        Some(r) => match r.verdict {
            Verdict::Tie | Verdict::NeedsInput => (
                SwarmOutcome::NeedsInput,
                Some(r.question.unwrap_or_default()),
                r.minority,
            ),
            Verdict::Approve if !r.invalidated && all_done => {
                (SwarmOutcome::Complete, None, r.minority)
            }
            Verdict::Approve => (SwarmOutcome::Partial, None, r.minority),
            Verdict::Reject | Verdict::Invalid => (SwarmOutcome::Partial, r.question, r.minority),
        },
    };
    Ending {
        status: unapproved_status(run),
        outcome,
        summary,
        question,
        minority,
    }
}
