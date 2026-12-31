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

// --- C5.1: Conselheiro estendido (retrocompatível) ---

/// Grau de dependência entre as entregas das partes (C5.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DeliveryDependency {
    #[default]
    None,
    Sequential,
    SharedInterface,
    MutuallyCoupled,
}

impl DeliveryDependency {
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Sequential => "sequential",
            Self::SharedInterface => "shared_interface",
            Self::MutuallyCoupled => "mutually_coupled",
        }
    }
}

/// Restrição de custo/orçamento para recomendação de modo (C5.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BudgetTier {
    Low,
    #[default]
    Balanced,
    Flexible,
}

impl BudgetTier {
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Balanced => "balanced",
            Self::Flexible => "flexible",
        }
    }
}

/// Nível de suporte do destino para colaboração multiagente (C5.1 / C5.5).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TargetSupportStatus {
    Supported,
    Experimental,
    Unavailable,
    #[default]
    Unknown,
}

impl TargetSupportStatus {
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Experimental => "experimental",
            Self::Unavailable => "unavailable",
            Self::Unknown => "unknown",
        }
    }
}

/// Perfil experimental sugerido (sempre opt-in até CPC5 com prova real no destino).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExperimentalProfile {
    #[default]
    None,
    InterfaceAgreementPilot,
    VersionReconciliationPilot,
}

impl ExperimentalProfile {
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::InterfaceAgreementPilot => "interface_agreement_pilot",
            Self::VersionReconciliationPilot => "version_reconciliation_pilot",
        }
    }
}

/// Entrada estendida do conselheiro (C5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtendedAdvisorInput {
    pub answers: Answers,
    pub delivery_dependencies: DeliveryDependency,
    pub needs_direct_peer_dialogue: bool,
    pub budget_tier: BudgetTier,
    pub prefer_low_cost: bool,
    pub target_support: TargetSupportStatus,
    /// Escolha manual da pessoa: nunca é sobrescrita pelo conselheiro.
    pub manual_mode_override: Option<Mode>,
    /// Indica se há hipóteses rivais ou revisões divergentes que justificam reconciliação.
    pub has_rival_hypotheses: bool,
    /// Indica se o destino oferece modelos distintos para revisão cruzada.
    pub cross_model_available: bool,
}

impl ExtendedAdvisorInput {
    pub fn from_answers(answers: Answers) -> Self {
        Self {
            answers,
            delivery_dependencies: DeliveryDependency::None,
            needs_direct_peer_dialogue: false,
            budget_tier: BudgetTier::Balanced,
            prefer_low_cost: false,
            target_support: TargetSupportStatus::Supported,
            manual_mode_override: None,
            has_rival_hypotheses: false,
            cross_model_available: false,
        }
    }
}

/// Saída estendida do conselheiro (C5.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtendedModeAdvice {
    pub mode: Mode,
    pub reason: Reason,
    pub experimental_profile: ExperimentalProfile,
    pub warnings: Vec<Warning>,
    pub notes: Vec<String>,
    pub manual_override_preserved: bool,
    pub fell_back_to_single_agent: bool,
    pub target_support: TargetSupportStatus,
    pub requires_coordinator_relay: bool,
}

