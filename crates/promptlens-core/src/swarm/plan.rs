//! Validação, estimativa, equipe padrão e edição de planos.

use super::models::*;
use super::routine::{RoutineValidationError, compile_routine, compile_routine_with_inputs};
use super::run::{SwarmOutcome, SwarmRun, SwarmTaskStatus};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::RangeInclusive;

/// Erros estruturais detectados antes de reservar cota ou iniciar a execução.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanValidationError {
    EmptyId,
    InvalidVersion,
    EmptyGoal,
    EmptyTasks,
    InvalidBudgetLimit {
        field: &'static str,
        value: i32,
    },
    EmptyTaskId {
        index: usize,
    },
    DuplicateTaskId {
        task_id: String,
    },
    MissingDependency {
        task_id: String,
        dependency_id: String,
    },
    SelfDependency {
        task_id: String,
    },
    DependencyCycle {
        cycle: Vec<String>,
    },
    TeamworkSameRole {
        milestone_id: String,
        reviewer_id: String,
        role: SwarmRole,
    },
    TeamworkMissingReviewer {
        milestone_id: String,
    },
    RoutineInvalid(RoutineValidationError),
}

/// Valida integridade, limites, dependências, ciclos e papéis do plano.
pub fn validate_plan(plan: &SwarmPlan) -> Vec<PlanValidationError> {
    use PlanValidationError as E;
    let mut errors = Vec::new();
    if plan.id.trim().is_empty() {
        errors.push(E::EmptyId);
    }
    if plan.version < 1 {
        errors.push(E::InvalidVersion);
    }
    if plan.goal.trim().is_empty() {
        errors.push(E::EmptyGoal);
    }
    let routine_errors = plan
        .routine
        .as_ref()
        .map(|routine| {
            let mut list = Vec::new();
            if routine.variant_conflict && routine.isolated_step_id.is_none() {
                list.push(RoutineValidationError::VariantConflict);
            }
            list.extend(
                compile_routine_with_inputs(
                    &routine.spec,
                    &routine.subroutines,
                    Some(plan.budget.max_calls),
                    routine.isolated_step_id.as_deref(),
                    Some(&routine.input_values),
                )
                .errors,
            );
            list
        })
        .unwrap_or_default();
    let has_routine_errors = !routine_errors.is_empty();
    for err in routine_errors {
        errors.push(E::RoutineInvalid(err));
    }
    if plan.tasks.is_empty() && !has_routine_errors {
        errors.push(E::EmptyTasks);
    }
    for (field, value) in [
        ("maxCalls", plan.budget.max_calls),
        ("maxConcurrency", plan.budget.max_concurrency),
        ("maxIterations", plan.budget.max_iterations),
    ] {
        if value < 1 {
            errors.push(E::InvalidBudgetLimit { field, value });
        }
    }

    let mut by_id: HashMap<&str, &SwarmTaskSpec> = HashMap::new();
    for (index, task) in plan.tasks.iter().enumerate() {
        if task.id.trim().is_empty() {
            errors.push(E::EmptyTaskId { index });
        } else if by_id.contains_key(task.id.as_str()) {
            errors.push(E::DuplicateTaskId {
                task_id: task.id.clone(),
            });
        } else {
            by_id.insert(&task.id, task);
        }
    }
    for task in plan.tasks.iter().filter(|t| !t.id.trim().is_empty()) {
        for dep in &task.depends_on {
            if *dep == task.id {
                errors.push(E::SelfDependency {
                    task_id: task.id.clone(),
                });
            } else if !by_id.contains_key(dep.as_str()) {
                errors.push(E::MissingDependency {
                    task_id: task.id.clone(),
                    dependency_id: dep.clone(),
                });
            }
        }
    }
    find_cycles(plan, &by_id, &mut errors);
    if plan.mode == SwarmMode::Teamwork {
        validate_teamwork_roles(plan, &mut errors);
    }
    errors
}

/// Busca em profundidade com pilha própria: um plano lido do disco não estoura a pilha da thread.
fn find_cycles<'a>(
    plan: &'a SwarmPlan,
    by_id: &HashMap<&'a str, &'a SwarmTaskSpec>,
    errors: &mut Vec<PlanValidationError>,
) {
    let mut closed: HashSet<&str> = HashSet::new();
    let mut reported: HashSet<BTreeSet<&str>> = HashSet::new();
    for root in &plan.tasks {
        let Some(root) = by_id.get(root.id.as_str()) else {
            continue;
        };
        if closed.contains(root.id.as_str()) {
            continue;
        }
        // Caminho em visita e a próxima dependência a olhar em cada nó.
        let mut path: Vec<(&SwarmTaskSpec, usize)> = vec![(root, 0)];
        while let Some((task, next)) = path.last_mut() {
            let task = *task;
            let Some(dep) = task.depends_on.get(*next) else {
                closed.insert(&task.id);
                path.pop();
                continue;
            };
            *next += 1;
            let Some(target) = by_id.get(dep.as_str()).filter(|t| t.id != task.id) else {
                continue;
            };
            if let Some(start) = path.iter().position(|(t, _)| t.id == target.id) {
                let mut cycle: Vec<&str> = path[start..].iter().map(|(t, _)| &*t.id).collect();
                if reported.insert(cycle.iter().copied().collect()) {
                    cycle.push(&target.id);
                    errors.push(PlanValidationError::DependencyCycle {
                        cycle: cycle.into_iter().map(str::to_string).collect(),
                    });
                }
            } else if !closed.contains(target.id.as_str()) {
                path.push((target, 0));
            }
        }
    }
}

