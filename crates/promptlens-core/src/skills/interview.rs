//! Registro das decisões de uma conversa com skill. Não chama a rede: a IA só acrescenta perguntas,
//! nunca muda uma resposta da pessoa. O JSON é o mesmo contrato do Android.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::catalog::SkillRef;
use super::protocol::SkillReply;
use super::{DecodeError, versioned};

/// Versão do JSON da entrevista.
pub const INTERVIEW_SCHEMA_VERSION: u32 = 1;
/// Limite de decisões por entrevista.
pub const MAX_DECISIONS: usize = 40;

/// Situação da entrevista.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InterviewStatus {
    Active,
    Paused,
    Done,
}

/// `Review`: já tem resposta, mas uma decisão da qual depende mudou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DecisionStatus {
    #[default]
    Pending,
    Decided,
    Review,
}

/// Uma alternativa oferecida.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct DecisionOption {
    pub title: String,
    pub detail: String,
}

impl fmt::Debug for DecisionOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DecisionOption(..)")
    }
}

/// Uma pergunta e o que a pessoa decidiu sobre ela.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "WireDecision", into = "WireDecision")]
pub struct Decision {
    pub id: String,
    pub question: String,
    /// Por que a pergunta importa ou, no Grill Me, o contraexemplo.
    pub context: String,
    pub recommendation: Option<String>,
    pub why: Option<String>,
    pub options: Vec<DecisionOption>,
    pub answer: Option<String>,
    pub reason: Option<String>,
    pub status: DecisionStatus,
    /// A pessoa escolheu deixar em aberto.
    pub skipped: bool,
    pub revision: u32,
    pub depends_on: Vec<String>,
    /// Skill que levantou a decisão.
    pub skill_id: Option<String>,
}

/// Sem os textos: são conteúdo da conversa.
impl fmt::Debug for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decision")
            .field("id", &self.id)
            .field("status", &self.status)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

impl Decision {
    /// Alternativas que a pessoa não escolheu. Continuam no registro.
    pub fn discarded(&self) -> impl Iterator<Item = &DecisionOption> {
        self.options
            .iter()
            .filter(|o| self.answer.as_ref().is_some_and(|a| *a != o.title))
    }
}

/// Texto produzido por Planejar ou Revisar. `based_on` é a revisão das decisões usadas nele.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub message_id: String,
    pub skill_id: String,
    pub based_on: u32,
    /// Edição da pessoa; vence o texto da IA.
    pub edited: Option<String>,
}

impl fmt::Debug for Proposal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Proposal")
            .field("based_on", &self.based_on)
            .finish_non_exhaustive()
    }
}

/// Estado completo da entrevista, guardado junto da conversa.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WireInterview", into = "WireInterview")]
pub struct Interview {
    pub skill: SkillRef,
    pub goal: String,
    pub status: InterviewStatus,
    pub decisions: Vec<Decision>,
    /// Pergunta na tela. `None` enquanto a próxima não chega.
    pub current_id: Option<String>,
    /// A IA avisou que não há lacuna crítica sem resposta.
    pub exhausted: bool,
    /// Cresce a cada resposta da pessoa.
    pub revision: u32,
    pub proposal: Option<Proposal>,
}

impl fmt::Debug for Interview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Interview")
            .field("skill", &self.skill)
            .field("status", &self.status)
            .field("decisions", &self.decisions)
            .field("current_id", &self.current_id)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

impl Interview {
    /// Entrevista vazia.
    pub fn new(skill: SkillRef, goal: impl Into<String>) -> Self {
        Self {
            skill,
            goal: goal.into(),
            status: InterviewStatus::Active,
            decisions: Vec::new(),
            current_id: None,
            exhausted: false,
            revision: 0,
            proposal: None,
        }
    }

    /// Lê o JSON guardado. Versão futura é recusada: não grave por cima do original.
    pub fn from_json(text: &str) -> Result<Self, DecodeError> {
        serde_json::from_value(versioned(text, INTERVIEW_SCHEMA_VERSION)?)
            .map_err(|_| DecodeError::Invalid)
    }

