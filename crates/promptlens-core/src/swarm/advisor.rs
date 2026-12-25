//! Recomenda o modo de trabalho, inclusive agente único (R2).
//!
//! Tudo aqui é puro: sem modelo, rede ou disco. São sugestões: nada bloqueia a pessoa.
//! O espelho Kotlin é `SwarmAdvisor.kt`; os casos estão em `docs/qa/refinamento/modo-casos.json`.

/// Acima disso, avisa que há fatias demais.
pub const MAX_SLICES: usize = 8;

/// As partes do trabalho são independentes?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    Independent,
    Coupled,
    SideTask,
}

/// O trabalho é rotina, difícil ou amplo?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nature {
    Routine,
    Hard,
    Broad,
}

/// Quanto tempo dura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Horizon {
    Minutes,
    Hours,
    Days,
}

/// O que a pessoa quer obter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalKind {
    Build,
    Investigate,
    FixTests,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answers {
    pub split: Split,
    pub nature: Nature,
    pub horizon: Horizon,
    pub goal_kind: GoalKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    SingleAgent,
    Subagent,
    Boost,
    SwarmParallelImpl,
    SwarmInvestigation,
    SwarmTestRepair,
    Teamwork,
}

impl Mode {
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::SingleAgent => "single_agent",
            Self::Subagent => "subagent",
            Self::Boost => "boost",
            Self::SwarmParallelImpl => "swarm_parallel_impl",
            Self::SwarmInvestigation => "swarm_investigation",
            Self::SwarmTestRepair => "swarm_test_repair",
            Self::Teamwork => "teamwork",
        }
    }
}

/// Motivo da recomendação. O código é estável; o texto sai de [`Reason::text`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    SideTask,
    LongHorizon,
    HardNotIndependent,
    IndependentBroad,
    RoutineShort,
    NoClearGain,
}

impl Reason {
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::SideTask => "side_task",
            Self::LongHorizon => "long_horizon",
            Self::HardNotIndependent => "hard_not_independent",
            Self::IndependentBroad => "independent_broad",
            Self::RoutineShort => "routine_short",
            Self::NoClearGain => "no_clear_gain",
        }
    }

    /// Frase simples; `lang` igual a `"en"` dá inglês, o resto dá português.
    pub fn text(self, lang: &str) -> &'static str {
        match (self, lang == "en") {
            (Self::SideTask, false) => {
                "Tarefa lateral e separada: um subagente cuida dela sem parar o agente principal."
            }
            (Self::SideTask, true) => {
                "A separate side task: a subagent can handle it without stopping the main agent."
            }
            (Self::LongHorizon, false) => {
                "A tarefa dura dias: o Teamwork conduz a entrevista, os marcos e as revisões."
            }
            (Self::LongHorizon, true) => {
                "The task spans days: Teamwork runs the interview, milestones and reviews."
            }
            (Self::HardNotIndependent, false) => {
                "É um problema difícil com partes ligadas: o Boost resolve em rodadas de desafio e correção."
            }
            (Self::HardNotIndependent, true) => {
                "It is a hard problem with connected parts: Boost works through rounds of challenge and correction."
            }
            (Self::IndependentBroad, false) => {
                "A tarefa é ampla e se divide em partes independentes: um enxame trabalha em paralelo."
            }
            (Self::IndependentBroad, true) => {
                "The task is broad and splits into independent parts: a swarm works in parallel."
            }
            (Self::RoutineShort, false) => {
                "Rotina que cabe em minutos: um agente resolve sem custo extra."
            }
            (Self::RoutineShort, true) => {
                "A routine task that fits in minutes: one agent solves it at no extra cost."
            }
            (Self::NoClearGain, false) => {
                "Mais agentes não trariam ganho claro: um agente resolve e gasta menos cota."
            }
            (Self::NoClearGain, true) => {
                "More agents would not clearly help: one agent solves it and spends less quota."
            }
        }
    }
}

/// Aviso de custo e plano.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    MoreQuota,
    PaidPlan,
}