/// Marcos do Teamwork na ordem do plano.
pub(super) fn milestones(plan: &SwarmPlan) -> Vec<&SwarmTaskSpec> {
    let executors: Vec<_> = plan.tasks.iter().filter(|t| t.role.executes()).collect();
    if executors.is_empty() {
        plan.tasks.first().into_iter().collect()
    } else {
        executors
    }
}

/// Revisor de um marco: o que depende dele ou, na falta, o primeiro do plano.
pub(super) fn reviewer_of<'a>(
    plan: &'a SwarmPlan,
    milestone: &SwarmTaskSpec,
) -> Option<&'a SwarmTaskSpec> {
    let mut reviewers = plan.tasks.iter().filter(|t| t.role.reviews());
    reviewers
        .clone()
        .find(|t| t.id != milestone.id && t.depends_on.contains(&milestone.id))
        .or_else(|| reviewers.next())
}

fn validate_teamwork_roles(plan: &SwarmPlan, errors: &mut Vec<PlanValidationError>) {
    for milestone in milestones(plan) {
        let same_role = |reviewer: &SwarmTaskSpec| PlanValidationError::TeamworkSameRole {
            milestone_id: milestone.id.clone(),
            reviewer_id: reviewer.id.clone(),
            role: milestone.role,
        };
        match reviewer_of(plan, milestone) {
            Some(reviewer) if reviewer.role == milestone.role => errors.push(same_role(reviewer)),
            Some(_) => {}
            None => {
                let dependent = plan.tasks.iter().find(|t| {
                    t.id != milestone.id
                        && t.depends_on.contains(&milestone.id)
                        && t.role == milestone.role
                });
                errors.push(match dependent {
                    Some(task) => same_role(task),
                    None => PlanValidationError::TeamworkMissingReviewer {
                        milestone_id: milestone.id.clone(),
                    },
                });
            }
        }
    }
}

impl SwarmMode {
    /// Quantas entregas a pessoa pode ter em cada modo.
    pub fn deliveries(self) -> RangeInclusive<usize> {
        match self {
            Self::Parallel => 2..=6,
            Self::Boost => 1..=1,
            Self::Teamwork => 1..=5,
            Self::Debate => 2..=4,
        }
    }

    fn crew(self) -> &'static [SwarmRole] {
        use SwarmRole::*;
        match self {
            Self::Parallel => &[Worker, Worker, Integrator, Verifier],
            Self::Boost => &[Candidate, Challenger, Verifier],
            Self::Teamwork => &[Executor, Executor, Reviewer],
            Self::Debate => &[Debater, Debater, Arbiter],
        }
    }
}

fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// Chamadas de uma rodada de correção.
pub fn calls_per_round(plan: &SwarmPlan) -> i32 {
    match plan.mode {
        SwarmMode::Boost => count(plan.tasks.len()),
        SwarmMode::Teamwork => 2,
        SwarmMode::Parallel | SwarmMode::Debate => 0,
    }
}

/// Máximo de chamadas que o roteiro do modo faz sem repetição pedida pela pessoa.
pub fn estimate_calls(plan: &SwarmPlan) -> i32 {
    if let Some(routine) = &plan.routine {
        if routine.isolated_step_id.is_some() {
            return 1;
        }
        let compiled = compile_routine(&routine.spec, &routine.subroutines, None, None);
        return compiled.total_calls.max(count(plan.tasks.len()));
    }
    let tasks = count(plan.tasks.len());
    let producers = count(plan.producers().count());
    match plan.mode {
        SwarmMode::Parallel => tasks,
        SwarmMode::Boost => tasks.saturating_mul(plan.budget.max_iterations),
        SwarmMode::Teamwork => producers
            .saturating_mul(2)
            .saturating_mul(plan.budget.max_iterations),
        // Cada proposta, uma crítica (de cada crítico ou, sem eles, de cada autor) e o árbitro.
        SwarmMode::Debate => {
            let critics = plan
                .tasks
                .iter()
                .filter(|t| t.role == SwarmRole::Critic)
                .count();
            producers
                + if critics > 0 {
                    count(critics)
                } else {
                    producers
                }
                + 1
        }
    }
}