    /// JSON versionado.
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }

    /// Decisão com este id.
    pub fn decision(&self, id: &str) -> Option<&Decision> {
        self.decisions.iter().find(|d| d.id == id)
    }

    /// Pergunta na tela.
    pub fn current(&self) -> Option<&Decision> {
        self.decision(self.current_id.as_deref()?)
    }

    /// Decisões fechadas.
    pub fn decided(&self) -> impl Iterator<Item = &Decision> {
        self.decisions
            .iter()
            .filter(|d| d.status == DecisionStatus::Decided)
    }

    /// Pendentes e em revisão.
    pub fn open(&self) -> impl Iterator<Item = &Decision> {
        self.decisions
            .iter()
            .filter(|d| d.status != DecisionStatus::Decided)
    }

    /// A proposta foi escrita antes da última mudança.
    pub fn proposal_stale(&self) -> bool {
        self.proposal
            .as_ref()
            .is_some_and(|p| p.based_on != self.revision)
    }

    /// Registra a resposta. Se ela mudou, o que dependia da anterior volta para revisão.
    /// Falso se o id não existe ou a resposta é vazia.
    pub fn answer(&mut self, id: &str, answer: &str, reason: Option<&str>) -> bool {
        let text = answer.trim();
        let Some(old) = self.decision(id) else {
            return false;
        };
        if text.is_empty() {
            return false;
        }
        let affected = match &old.answer {
            Some(previous) if previous != text => self.dependents_of(id),
            _ => HashSet::new(),
        };
        for d in &mut self.decisions {
            if d.id == id {
                d.answer = Some(text.to_string());
                d.reason = reason
                    .map(str::trim)
                    .filter(|r| !r.is_empty())
                    .map(str::to_string);
                d.status = DecisionStatus::Decided;
                d.skipped = false;
                d.revision += 1;
            } else if affected.contains(&d.id) && d.status == DecisionStatus::Decided {
                d.status = DecisionStatus::Review;
            }
        }
        if self.current_id.as_deref() == Some(id) {
            self.current_id = None;
        }
        self.revision += 1;
        self.exhausted &= affected.is_empty();
        true
    }

    /// Confirma, sem mudar, uma resposta que estava em revisão.
    pub fn keep(&mut self, id: &str) -> bool {
        let Some(d) = self
            .decision(id)
            .filter(|d| d.status == DecisionStatus::Review)
        else {
            return false;
        };
        let (answer, reason) = (d.answer.clone().unwrap_or_default(), d.reason.clone());
        self.answer(id, &answer, reason.as_deref())
    }

    /// Deixa em aberto por escolha da pessoa.
    pub fn skip(&mut self, id: &str) -> bool {
        let Some(d) = self.decisions.iter_mut().find(|d| d.id == id) else {
            return false;
        };
        if d.status == DecisionStatus::Pending {
            d.skipped = true;
        }
        if self.current_id.as_deref() == Some(id) {
            self.current_id = None;
        }
        self.revision += 1;
        true
    }

    /// Volta a uma decisão anterior para corrigir.
    pub fn revisit(&mut self, id: &str) -> bool {
        let found = self.decision(id).is_some();
        if found {
            self.current_id = Some(id.to_string());
        }
        found
    }

    /// Põe na tela a primeira decisão em revisão, se houver.
    pub fn show_review(&mut self) -> bool {
        let review = self
            .decisions
            .iter()
            .find(|d| d.status == DecisionStatus::Review);
        let Some(id) = review.map(|d| d.id.clone()) else {
            return false;
        };
        self.current_id = Some(id);
        true
    }

    /// Troca a skill levando as decisões já tomadas.
    pub fn switch_skill(&mut self, skill: SkillRef) {
        self.skill = skill;
        self.status = InterviewStatus::Active;
        self.current_id = None;
        self.exhausted = false;
    }

    /// Volta ao estado anterior à última resposta. A revisão continua crescendo.
    pub(super) fn restore(&mut self, previous: Interview) {
        let revision = self.revision + 1;
        self.decisions = previous.decisions;
        self.current_id = previous.current_id;
        self.exhausted = previous.exhausted;
        // Proposta feita com as decisões restauradas volta a valer.
        if let Some(p) = &mut self.proposal
            && p.based_on == previous.revision
        {
            p.based_on = revision;
        }
        self.revision = revision;
    }

    /// Todas as decisões que dependem de `id`, direta ou indiretamente.
    pub fn dependents_of(&self, id: &str) -> HashSet<String> {
        let mut found: HashSet<String> = HashSet::new();
        let mut frontier = HashSet::from([id.to_string()]);
        while !frontier.is_empty() {
            frontier = self
                .decisions
                .iter()
                .filter(|d| d.id != id && !found.contains(&d.id))
                .filter(|d| d.depends_on.iter().any(|t| frontier.contains(t)))
                .map(|d| d.id.clone())
                .collect();
            found.extend(frontier.iter().cloned());
        }
        found
    }

    /// Acrescenta o que a IA perguntou. Decisões já respondidas ficam como a pessoa deixou.
    pub fn merge(&mut self, reply: &SkillReply) {
        let round: Vec<&Decision> = reply
            .gaps
            .iter()
            .chain(reply.next.as_ref())
            .filter(|d| {
                self.decision(&d.id)
                    .is_none_or(|k| k.status != DecisionStatus::Decided)
            })
            .collect();
        for incoming in &round {
            if let Some(known) = self.decisions.iter_mut().find(|d| d.id == incoming.id) {
                known.question.clone_from(&incoming.question);
                if !incoming.context.is_empty() {
                    known.context.clone_from(&incoming.context);
                }
                if incoming.recommendation.is_some() {
                    known.recommendation.clone_from(&incoming.recommendation);
                }
                if incoming.why.is_some() {
                    known.why.clone_from(&incoming.why);
                }
                if !incoming.options.is_empty() {
                    known.options.clone_from(&incoming.options);
                }
            } else if self.decisions.len() < MAX_DECISIONS {
                self.decisions.push(Decision {
                    depends_on: Vec::new(),
                    skill_id: Some(self.skill.id.clone()),
                    ..(*incoming).clone()
                });
            }
        }
        // As ligações entram depois de todas as perguntas da rodada: a ordem do JSON não importa.
        for incoming in &round {
            for target in &incoming.depends_on {
                if *target == incoming.id
                    || self.decision(target).is_none()
                    || self.depends_on(target, &incoming.id)
                {
                    continue;
                }
                if let Some(d) = self.decisions.iter_mut().find(|d| d.id == incoming.id)
                    && !d.depends_on.contains(target)
                {
                    d.depends_on.push(target.clone());
                }
            }
        }
        self.current_id = reply
            .next
            .as_ref()
            .and_then(|next| self.decision(&next.id))
            .filter(|d| d.status != DecisionStatus::Decided)
            .map(|d| d.id.clone());
        self.exhausted = self.current_id.is_none() && reply.done;
    }

    /// Se `from` já depende de `target`: aceitar a ligação inversa criaria um ciclo.
    fn depends_on(&self, from: &str, target: &str) -> bool {
        let mut seen = HashSet::new();
        let mut stack = vec![from];
        while let Some(id) = stack.pop() {
            if id == target {
                return true;
            }
            if seen.insert(id)
                && let Some(d) = self.decision(id)
            {
                stack.extend(d.depends_on.iter().map(String::as_str));
            }
        }
        false
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireDecision {
    id: String,
    question: String,
    context: Option<String>,
    recommendation: Option<String>,
    why: Option<String>,
    #[serde(default)]
    options: Vec<String>,
    #[serde(default)]
    option_details: Vec<String>,
    answer: Option<String>,
    reason: Option<String>,
    status: DecisionStatus,
    #[serde(default)]
    skipped: bool,
    revision: u32,
    #[serde(default)]
    depends_on: Vec<String>,
    skill_id: Option<String>,
}

impl From<WireDecision> for Decision {
    fn from(w: WireDecision) -> Self {
        let mut details = w.option_details.into_iter();
        Self {
            id: w.id,
            question: w.question,
            context: w.context.unwrap_or_default(),
            recommendation: w.recommendation,
            why: w.why,
            options: w
                .options
                .into_iter()
                .map(|title| DecisionOption {
                    title,
                    detail: details.next().unwrap_or_default(),
                })
                .collect(),
            answer: w.answer,
            reason: w.reason,
            status: w.status,
            skipped: w.skipped,
            revision: w.revision,
            depends_on: w.depends_on,
            skill_id: w.skill_id,
        }
    }
}

impl From<Decision> for WireDecision {
    fn from(d: Decision) -> Self {
        let (options, option_details) = d.options.into_iter().map(|o| (o.title, o.detail)).unzip();
        Self {
            id: d.id,
            question: d.question,
            context: Some(d.context),
            recommendation: d.recommendation,
            why: d.why,
            options,
            option_details,
            answer: d.answer,
            reason: d.reason,
            status: d.status,
            skipped: d.skipped,
            revision: d.revision,
            depends_on: d.depends_on,
            skill_id: d.skill_id,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireInterview {
    schema: u32,
    skill: SkillRef,
    status: InterviewStatus,
    goal: String,
    current_id: Option<String>,
    #[serde(default)]
    exhausted: bool,
    revision: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    proposal: Option<Proposal>,
    decisions: Vec<Decision>,
}

impl TryFrom<WireInterview> for Interview {
    type Error = &'static str;

    fn try_from(w: WireInterview) -> Result<Self, Self::Error> {
        if w.schema != INTERVIEW_SCHEMA_VERSION {
            return Err("versão não suportada");
        }
        let ids: HashSet<String> = w.decisions.iter().map(|d| d.id.clone()).collect();
        if ids.len() != w.decisions.len() {
            return Err("decisão repetida");
        }
        let revision = w
            .revision
            .unwrap_or_else(|| w.decisions.iter().map(|d| d.revision).sum());
        let mut decisions = w.decisions;
        for d in &mut decisions {
            d.depends_on.retain(|id| ids.contains(id));
        }
        Ok(Self {
            skill: w.skill,
            goal: w.goal,
            status: w.status,
            decisions,
            current_id: w.current_id.filter(|id| ids.contains(id)),
            exhausted: w.exhausted,
            revision,
            proposal: w.proposal,
        })
    }
}

impl From<Interview> for WireInterview {
    fn from(i: Interview) -> Self {
        Self {
            schema: INTERVIEW_SCHEMA_VERSION,
            skill: i.skill,
            status: i.status,
            goal: i.goal,
            current_id: i.current_id,
            exhausted: i.exhausted,
            revision: Some(i.revision),
            proposal: i.proposal,
            decisions: i.decisions,
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serde_json::Value;

    pub(crate) fn q(id: &str, depends: &[&str]) -> Decision {
        Decision {
            id: id.into(),
            question: format!("{id}?"),
            depends_on: depends.iter().map(|d| d.to_string()).collect(),
            ..Decision::default()
        }
    }

    pub(crate) fn reply(next: Option<Decision>, gaps: Vec<Decision>, done: bool) -> SkillReply {
        SkillReply {
            gaps,
            next,
            done,
            summary: String::new(),
        }
    }

    pub(crate) fn empty() -> Interview {
        let skill = SkillRef {
            id: "questionario".into(),
            version: 1,
        };
        Interview::new(skill, "Reduzir o tempo de atendimento")
    }

    fn ask(i: &mut Interview, decision: Decision) {
        i.merge(&reply(Some(decision), vec![], false));
    }

    fn open_ids(i: &Interview) -> Vec<&str> {
        i.open().map(|d| d.id.as_str()).collect()
    }

    #[test]
    fn changing_an_answer_sends_everything_that_depends_on_it_to_review() {
        let mut i = empty();
        for (id, deps, answer) in [
            ("a", vec![], "Triagem"),
            ("b", vec!["a"], "Humano"),
            ("c", vec!["b"], "Piloto"),
            ("d", vec![], "Outra"),
        ] {
            ask(&mut i, q(id, &deps));
            assert!(i.answer(id, answer, None));
        }
        assert!(i.answer("a", "Busca", Some("mais simples")));
        assert_eq!(open_ids(&i), ["b", "c"]);
        assert_eq!(i.decisions[1].answer.as_deref(), Some("Humano"));
        assert_eq!(i.decisions[3].status, DecisionStatus::Decided);
        assert!(i.keep("b"));
        assert_eq!(i.decisions[1].status, DecisionStatus::Decided);
        assert!(!i.keep("b"));
    }

    #[test]
    fn repeating_the_same_answer_invalidates_nothing() {
        let mut i = empty();
        ask(&mut i, q("a", &[]));
        i.answer("a", "x", None);
        ask(&mut i, q("b", &["a"]));
        i.answer("b", "y", None);
        i.answer("a", " x ", None);
        assert_eq!(i.open().count(), 0);
        assert!(!i.answer("a", "  ", None) && !i.answer("zzz", "x", None));
    }

    #[test]
    fn the_model_cannot_rewrite_an_answer() {
        let mut i = empty();
        ask(&mut i, q("a", &[]));
        i.answer("a", "minha resposta", None);
        let changed = Decision {
            question: "trocada?".into(),
            recommendation: Some("outra".into()),
            ..q("a", &[])
        };
        ask(&mut i, changed);
        assert_eq!(i.decisions.len(), 1);
        assert_eq!(i.decisions[0].question, "a?");
        assert_eq!(i.decisions[0].answer.as_deref(), Some("minha resposta"));
        assert!(i.current_id.is_none() && !i.exhausted);
    }

    #[test]
    fn a_gap_may_depend_on_the_question_of_the_same_round() {
        let mut i = empty();
        i.merge(&reply(Some(q("a", &[])), vec![q("b", &["a"])], false));
        assert_eq!(i.dependents_of("a"), HashSet::from(["b".to_string()]));
    }

    #[test]
    fn a_circular_dependency_is_dropped() {
        let mut i = empty();
        ask(&mut i, q("a", &[]));
        i.answer("a", "1", None);
        ask(&mut i, q("b", &["a"]));
        i.merge(&reply(None, vec![q("b", &["a"])], true));
        assert_eq!(i.decisions[1].depends_on, ["a"]);
        assert_eq!(i.dependents_of("a"), HashSet::from(["b".to_string()]));

        let mut pending = empty();
        pending.merge(&reply(Some(q("x", &[])), vec![q("y", &[])], false));
        ask(&mut pending, q("y", &["x"]));
        ask(&mut pending, q("x", &["y"]));
        assert!(!pending.dependents_of("x").contains("x"));
        assert!(pending.dependents_of("y").is_empty());
    }

    #[test]
    fn skipping_keeps_the_question_open_and_discarded_options_stay() {
        let options = ["A", "B", "C"]
            .map(|t| DecisionOption {
                title: t.into(),
                detail: String::new(),
            })
            .to_vec();
        let mut i = empty();
        let first = Decision {
            options,
            ..q("a", &[])
        };
        i.merge(&reply(Some(first), vec![q("prazo", &[])], false));
        i.answer("a", "B", None);
        assert!(i.skip("prazo"));
        let discarded: Vec<&str> = i
            .decisions
            .iter()
            .find(|d| d.id == "a")
            .expect("a")
            .discarded()
            .map(|o| o.title.as_str())
            .collect();
        assert_eq!(discarded, ["A", "C"]);
        assert_eq!(open_ids(&i), ["prazo"]);
        assert!(i.decision("prazo").is_some_and(|d| d.skipped));
    }

    #[test]
    fn a_proposal_is_stale_after_another_answer() {
        let mut i = empty();
        ask(&mut i, q("a", &[]));
        i.answer("a", "x", None);
        i.proposal = Some(Proposal {
            message_id: "m".into(),
            skill_id: "planejar".into(),
            based_on: i.revision,
            edited: None,
        });
        assert!(!i.proposal_stale());
        i.answer("a", "y", None);
        assert!(i.proposal_stale());
    }

    #[test]
    fn the_record_never_grows_past_the_limit() {
        let mut i = empty();
        for n in 0..MAX_DECISIONS + 5 {
            ask(&mut i, q(&format!("d{n}"), &[]));
        }
        assert_eq!(i.decisions.len(), MAX_DECISIONS);
        assert!(i.current_id.is_none());
    }

    fn contracts() -> Vec<(String, String, String)> {
        let text = include_str!("../../../../docs/qa/evolucao-v1/fixtures/contratos.json");
        let root: Value = serde_json::from_str(text).expect("fixtures");
        root["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .filter(|c| c["contract"] == "interview")
            .map(|c| {
                let field = |k: &str| c[k].as_str().expect("texto").to_string();
                (field("name"), field("expect"), c["value"].to_string())
            })
            .collect()
    }

    #[test]
    fn interview_contracts_decode_as_declared_and_survive_a_round_trip() {
        let cases = contracts();
        assert_eq!(cases.len(), 4);
        for (name, expect, value) in cases {
            let original = value.clone();
            match (expect.as_str(), Interview::from_json(&value)) {
                ("ok", Ok(i)) => {
                    let again = Interview::from_json(&i.to_json().expect("json"));
                    assert_eq!(again, Ok(i), "{name}");
                }
                ("future", Err(DecodeError::Future(99))) => {
                    assert!(serde_json::from_str::<Interview>(&value).is_err(), "{name}");
                }
                ("invalid", Err(DecodeError::Invalid)) => {}
                (_, other) => panic!("{name}: {other:?}"),
            }
            assert_eq!(value, original);
        }
    }

    #[test]
    fn the_json_keeps_every_field_and_the_android_layout() {
        let mut i = empty();
        let option = DecisionOption {
            title: "A".into(),
            detail: "barato".into(),
        };
        ask(
            &mut i,
            Decision {
                options: vec![option],
                ..q("a", &[])
            },
        );
        i.answer("a", "A", Some("motivo"));
        i.proposal = Some(Proposal {
            message_id: "m".into(),
            skill_id: "planejar".into(),
            based_on: 1,
            edited: Some("texto".into()),
        });
        let text = i.to_json().expect("json");
        let value: Value = serde_json::from_str(&text).expect("valor");
        assert_eq!(value["schema"], 1);
        assert_eq!(value["decisions"][0]["options"][0], "A");
        assert_eq!(value["decisions"][0]["optionDetails"][0], "barato");
        assert_eq!(value["proposal"]["basedOn"], 1);
        assert_eq!(Interview::from_json(&text), Ok(i));
    }

    #[test]
    fn repeated_ids_are_invalid_and_dangling_links_are_dropped() {
        let base = r#"{"schema":1,"skill":{"id":"s","version":1},"status":"active","goal":"g","currentId":"x","decisions":["#;
        let d = r#"{"id":"a","question":"a?","status":"decided","revision":2,"dependsOn":["x"]}"#;
        let twice = format!("{base}{d},{d}]}}");
        assert_eq!(Interview::from_json(&twice), Err(DecodeError::Invalid));
        let one = Interview::from_json(&format!("{base}{d}]}}")).expect("ok");
        assert!(one.current_id.is_none() && one.decisions[0].depends_on.is_empty());
        assert_eq!(one.revision, 2);
    }

    #[test]
    fn debug_never_shows_conversation_text() {
        let mut i = empty();
        ask(&mut i, q("a", &[]));
        i.answer("a", "resposta privada", Some("motivo privado"));
        let shown = format!("{i:?}");
        assert!(!shown.contains("privad") && !shown.contains("atendimento"));
    }
}