impl Warning {
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::MoreQuota => "more_quota",
            Self::PaidPlan => "paid_plan",
        }
    }

    pub fn text(self, lang: &str) -> &'static str {
        match (self, lang == "en") {
            (Self::MoreQuota, false) => "Este modo gasta bem mais cota: cada agente consome a sua.",
            (Self::MoreQuota, true) => {
                "This mode uses much more quota: every agent spends its own."
            }
            (Self::PaidPlan, false) => "Este modo exige um plano pago.",
            (Self::PaidPlan, true) => "This mode requires a paid plan.",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeAdvice {
    pub mode: Mode,
    pub reason: Reason,
    pub warnings: Vec<Warning>,
}

/// Recomenda o modo. As regras valem nesta ordem.
pub fn recommend_mode(answers: Answers) -> ModeAdvice {
    let (mode, reason) = route(answers);
    let mut warnings = Vec::new();
    if !matches!(mode, Mode::SingleAgent | Mode::Subagent) {
        warnings.push(Warning::MoreQuota);
    }
    if matches!(mode, Mode::Boost | Mode::Teamwork) {
        warnings.push(Warning::PaidPlan);
    }
    ModeAdvice {
        mode,
        reason,
        warnings,
    }
}

fn route(a: Answers) -> (Mode, Reason) {
    if a.split == Split::SideTask {
        (Mode::Subagent, Reason::SideTask)
    } else if a.horizon == Horizon::Days {
        (Mode::Teamwork, Reason::LongHorizon)
    } else if a.nature == Nature::Hard && a.split != Split::Independent {
        (Mode::Boost, Reason::HardNotIndependent)
    } else if a.nature == Nature::Broad && a.split == Split::Independent {
        let mode = match a.goal_kind {
            GoalKind::Build => Mode::SwarmParallelImpl,
            GoalKind::Investigate => Mode::SwarmInvestigation,
            GoalKind::FixTests => Mode::SwarmTestRepair,
        };
        (mode, Reason::IndependentBroad)
    } else if a.nature == Nature::Routine && a.horizon == Horizon::Minutes {
        (Mode::SingleAgent, Reason::RoutineShort)
    } else {
        (Mode::SingleAgent, Reason::NoClearGain)
    }
}

/// Aviso sobre a divisão em fatias. Os índices apontam para a lista recebida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SliceWarning {
    SamePath { first: usize, second: usize },
    Nested { outer: usize, inner: usize },
    TooMany { count: usize },
}

/// Avisa sobre caminhos repetidos ou contidos um no outro e sobre fatias demais.
/// Só compara donos com cara de caminho; texto livre fica de fora.
pub fn slice_warnings(owners: &[String]) -> Vec<SliceWarning> {
    let keys: Vec<Option<String>> = owners.iter().map(|owner| path_key(owner)).collect();
    let mut warnings = Vec::new();
    for (i, a) in keys.iter().enumerate() {
        for (j, b) in keys.iter().enumerate().skip(i + 1) {
            let (Some(a), Some(b)) = (a, b) else {
                continue;
            };
            if a == b {
                warnings.push(SliceWarning::SamePath {
                    first: i,
                    second: j,
                });
            } else if is_inside(b, a) {
                warnings.push(SliceWarning::Nested { outer: i, inner: j });
            } else if is_inside(a, b) {
                warnings.push(SliceWarning::Nested { outer: j, inner: i });
            }
        }
    }
    if owners.len() > MAX_SLICES {
        warnings.push(SliceWarning::TooMany {
            count: owners.len(),
        });
    }
    warnings
}

/// Forma comparável de um caminho: `/`, sem `./` nem barra final, minúsculas ASCII.
fn path_key(owner: &str) -> Option<String> {
    let owner = owner.trim();
    if owner.contains(char::is_whitespace) || !owner.contains(['/', '\\', '.']) {
        return None;
    }
    let path = owner.replace('\\', "/");
    let mut rest = path.as_str();
    while let Some(next) = rest.strip_prefix("./") {
        rest = next;
    }
    let key = rest.trim_end_matches('/').to_ascii_lowercase();
    (!key.is_empty() && key != ".").then_some(key)
}