/// A pessoa pode pedir mais uma rodada de correção?
pub fn can_add_round(run: &SwarmRun) -> bool {
    matches!(run.plan.mode, SwarmMode::Boost | SwarmMode::Teamwork)
        && run.status == SwarmTaskStatus::Completed
        && run.outcome == Some(SwarmOutcome::Partial)
        && (run.open_objections().next().is_some()
            || run
                .plan
                .tasks
                .iter()
                .any(|t| run.discarded_review(&t.id).is_some()))
}

impl SwarmPlan {
    /// Tarefas que entregam trabalho, na ordem do plano.
    pub fn producers(&self) -> impl Iterator<Item = &SwarmTaskSpec> {
        self.tasks.iter().filter(|t| t.role.produces())
    }

    /// Contas que recebem o contexto do plano.
    pub fn accounts(&self) -> BTreeSet<AccountRef> {
        self.tasks.iter().map(|t| t.account.clone()).collect()
    }

    /// Refaz as dependências fixas do modo depois de uma edição. No Paralelo, as dependências entre
    /// entregas são escolha da pessoa.
    pub fn relinked(mut self) -> Self {
        if self.routine.is_some() {
            return self;
        }
        let producers: Vec<String> = self.producers().map(|t| t.id.clone()).collect();
        let integrators: Vec<String> = self
            .tasks
            .iter()
            .filter(|t| t.role == SwarmRole::Integrator)
            .map(|t| t.id.clone())
            .collect();
        for task in &mut self.tasks {
            match (self.mode, task.role) {
                (SwarmMode::Parallel, SwarmRole::Verifier) if !integrators.is_empty() => {
                    task.depends_on.clone_from(&integrators);
                }
                (SwarmMode::Parallel, SwarmRole::Integrator | SwarmRole::Verifier) => {
                    task.depends_on.clone_from(&producers);
                }
                (SwarmMode::Parallel, _) => task.depends_on.retain(|d| producers.contains(d)),
                (SwarmMode::Teamwork, role) => {
                    let previous = producers
                        .iter()
                        .position(|id| role.produces() && *id == task.id)
                        .and_then(|i| i.checked_sub(1));
                    task.depends_on = previous.map(|i| producers[i].clone()).into_iter().collect();
                }
                (SwarmMode::Boost | SwarmMode::Debate, role) if role.produces() => {
                    task.depends_on.clear();
                }
                (SwarmMode::Boost | SwarmMode::Debate, _) => {
                    task.depends_on.clone_from(&producers);
                }
            }
        }
        self
    }

    /// Acrescenta uma entrega depois da última, com a conta e o modelo dela.
    pub fn with_delivery(mut self, id: &str, title: &str) -> Self {
        let Some(last) = self.tasks.iter().rposition(|t| t.role.produces()) else {
            return self;
        };
        if self.producers().count() >= *self.mode.deliveries().end() {
            return self;
        }
        let added = SwarmTaskSpec {
            id: id.into(),
            title: title.into(),
            instructions: String::new(),
            depends_on: Vec::new(),
            ..self.tasks[last].clone()
        };
        self.tasks.insert(last + 1, added);
        self.relinked()
    }

    /// Retira uma entrega, sem passar do mínimo do modo.
    pub fn without_delivery(mut self, id: &str) -> Self {
        let removable = self.producers().any(|t| t.id == id)
            && self.producers().count() > *self.mode.deliveries().start();
        if !removable {
            return self;
        }
        self.tasks.retain(|t| t.id != id);
        self.relinked()
    }

    /// Altera uma tarefa e refaz as dependências.
    pub fn edit(mut self, id: &str, change: impl FnOnce(&mut SwarmTaskSpec)) -> Self {
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
            change(task);
        }
        self.relinked()
    }
}

/// Equipe padrão de `mode` com todos os papéis em `seat`. Objetivo, critérios e contexto de `base` ficam.
/// `title` recebe o papel e o número da entrega entre as do mesmo papel, a partir de 1.
pub fn crew_plan(
    base: &SwarmPlan,
    mode: SwarmMode,
    seat: &SwarmSeat,
    mut new_id: impl FnMut() -> String,
    title: impl Fn(SwarmRole, usize) -> String,
) -> SwarmPlan {
    let mut numbers: HashMap<SwarmRole, usize> = HashMap::new();
    let tasks = mode
        .crew()
        .iter()
        .map(|&role| {
            let number = numbers.entry(role).or_default();
            *number += 1;
            SwarmTaskSpec {
                id: new_id(),
                title: title(role, *number),
                role,
                instructions: String::new(),
                account: seat.account.clone(),
                model_id: seat.model_id.clone(),
                depends_on: Vec::new(),
                effort: None,
                model_name: seat.model_name.clone(),
                account_name: seat.account_name.clone(),
            }
        })
        .collect();
    let mut plan = SwarmPlan {
        mode,
        tasks,
        budget: SwarmBudget {
            max_calls: 1,
            max_concurrency: 2,
            max_iterations: 2,
        },
        ..base.clone()
    }
    .relinked();
    plan.budget.max_calls = estimate_calls(&plan);
    plan
}