/// Recomenda o modo considerando dependências entre entregas, conversa direta entre pares,
/// custo/orçamento e suporte do destino (C5.1).
///
/// Regras:
/// - Nunca sobrescreve `manual_mode_override`.
/// - Empate ou ausência de ganho claro favorece `Mode::SingleAgent`.
/// - Perfis experimentais (`InterfaceAgreementPilot` e `VersionReconciliationPilot`) são
///   apenas sugestões opt-in.
pub fn recommend_mode_extended(input: ExtendedAdvisorInput) -> ExtendedModeAdvice {
    let base = recommend_mode(input.answers);
    let mut mode = base.mode;
    let mut reason = base.reason;
    let mut warnings = base.warnings;
    let mut notes = Vec::new();
    let mut experimental_profile = ExperimentalProfile::None;
    let mut fell_back_to_single_agent = false;
    let mut requires_coordinator_relay = false;

    // 1. Escolha manual sempre prevalece.
    if let Some(manual) = input.manual_mode_override {
        warnings = warnings_for_mode(manual);
        notes.push(
            "Escolha manual preservada; o conselheiro não sobrescreve a decisão do usuário.".into(),
        );
        if input.target_support == TargetSupportStatus::Unavailable && manual != Mode::SingleAgent {
            notes.push("Aviso: o destino selecionado está indisponível para delegação; avalie alternativa manual.".into());
        } else if input.target_support == TargetSupportStatus::Experimental
            && manual != Mode::SingleAgent
        {
            notes.push("Aviso: o suporte do destino para este modo é experimental.".into());
        } else if input.target_support == TargetSupportStatus::Unknown
            && manual != Mode::SingleAgent
        {
            notes.push(
                "Aviso: suporte do destino desconhecido; mantenha cautela antes de executar."
                    .into(),
            );
        }
        if (input.prefer_low_cost || input.budget_tier == BudgetTier::Low)
            && !matches!(manual, Mode::SingleAgent)
        {
            notes.push("Aviso de orçamento: o modo manual selecionado tende a consumir mais cota que agente único.".into());
        }
        return ExtendedModeAdvice {
            mode: manual,
            reason,
            experimental_profile,
            warnings,
            notes,
            manual_override_preserved: true,
            fell_back_to_single_agent: false,
            target_support: input.target_support,
            requires_coordinator_relay: input.needs_direct_peer_dialogue
                && input.target_support != TargetSupportStatus::Supported,
        };
    }

    // 2. Destino indisponível para multiagente → fallback para agente único.
    if input.target_support == TargetSupportStatus::Unavailable && mode != Mode::SingleAgent {
        mode = Mode::SingleAgent;
        reason = Reason::NoClearGain;
        warnings.clear();
        fell_back_to_single_agent = true;
        notes.push(
            "Destino sem suporte para delegação multiagente: fallback para agente único.".into(),
        );
        return ExtendedModeAdvice {
            mode,
            reason,
            experimental_profile,
            warnings,
            notes,
            manual_override_preserved: false,
            fell_back_to_single_agent,
            target_support: input.target_support,
            requires_coordinator_relay: false,
        };
    }

    // 3. Restrição de custo/orçamento favorece a opção simples.
    let low_budget = input.prefer_low_cost || input.budget_tier == BudgetTier::Low;
    if low_budget && !matches!(mode, Mode::SingleAgent | Mode::Subagent) {
        mode = Mode::SingleAgent;
        reason = Reason::NoClearGain;
        warnings.clear();
        fell_back_to_single_agent = true;
        notes.push(
            "Restrição de custo/orçamento ativa: empate e coordenação cara favorecem agente único."
                .into(),
        );
        return ExtendedModeAdvice {
            mode,
            reason,
            experimental_profile,
            warnings,
            notes,
            manual_override_preserved: false,
            fell_back_to_single_agent,
            target_support: input.target_support,
            requires_coordinator_relay: false,
        };
    }

    // 4. Dependências mútuas acopladas em tarefa ampla/independente favorecem agente único (ou Boost se difícil).
    if input.delivery_dependencies == DeliveryDependency::MutuallyCoupled
        && matches!(
            mode,
            Mode::SwarmParallelImpl | Mode::SwarmInvestigation | Mode::SwarmTestRepair
        )
    {
        if input.answers.nature == Nature::Hard {
            mode = Mode::Boost;
            reason = Reason::HardNotIndependent;
            notes.push("Entregas mutuamente acopladas em problema difícil: prefira Boost em vez de enxame paralelo.".into());
        } else {
            mode = Mode::SingleAgent;
            reason = Reason::NoClearGain;
            fell_back_to_single_agent = true;
            notes.push("Entregas mutuamente acopladas sem ganho paralelo claro: agente único reduz retrabalho.".into());
        }
        warnings = warnings_for_mode(mode);
    }

    // 5. Perfis experimentais opt-in conforme EVIDENCIAS.md#7.
    if input.delivery_dependencies == DeliveryDependency::SharedInterface
        && matches!(mode, Mode::SwarmParallelImpl | Mode::Teamwork)
    {
        experimental_profile = ExperimentalProfile::InterfaceAgreementPilot;
        if input.needs_direct_peer_dialogue
            && input.target_support == TargetSupportStatus::Supported
        {
            notes.push("Piloto opt-in: acordo de interface com conversa direta entre pares (congelar contrato antes de dividir).".into());
        } else {
            requires_coordinator_relay = input.needs_direct_peer_dialogue;
            notes.push("Piloto opt-in: acordo de interface centralizado no coordenador (sem exigir canal direto entre pares).".into());
        }
    } else if (input.has_rival_hypotheses || input.cross_model_available)
        && matches!(mode, Mode::SwarmInvestigation)
    {
        experimental_profile = ExperimentalProfile::VersionReconciliationPilot;
        notes.push(
            "Piloto opt-in: reconciliação sobre versão fixa com autor e verificador separados."
                .into(),
        );
    }

    // 6. Avisos de suporte experimental ou desconhecido.
    if input.target_support == TargetSupportStatus::Experimental && mode != Mode::SingleAgent {
        notes.push(
            "Suporte do destino é experimental; valide com caso sintético antes de adotar.".into(),
        );
    } else if input.target_support == TargetSupportStatus::Unknown && mode != Mode::SingleAgent {
        notes.push(
            "Suporte do destino desconhecido; mantenha alternativa de agente único disponível."
                .into(),
        );
    }

    // 7. Conversa direta sem suporte confirmado exige mediação pelo coordenador.
    if input.needs_direct_peer_dialogue
        && input.target_support != TargetSupportStatus::Supported
        && mode != Mode::SingleAgent
    {
        requires_coordinator_relay = true;
        notes.push("Conversa direta entre pares não confirmada neste destino: centralize trocas no coordenador.".into());
    }

    // 8. Empate sem ganho claro mantém recomendação simples.
    if mode == Mode::SingleAgent && input.delivery_dependencies == DeliveryDependency::Sequential {
        notes.push("Dependência sequencial simples: agente único evita duplicar contexto.".into());
    }

    ExtendedModeAdvice {
        mode,
        reason,
        experimental_profile,
        warnings,
        notes,
        manual_override_preserved: false,
        fell_back_to_single_agent,
        target_support: input.target_support,
        requires_coordinator_relay,
    }
}

fn warnings_for_mode(mode: Mode) -> Vec<Warning> {
    let mut warnings = Vec::new();
    if !matches!(mode, Mode::SingleAgent | Mode::Subagent) {
        warnings.push(Warning::MoreQuota);
    }
    if matches!(mode, Mode::Boost | Mode::Teamwork) {
        warnings.push(Warning::PaidPlan);
    }
    warnings
}

/// Forma comparável de um caminho: `/`, sem `./` nem barra final, minúsculas ASCII.
fn path_key(owner: &str) -> Option<String> {
    let owner = owner.trim();
    if owner.contains(char::is_whitespace) {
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