fn is_inside(inner: &str, outer: &str) -> bool {
    inner
        .strip_prefix(outer)
        .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn fixture() -> Value {
        serde_json::from_str(include_str!(
            "../../../../docs/qa/refinamento/modo-casos.json"
        ))
        .expect("modo-casos.json válido")
    }

    fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
        value[key].as_str().unwrap_or_else(|| panic!("campo {key}"))
    }

    fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
        value[key]
            .as_array()
            .unwrap_or_else(|| panic!("lista {key}"))
    }

    fn answers(case: &Value) -> Answers {
        Answers {
            split: match text_of(case, "split") {
                "independent" => Split::Independent,
                "coupled" => Split::Coupled,
                "side_task" => Split::SideTask,
                other => panic!("split desconhecido: {other}"),
            },
            nature: match text_of(case, "nature") {
                "routine" => Nature::Routine,
                "hard" => Nature::Hard,
                "broad" => Nature::Broad,
                other => panic!("nature desconhecida: {other}"),
            },
            horizon: match text_of(case, "horizon") {
                "minutes" => Horizon::Minutes,
                "hours" => Horizon::Hours,
                "days" => Horizon::Days,
                other => panic!("horizon desconhecido: {other}"),
            },
            goal_kind: match text_of(case, "goal_kind") {
                "build" => GoalKind::Build,
                "investigate" => GoalKind::Investigate,
                "fix_tests" => GoalKind::FixTests,
                other => panic!("goal_kind desconhecido: {other}"),
            },
        }
    }

    fn assert_case(case: &Value) {
        let advice = recommend_mode(answers(case));
        assert_eq!(advice.mode.wire_name(), text_of(case, "mode"), "{case}");
        assert_eq!(advice.reason.wire_name(), text_of(case, "reason"), "{case}");
        let got: Vec<&str> = advice.warnings.iter().map(|w| w.wire_name()).collect();
        let want: Vec<&str> = list(case, "warnings")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(got, want, "{case}");
    }

    #[test]
    fn cobre_as_81_combinacoes() {
        let fixture = fixture();
        let cases = list(&fixture, "combinacoes");
        let distinct: std::collections::HashSet<String> = cases
            .iter()
            .map(|case| format!("{:?}", answers(case)))
            .collect();
        assert_eq!(cases.len(), 81);
        assert_eq!(distinct.len(), 81);
        cases.iter().for_each(assert_case);
    }

    #[test]
    fn sobreposicoes_de_regras() {
        list(&fixture(), "sobreposicoes")
            .iter()
            .for_each(assert_case);
    }

    #[test]
    fn correcao_curta_nunca_recomenda_enxame() {
        for split in [Split::Independent, Split::Coupled, Split::SideTask] {
            for goal_kind in [GoalKind::Build, GoalKind::Investigate, GoalKind::FixTests] {
                let advice = recommend_mode(Answers {
                    split,
                    nature: Nature::Routine,
                    horizon: Horizon::Minutes,
                    goal_kind,
                });
                let expected = if split == Split::SideTask {
                    Mode::Subagent
                } else {
                    Mode::SingleAgent
                };
                assert_eq!(advice.mode, expected);
                assert!(advice.warnings.is_empty());
            }
        }
    }

    #[test]
    fn avisos_de_fatias() {
        for case in list(&fixture(), "fatias") {
            let owners: Vec<String> = list(case, "donos")
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let number = |w: &Value, key: &str| w[key].as_u64().expect("número") as usize;
            let want: Vec<SliceWarning> = list(case, "avisos")
                .iter()
                .map(|w| match text_of(w, "tipo") {
                    "same_path" => SliceWarning::SamePath {
                        first: number(w, "a"),
                        second: number(w, "b"),
                    },
                    "nested" => SliceWarning::Nested {
                        outer: number(w, "externo"),
                        inner: number(w, "interno"),
                    },
                    "too_many" => SliceWarning::TooMany {
                        count: number(w, "quantidade"),
                    },
                    other => panic!("aviso desconhecido: {other}"),
                })
                .collect();
            assert_eq!(slice_warnings(&owners), want, "{case}");
        }
    }

    #[test]
    fn textos_em_pt_e_en() {
        let fixture = fixture();
        let texts = &fixture["textos"];
        let reasons = [
            Reason::SideTask,
            Reason::LongHorizon,
            Reason::HardNotIndependent,
            Reason::IndependentBroad,
            Reason::RoutineShort,
            Reason::NoClearGain,
        ];
        for lang in ["pt", "en"] {
            for reason in reasons {
                let want = text_of(&texts["motivos"][reason.wire_name()], lang);
                assert_eq!(reason.text(lang), want);
            }
            for warning in [Warning::MoreQuota, Warning::PaidPlan] {
                let want = text_of(&texts["avisos"][warning.wire_name()], lang);
                assert_eq!(warning.text(lang), want);
            }
        }
    }
}
