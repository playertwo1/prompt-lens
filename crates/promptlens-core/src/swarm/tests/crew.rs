//! Equipes padrão, estimativa e edição do plano.

use super::*;

#[tokio::test]
async fn default_crews_are_valid_and_the_estimate_is_the_worst_case() {
    for mode in SwarmMode::ALL {
        let plan = crew(mode);
        assert_eq!(validate_plan(&plan), [], "{mode:?}");
        let roles = plan.clone();
        // Pior caso: cada revisor rejeita uma vez antes de aprovar.
        let agent = FakeAgent::new(move |id, n| {
            let role = roles.tasks.iter().find(|t| t.id == id).unwrap().role;
            if role.produces() || role == SwarmRole::Integrator {
                return text(format!("{id} v{n}"));
            }
            let bad = match mode {
                SwarmMode::Boost => role == SwarmRole::Verifier && n == 1,
                SwarmMode::Teamwork => n % 2 == 1,
                SwarmMode::Parallel | SwarmMode::Debate => false,
            };
            text(if bad { REJECT } else { APPROVE })
        });
        let estimate = usize::try_from(estimate_calls(&plan)).unwrap();
        let run = done(&start(&agent, plan)).await;
        assert_eq!(agent.calls().len(), estimate, "{mode:?}");
        assert_eq!(run.outcome, Some(SwarmOutcome::Complete), "{mode:?}");
    }
}

#[test]
fn debate_estimate_counts_one_call_per_critic() {
    let mut plan = crew(SwarmMode::Debate);
    plan.tasks.push(task("c", SwarmRole::Critic, &[]));
    assert_eq!(estimate_calls(&plan), 4);
}

#[test]
fn deliveries_respect_limits_and_dependencies() {
    for mode in SwarmMode::ALL {
        let mut plan = crew(mode);
        for n in 0..10 {
            plan = plan.with_delivery(&format!("x{n}"), "x");
        }
        assert_eq!(plan.producers().count(), *mode.deliveries().end());
        assert_eq!(validate_plan(&plan), [], "{mode:?}");
        let ids: Vec<String> = plan.producers().map(|t| t.id.clone()).collect();
        for id in ids {
            plan = plan.without_delivery(&id);
        }
        assert_eq!(plan.producers().count(), *mode.deliveries().start());
        assert_eq!(validate_plan(&plan.relinked()), [], "{mode:?}");
    }
}

#[test]
fn editing_a_task_keeps_the_links_of_the_mode() {
    let plan = crew(SwarmMode::Parallel).edit("t2", |t| t.depends_on.clear());
    assert_eq!(plan.tasks[2].depends_on, ["t0", "t1"]);
    assert_eq!(plan.tasks[3].depends_on, ["t2"]);
}
