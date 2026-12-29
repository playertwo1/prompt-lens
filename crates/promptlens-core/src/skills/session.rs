//! Ações da pessoa em uma conversa com skill. O estado muda antes do pedido seguinte: sem conta, sem
//! rede ou com o app fechado no meio, a decisão continua lá e [`SkillState::ask_next`] retoma. Nada é
//! enviado sozinho: as ações só devolvem [`Step::Ask`] quando cabe chamar o modelo.
//!
//! Todo texto da pessoa e da IA passa pela máscara do catálogo antes de entrar no registro.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;

use super::catalog::{SkillCatalog, SkillFile, SkillRef, SkillResolution};
use super::interview::{
    AssessmentVerdict, BugReport, DecisionStatus, Interview, InterviewStatus, Proposal,
    RegressionProof,
};
use super::origins::resolve_conversation;
use super::protocol::{
    SAFE_CONTEXT_CHARS, answer_turn, condense_for_context, ensure_markdown_document, parse_reply,
    skip_turn, with_open_items,
};

/// O que fazer depois de uma ação.
#[derive(Clone, PartialEq, Eq)]
pub enum Step {
    /// Enviar ao modelo, com este texto como fala da pessoa.
    Ask(String),
    /// Nada a enviar; só o estado mudou.
    LocalOnly,
}

impl fmt::Debug for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Step::Ask(_) => "Ask(..)",
            Step::LocalOnly => "LocalOnly",
        })
    }
}

/// Por que uma ação ou um envio não pode acontecer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillError {
    /// Saiu do catálogo ou é incompatível.
    SkillUnavailable,
    /// O roteiro mudou no catálogo ou a sessão antiga não tem digest (S8).
    SkillVersionChanged,
    /// Há decisão em revisão a confirmar antes de enviar.
    ReviewPending,
    EmptyText,
    DecisionMissing,
    NoInterview,
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Skill ativa e registro de decisões de uma conversa.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillState {
    pub skill: Option<SkillRef>,
    /// Vale só para a próxima resposta.
    #[serde(default, skip_serializing_if = "is_false")]
    pub skill_once: bool,
    /// A pessoa fixou a versão anterior do roteiro (S8).
    #[serde(default, skip_serializing_if = "is_false")]
    pub skill_pinned: bool,
    pub interview: Option<Interview>,
    /// Registro antes da última resposta; não é gravado.
    #[serde(skip)]
    previous: Option<Box<Interview>>,
}

/// Pedido mascarado e reduzido à janela segura, para um texto longo ser aceito em vez de recusado.
fn prepared<F: SkillFile>(catalog: &SkillCatalog<F>, text: &str) -> String {
    condense_for_context(&catalog.mask(text), SAFE_CONTEXT_CHARS)
}

impl SkillState {
    /// Começa ou troca a skill de entrevista ou documento. Decisões já tomadas seguem para a nova.
    pub fn start<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        skill_id: &str,
        goal: &str,
        turn: &str,
    ) -> Result<Step, SkillError> {
        let skill = catalog.find(skill_id).filter(|s| s.compatible());
        let reference = skill.ok_or(SkillError::SkillUnavailable)?.skill_ref();
        match &mut self.interview {
            Some(interview) => interview.switch_skill(reference.clone()),
            None if goal.trim().is_empty() => return Err(SkillError::EmptyText),
            None => {
                self.interview = Some(Interview::new(reference.clone(), prepared(catalog, goal)))
            }
        }
        self.skill = Some(reference);
        self.skill_once = false;
        self.skill_pinned = false;
        self.previous = None;
        let turn = if turn.trim().is_empty() { goal } else { turn };
        self.advance(catalog, catalog.mask(turn))
    }

    /// Usa uma skill de orientação: só na próxima resposta (`once`) ou até ser removida.
    pub fn guide<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        skill_id: &str,
        once: bool,
    ) -> Result<(), SkillError> {
        let skill = catalog.find(skill_id).filter(|s| s.compatible());
        self.skill = Some(skill.ok_or(SkillError::SkillUnavailable)?.skill_ref());
        self.skill_once = once;
        self.skill_pinned = false;
        Ok(())
    }

    /// Remove a skill ativa. Para desfazer, chame [`SkillState::guide`] de novo.
    pub fn stop_guiding(&mut self) {
        self.skill = None;
        self.skill_once = false;
        self.skill_pinned = false;
    }

    /// Volta à conversa comum; as decisões ficam guardadas.
    pub fn leave(&mut self) {
        self.pause();
        self.stop_guiding();
    }

    /// Pausa a entrevista.
    pub fn pause(&mut self) -> bool {
        let Some(interview) = &mut self.interview else {
            return false;
        };
        interview.status = InterviewStatus::Paused;
        true
    }

    /// Retoma a entrevista e sua skill.
    pub fn resume(&mut self) -> bool {
        let Some(interview) = &mut self.interview else {
            return false;
        };
        interview.status = InterviewStatus::Active;
        self.skill = Some(interview.skill.clone());
        self.skill_once = false;
        true
    }

    /// Fixa a versão anterior da skill (S8) quando o digest bate com [`SkillCatalog::find_previous`].
    /// Nada é enviado.
    pub fn keep_previous_skill<F: SkillFile>(&mut self, catalog: &SkillCatalog<F>) -> bool {
        let Some(reference) = &self.skill else {
            return false;
        };
        if !matches!(
            catalog.resolve(reference, false),
            SkillResolution::Changed {
                previous: Some(_),
                ..
            }
        ) {
            return false;
        }
        self.skill_pinned = true;
        true
    }

    /// Adota a versão atual do catálogo (S8), somando 1 na revisão do roteiro sem mexer na revisão
    /// das respostas. Nada é enviado automaticamente.
    pub fn use_current_skill<F: SkillFile>(&mut self, catalog: &SkillCatalog<F>) -> bool {
        let Some(reference) = &self.skill else {
            return false;
        };
        let target = match catalog.resolve(reference, false) {
            SkillResolution::Changed { current, .. }
            | SkillResolution::UnknownVersion { current } => current.skill_ref(),
            _ => return false,
        };
        // Só o roteiro da própria entrevista muda: outra skill usada na conversa não o substitui.
        if let Some(interview) = &mut self.interview
            && interview.skill.id == target.id
        {
            interview.use_skill(target.clone());
        }
        self.skill = Some(target);
        self.skill_pinned = false;
        true
    }

    /// Inicia uma nova rodada de perguntas por toque explícito (S12) após atingir o limite do ciclo.
    pub fn new_round<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        turn: &str,
    ) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        interview.start_new_round();
        self.advance(catalog, catalog.mask(turn))
    }

    /// Registra o parecer escolhido pela pessoa na avaliação de ideia (S11).
    /// Operação estritamente local: nunca envia nada sozinha nem cria plano/tarefas.
    pub fn record_assessment_verdict<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        verdict: Option<AssessmentVerdict>,
        reason: Option<&str>,
    ) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        let masked_reason = reason
            .filter(|r| !r.trim().is_empty())
            .map(|r| catalog.mask(r));
        interview.record_verdict(verdict, masked_reason.as_deref());
        Ok(Step::LocalOnly)
    }

    /// Vincula a sessão de especificação aberta a partir de um parecer `avancar` (S11).
    pub fn link_spec_session(&mut self, spec_session_id: &str) -> bool {
        self.interview
            .as_mut()
            .is_some_and(|i| i.link_spec_session(spec_session_id))
    }

    /// Aplica correção de um achado de qualidade (S13) depois de a pessoa revisar a diferença.
    /// Operação local: nunca envia nada sozinha.
    pub fn fix_finding<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        finding_id: &str,
        updated_goal: &str,
        note: Option<&str>,
    ) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        if updated_goal.trim().is_empty() {
            return Err(SkillError::EmptyText);
        }
        let masked_goal = prepared(catalog, updated_goal);
        let masked_note = note
            .filter(|n| !n.trim().is_empty())
            .map(|n| catalog.mask(n));
        if !interview.fix_finding(finding_id, &masked_goal, masked_note.as_deref()) {
            return Err(SkillError::DecisionMissing);
        }
        Ok(Step::LocalOnly)
    }

    /// Marca um achado de qualidade como inaplicável (S13). Exige motivo obrigatório.
    pub fn mark_finding_inapplicable<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        finding_id: &str,
        note: &str,
    ) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        if note.trim().is_empty() {
            return Err(SkillError::EmptyText);
        }
        let masked_note = catalog.mask(note);
        if !interview.mark_finding_inapplicable(finding_id, &masked_note) {
            return Err(SkillError::DecisionMissing);
        }
        Ok(Step::LocalOnly)
    }

    /// Mantém um achado explicitamente pendente (S13).
    pub fn keep_finding_pending(&mut self, finding_id: &str) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        if !interview.keep_finding_pending(finding_id) {
            return Err(SkillError::DecisionMissing);
        }
        Ok(Step::LocalOnly)
    }

    /// Reavalia apenas os achados afetados (S13). Sem achados afetados, não envia nada à IA.
    pub fn reevaluate_findings<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        finding_ids: &[String],
        turn: &str,
    ) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        let ids: Vec<String> = interview
            .affected_findings((!finding_ids.is_empty()).then_some(finding_ids))
            .into_iter()
            .map(|f| f.id.clone())
            .collect();
        if ids.is_empty() {
            return Ok(Step::LocalOnly);
        }
        interview.prepare_reevaluation(Some(&ids));
        let base = if turn.trim().is_empty() {
            "Reavaliar achados"
        } else {
            turn.trim()
        };
        let targeted = format!("{base}\nAchados: {}", ids.join(", "));
        self.advance(catalog, catalog.mask(&targeted))
    }

    /// Atualiza os campos do relato de bug informados pela pessoa, aplicando máscara antes do disco (S14).
    pub fn update_bug_report<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        report: BugReport,
    ) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        let mask_opt =
            |v: Option<String>| v.filter(|s| !s.trim().is_empty()).map(|s| catalog.mask(&s));
        interview.update_bug_report(BugReport {
            version: mask_opt(report.version),
            environment: mask_opt(report.environment),
            steps: mask_opt(report.steps),
            expected: mask_opt(report.expected),
            observed: mask_opt(report.observed),
            frequency: mask_opt(report.frequency),
        });
        Ok(Step::LocalOnly)
    }

    /// Aprova ou recusa o diagnóstico de bug (S14). Recusar encerra localmente sem despacho.
    pub fn approve_bug_diagnosis(&mut self, approved: bool) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        let Some(bug) = &interview.bug else {
            return Err(SkillError::DecisionMissing);
        };
        if approved && !bug.normalized().can_approve() {
            return Err(SkillError::EmptyText);
        }
        if !interview.approve_bug_diagnosis(approved) {
            return Err(SkillError::DecisionMissing);
        }
        Ok(Step::LocalOnly)
    }

    /// Registra prova antes/depois (S14), aplicando máscara antes do disco. Nada é executado pelo app.
    pub fn record_bug_proof<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        before: Option<RegressionProof>,
        after: Option<RegressionProof>,
    ) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        let mask_proof = |p: RegressionProof| RegressionProof {
            config: catalog.mask(&p.config),
            result: catalog.mask(&p.result),
        };
        let next_before = before
            .map(mask_proof)
            .or_else(|| interview.bug.as_ref().and_then(|b| b.before.clone()));
        let next_after = after
            .map(mask_proof)
            .or_else(|| interview.bug.as_ref().and_then(|b| b.after.clone()));
        interview.record_bug_proof(next_before, next_after);
        Ok(Step::LocalOnly)
    }

    /// Gera o prompt de correção limitado ao caso e à regressão, somente após aprovação explícita (S14).
    pub fn bug_fix_prompt(&self, lang: Lang) -> Option<String> {
        self.interview.as_ref()?.bug_fix_prompt(lang)
    }

    /// Grava a resposta. Com `ask_next` falso a pessoa vai levar a decisão para outra skill.
    pub fn answer<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        decision_id: &str,
        answer: &str,
        reason: Option<&str>,
        ask_next: bool,
    ) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        let decision = interview
            .decision(decision_id)
            .ok_or(SkillError::DecisionMissing)?;
        if answer.trim().is_empty() {
            return Err(SkillError::EmptyText);
        }
        let question = decision.question.clone();
        let text = catalog.mask(answer);
        let why = reason
            .filter(|r| !r.trim().is_empty())
            .map(|r| catalog.mask(r));
        let previous = Box::new(interview.clone());
        if !interview.answer(decision_id, &text, why.as_deref()) {
            return Err(SkillError::EmptyText);
        }
        self.previous = Some(previous);
        if interview.show_review() || !ask_next {
            return Ok(Step::LocalOnly);
        }
        self.advance(catalog, answer_turn(&question, &text, why.as_deref()))
    }

    /// Deixa a pergunta em aberto; `label` é o texto traduzido da ação.
    pub fn skip<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        decision_id: &str,
        label: &str,
    ) -> Result<Step, SkillError> {
        let interview = self.interview.as_mut().ok_or(SkillError::NoInterview)?;
        let decision = interview
            .decision(decision_id)
            .ok_or(SkillError::DecisionMissing)?;
        let turn = skip_turn(&decision.question, label);
        let previous = Box::new(interview.clone());
        interview.skip(decision_id);
        self.previous = Some(previous);
        self.advance(catalog, turn)
    }

    /// Se há uma resposta ou um "deixar em aberto" a desfazer.
    pub fn can_undo(&self) -> bool {
        matches!((&self.previous, &self.interview), (Some(p), Some(i)) if i.revision == p.revision + 1)
    }

    /// Desfaz a última resposta ou "deixar em aberto" desta execução. Não chama o modelo.
    pub fn undo(&mut self) -> bool {
        if !self.can_undo() {
            return false;
        }
        match (self.previous.take(), &mut self.interview) {
            (Some(previous), Some(interview)) => {
                interview.restore(*previous);
                true
            }
            _ => false,
        }
    }

    /// Volta a uma decisão anterior para editar.
    pub fn revisit(&mut self, decision_id: &str) -> bool {
        self.interview
            .as_mut()
            .is_some_and(|i| i.revisit(decision_id))
    }

    /// Pede a próxima pergunta: toque explícito, depois de uma falha ou de uma retomada.
    pub fn ask_next<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        turn: &str,
    ) -> Result<Step, SkillError> {
        self.advance(catalog, catalog.mask(turn))
    }

    /// O que ficou em revisão volta à tela antes de qualquer pedido à IA.
    fn advance<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        turn: String,
    ) -> Result<Step, SkillError> {
        if self
            .interview
            .as_mut()
            .ok_or(SkillError::NoInterview)?
            .show_review()
        {
            return Ok(Step::LocalOnly);
        }
        match self.refusal(catalog) {
            Some(refusal) => Err(refusal),
            None => Ok(Step::Ask(condense_for_context(&turn, SAFE_CONTEXT_CHARS))),
        }
    }

    /// Consulte antes de qualquer envio, inclusive o do compositor.
    pub fn refusal<F: SkillFile>(&self, catalog: &SkillCatalog<F>) -> Option<SkillError> {
        let reference = self.skill.as_ref()?;
        match catalog.resolve(reference, self.skill_pinned) {
            SkillResolution::Unavailable => Some(SkillError::SkillUnavailable),
            SkillResolution::Changed { .. } | SkillResolution::UnknownVersion { .. } => {
                Some(SkillError::SkillVersionChanged)
            }
            SkillResolution::Matched { .. } => {
                let decisions = self.interview.iter().flat_map(|i| &i.decisions);
                let review = { decisions }.any(|d| d.status == DecisionStatus::Review);
                review.then_some(SkillError::ReviewPending)
            }
        }
    }

    /// Prompt de sistema do envio; `None` na conversa comum. `mark` é um valor aleatório novo.
    pub fn system<F: SkillFile>(&self, catalog: &SkillCatalog<F>, mark: &str) -> Option<String> {
        resolve_conversation(self, catalog, &[], None, None, &[], mark, None).system
    }

    /// Aplica a resposta completa do modelo. Fora do formato, nenhuma decisão muda.
    pub fn apply_reply<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        message_id: &str,
        text: &str,
    ) {
        let Some(skill) = self
            .skill
            .as_ref()
            .and_then(|r| catalog.usable(r, self.skill_pinned))
        else {
            return;
        };
        if let Some(interview) = &mut self.interview {
            if skill.asks_questions() {
                if let Some(reply) = parse_reply(text) {
                    interview.merge(&reply.map_text(|t| catalog.mask(t)));
                }
            } else if skill.writes_document() {
                interview.proposal = Some(Proposal {
                    message_id: message_id.to_string(),
                    skill_id: skill.id.clone(),
                    based_on: interview.revision,
                    edited: None,
                });
            }
        }
        if self.skill_once {
            self.stop_guiding();
        }
    }

    /// `message_id` é a proposta que estava na tela: uma edição atrasada não cai sobre a nova.
    pub fn edit_proposal<F: SkillFile>(
        &mut self,
        catalog: &SkillCatalog<F>,
        message_id: &str,
        text: &str,
    ) -> bool {
        let proposal = self.interview.as_mut().and_then(|i| i.proposal.as_mut());
        let Some(proposal) = proposal.filter(|p| p.message_id == message_id) else {
            return false;
        };
        proposal.edited = Some(catalog.mask(text));
        true
    }

    /// Texto pronto para o editor. `reply` é o texto da mensagem `proposal.message_id`: a edição da
    /// pessoa vence, e pontos em aberto nunca somem do texto da IA.
    pub fn proposal_text(&self, reply: Option<&str>, open_heading: &str) -> Option<String> {
        let interview = self.interview.as_ref()?;
        let proposal = interview.proposal.as_ref()?;
        match &proposal.edited {
            Some(edited) => Some(edited.clone()),
            None => {
                let raw = with_open_items(reply?, interview, open_heading);
                Some(ensure_markdown_document("Documento", &raw, &interview.goal))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::catalog::tests::Memory;
    use crate::skills::catalog::{BRAINSTORM, GRILL_ME, PLAN, QUESTIONNAIRE};

    fn catalog() -> SkillCatalog<Memory> {
        SkillCatalog::load(Memory::default(), |t: &str| t.replace("SEGREDO", "***"))
    }

    fn ask(id: &str, options: &str, depends: &str) -> String {
        format!(
            r#"{{"gaps":[],"next":{{"id":"{id}","question":"{id}?","recommendation":"R","options":[{options}],"dependsOn":[{depends}]}},"done":false}}"#
        )
    }

    fn is_ask(step: Result<Step, SkillError>) -> bool {
        matches!(step, Ok(Step::Ask(_)))
    }

    fn current(state: &SkillState) -> Option<&str> {
        state.interview.as_ref()?.current_id.as_deref()
    }

    fn record(state: &SkillState) -> &Interview {
        state.interview.as_ref().expect("entrevista")
    }

    /// Questionário com `a` e `b` (depende de `a`) respondidas.
    fn two_answers(c: &SkillCatalog<Memory>) -> SkillState {
        let mut s = SkillState::default();
        assert!(is_ask(s.start(c, QUESTIONNAIRE, "pedido", "")));
        s.apply_reply(c, "m1", &ask("a", "", ""));
        assert!(is_ask(s.answer(c, "a", "um", None, true)));
        s.apply_reply(c, "m2", &ask("b", "", "\"a\""));
        assert!(is_ask(s.answer(c, "b", "dois", None, true)));
        s.apply_reply(c, "m3", r#"{"next":null,"done":true}"#);
        s
    }

    #[test]
    fn brainstorm_to_grill_me_survives_a_restart_and_ends_in_a_plan_with_the_open_item() {
        let c = catalog();
        let mut first = SkillState::default();
        let step = first.start(&c, BRAINSTORM, "Reduzir o tempo SEGREDO", "");
        assert_eq!(step, Ok(Step::Ask("Reduzir o tempo ***".into())));
        let options = r#"{"title":"A","detail":"barato"},{"title":"B","detail":"médio"},{"title":"C","detail":"caro"}"#;
        first.apply_reply(&c, "m1", &ask("caminho", options, ""));
        assert_eq!(current(&first), Some("caminho"));
        assert_eq!(record(&first).goal, "Reduzir o tempo ***");

        assert_eq!(
            first.answer(&c, "caminho", "B", None, false),
            Ok(Step::LocalOnly)
        );
        assert!(is_ask(first.start(
            &c,
            GRILL_ME,
            "",
            "Levar a opção B ao Grill Me"
        )));
        let system = first.system(&c, "m").expect("sistema");
        assert!(system.contains("Decidido: B") && system.contains("descartadas: A; C"));
        first.apply_reply(&c, "m2", &ask("urgencia", "", "\"caminho\""));
        assert!(is_ask(first.answer(
            &c,
            "urgencia",
            "Atendimento humano",
            None,
            true
        )));
        first.apply_reply(&c, "m3", &ask("prazo", "", "\"caminho\""));
        assert_eq!(current(&first), Some("prazo"));
        assert!(first.pause());

        let saved = serde_json::to_string(&first).expect("json");
        let mut second: SkillState = serde_json::from_str(&saved).expect("volta");
        assert_eq!(record(&second).status, InterviewStatus::Paused);
        assert_eq!(current(&second), Some("prazo"));
        assert_eq!(second.skill.as_ref().map(|s| s.id.as_str()), Some(GRILL_ME));

        assert!(second.resume());
        assert!(is_ask(second.skip(&c, "prazo", "Deixar em aberto")));
        second.apply_reply(&c, "m4", r#"{"next":null,"done":true,"summary":"ok"}"#);
        assert!(record(&second).exhausted);
        assert!(is_ask(second.start(&c, PLAN, "", "Planejar")));
        second.apply_reply(&c, "m5", "# Plano\nPiloto de triagem");
        assert_eq!(
            second
                .proposal_text(Some("# Plano\nPiloto de triagem"), "Em aberto")
                .as_deref(),
            Some("# Plano\nPiloto de triagem\n\n## Em aberto\n- prazo?")
        );
    }

    #[test]
    fn editing_an_earlier_answer_reviews_dependents_before_asking_the_model() {
        let c = catalog();
        let mut s = two_answers(&c);
        assert!(is_ask(s.start(&c, PLAN, "", "Planejar")));
        s.apply_reply(&c, "m4", "plano 1");
        assert!(!record(&s).proposal_stale());

        assert!(s.revisit("a"));
        assert_eq!(s.answer(&c, "a", "três", None, true), Ok(Step::LocalOnly));
        assert_eq!(current(&s), Some("b"));
        let decision = record(&s).current().expect("atual");
        assert_eq!(decision.status, DecisionStatus::Review);
        assert!(record(&s).proposal_stale());
    }

    #[test]
    fn pending_review_holds_every_send_and_switching_skill_shows_it() {
        let c = catalog();
        let mut s = two_answers(&c);
        assert_eq!(s.answer(&c, "a", "três", None, true), Ok(Step::LocalOnly));
        assert_eq!(s.refusal(&c), Some(SkillError::ReviewPending));
        assert_eq!(s.start(&c, PLAN, "", "Planejar"), Ok(Step::LocalOnly));
        assert_eq!(current(&s), Some("b"));
        assert!(is_ask(s.answer(&c, "b", "dois", None, true)));
        s.apply_reply(&c, "m4", "plano");
        assert!(record(&s).proposal.is_some());
    }

    #[test]
    fn undo_restores_the_answer_and_its_dependents_once() {
        let c = catalog();
        let mut s = two_answers(&c);
        assert!(is_ask(s.start(&c, PLAN, "", "Planejar")));
        s.apply_reply(&c, "m4", "plano");
        assert!(!s.can_undo());
        assert_eq!(s.answer(&c, "a", "três", None, true), Ok(Step::LocalOnly));
        let revision = record(&s).revision;
        assert!(s.undo());
        let a = record(&s).decision("a").expect("a");
        assert_eq!(a.answer.as_deref(), Some("um"));
        assert_eq!(record(&s).open().count(), 0);
        assert!(record(&s).revision > revision);
        assert!(!record(&s).proposal_stale());
        assert!(!s.undo());
    }

    #[test]
    fn secrets_never_reach_the_record() {
        let c = catalog();
        let mut s = SkillState::default();
        assert!(is_ask(s.start(&c, QUESTIONNAIRE, "pedido", "")));
        s.apply_reply(&c, "m", r#"{"next":{"id":"a","question":"Usar SEGREDO?","options":[{"title":"SEGREDO","detail":"SEGREDO"}]},"done":false}"#);
        assert_eq!(
            record(&s).current().map(|d| d.question.as_str()),
            Some("Usar ***?")
        );
        let step = s.answer(&c, "a", "SEGREDO", Some("por SEGREDO"), true);
        assert_eq!(step, Ok(Step::Ask("Usar ***?\n***\npor ***".into())));
        assert!(!serde_json::to_string(&s).expect("json").contains("SEGREDO"));
    }

    #[test]
    fn an_answer_is_kept_when_the_request_fails_and_the_next_one_is_explicit() {
        let c = catalog();
        let mut s = SkillState::default();
        assert!(is_ask(s.start(&c, QUESTIONNAIRE, "pedido", "")));
        s.apply_reply(&c, "m", &ask("a", "", ""));
        assert!(is_ask(s.answer(&c, "a", "um", Some("porque sim"), true)));
        s.apply_reply(&c, "m2", "{\"next\":");
        let a = record(&s).decision("a").expect("a");
        assert_eq!(a.answer.as_deref(), Some("um"));
        assert_eq!(a.reason.as_deref(), Some("porque sim"));
        assert!(is_ask(s.ask_next(&c, "de novo")));
    }

    #[test]
    fn a_reply_outside_the_format_changes_no_decision() {
        let c = catalog();
        let mut s = SkillState::default();
        assert!(is_ask(s.start(&c, GRILL_ME, "pedido", "")));
        s.apply_reply(&c, "m", "Prefiro conversar em prosa.");
        assert!(record(&s).decisions.is_empty());
        assert!(current(&s).is_none() && !record(&s).exhausted);
    }

    #[test]
    fn a_guide_for_one_turn_is_removed_after_the_reply_and_plain_chat_has_no_instructions() {
        let mut c = SkillCatalog::load(Memory::default(), str::to_string);
        let preview = c
            .preview("---\nname: Tom\n---\nFale pouco.", None)
            .expect("prévia");
        assert!(c.install(&preview));
        let mut s = SkillState::default();
        assert_eq!(s.guide(&c, "tom", true), Ok(()));
        assert_eq!(s.system(&c, "m").as_deref(), Some("Fale pouco."));
        s.apply_reply(&c, "m", "certo");
        assert_eq!(s.skill, None);
        assert_eq!(s.system(&c, "m"), None);
    }

    #[test]
    fn a_missing_skill_keeps_the_record_and_refuses_to_send() {
        let mut c = SkillCatalog::load(Memory::default(), str::to_string);
        let preview = c
            .preview("---\nname: Tom\n---\nFale pouco.", None)
            .expect("prévia");
        c.install(&preview);
        let mut s = two_answers(&c);
        assert_eq!(s.guide(&c, "tom", false), Ok(()));
        c.remove("tom");
        assert_eq!(s.refusal(&c), Some(SkillError::SkillUnavailable));
        assert_eq!(s.ask_next(&c, "outra"), Err(SkillError::SkillUnavailable));
        assert_eq!(record(&s).decisions.len(), 2);
        s.stop_guiding();
        assert_eq!(s.refusal(&c), None);
    }

    #[test]
    fn leaving_keeps_the_decisions_and_resume_brings_the_skill_back() {
        let c = catalog();
        let mut s = two_answers(&c);
        s.leave();
        assert_eq!(s.skill, None);
        assert_eq!(record(&s).status, InterviewStatus::Paused);
        assert!(s.resume());
        assert_eq!(s.skill.as_ref().map(|r| r.id.as_str()), Some(QUESTIONNAIRE));
    }

    #[test]
    fn the_person_edit_wins_and_a_late_one_is_refused() {
        let c = catalog();
        let mut s = two_answers(&c);
        assert!(is_ask(s.start(&c, PLAN, "", "Planejar")));
        s.apply_reply(&c, "m4", "plano");
        assert!(!s.edit_proposal(&c, "antiga", "x"));
        assert!(s.edit_proposal(&c, "m4", "meu SEGREDO"));
        assert_eq!(
            s.proposal_text(None, "Em aberto").as_deref(),
            Some("meu ***")
        );
    }

    #[test]
    fn actions_fail_without_a_goal_skill_or_decision() {
        let c = catalog();
        let mut s = SkillState::default();
        assert_eq!(s.start(&c, PLAN, " ", ""), Err(SkillError::EmptyText));
        assert_eq!(
            s.start(&c, "nada", "g", ""),
            Err(SkillError::SkillUnavailable)
        );
        assert_eq!(s.ask_next(&c, "x"), Err(SkillError::NoInterview));
        assert!(is_ask(s.start(&c, QUESTIONNAIRE, "pedido", "")));
        assert_eq!(
            s.answer(&c, "z", "x", None, true),
            Err(SkillError::DecisionMissing)
        );
    }

    #[test]
    fn s8_version_change_blocks_until_choice_cancel_keeps_state_and_pin_uses_v1_prompt() {
        let mut c = SkillCatalog::load(Memory::default(), str::to_string);
        let v1 = c
            .preview("---\nname: Tom\nversion: 1\n---\nInstrucao V1 exata.", None)
            .expect("v1");
        assert!(c.install(&v1));

        let mut s = SkillState::default();
        assert_eq!(s.guide(&c, "tom", false), Ok(()));
        assert_eq!(s.system(&c, "m").as_deref(), Some("Instrucao V1 exata."));

        // Simula troca de v1 para v2 no catálogo e reabertura offline.
        let v2 = c
            .preview("---\nname: Tom\nversion: 2\n---\nInstrucao V2 nova.", None)
            .expect("v2");
        assert!(c.install(&v2));
        let saved = serde_json::to_string(&s).expect("json");
        let mut reopened: SkillState = serde_json::from_str(&saved).expect("reopen");

        // Nenhuma chamada sai antes da escolha; cancelar não muda o estado.
        assert_eq!(reopened.refusal(&c), Some(SkillError::SkillVersionChanged));
        assert_eq!(reopened.system(&c, "m"), None);

        // Fixar v1 usa exatamente as instruções da v1.
        let mut pinned = reopened.clone();
        assert!(pinned.keep_previous_skill(&c));
        assert!(pinned.skill_pinned);
        assert_eq!(pinned.refusal(&c), None);
        assert_eq!(
            pinned.system(&c, "m").as_deref(),
            Some("Instrucao V1 exata.")
        );

        // Entrevista de outra skill mantém o próprio roteiro.
        let mut other = reopened.clone();
        let questionnaire = c.find(QUESTIONNAIRE).expect("questionário").skill_ref();
        other.interview = Some(Interview::new(questionnaire.clone(), "pedido"));
        assert!(other.use_current_skill(&c));
        assert_eq!(other.skill.as_ref().map(|r| r.id.as_str()), Some("tom"));
        assert_eq!(record(&other).skill, questionnaire);
        assert_eq!(record(&other).script_revision, 0);

        // Usar v2 atualiza a referência e soma 1 em script_revision sem mexer em revision.
        reopened.interview = Some(Interview::new(v1.skill.skill_ref(), "pedido"));
        let rev_before = record(&reopened).revision;
        assert!(reopened.use_current_skill(&c));
        assert!(!reopened.skill_pinned);
        assert_eq!(reopened.skill.as_ref().map(|r| r.version), Some(2));
        assert_eq!(record(&reopened).revision, rev_before);
        assert_eq!(record(&reopened).script_revision, 1);
        assert_eq!(reopened.refusal(&c), None);
        assert!(
            reopened
                .system(&c, "m")
                .is_some_and(|p| p.contains("Instrucao V2 nova."))
        );

        // Sessão legada sem digest abre, pede confirmação e segue com a atual após confirmar.
        let legacy_json = r#"{"skill":{"id":"questionario","version":1},"interview":{"schema":1,"skill":{"id":"questionario","version":1},"status":"active","goal":"pedido","decisions":[]}}"#;
        let mut legacy: SkillState = serde_json::from_str(legacy_json).expect("legacy");
        assert_eq!(legacy.refusal(&c), Some(SkillError::SkillVersionChanged));
        assert!(legacy.use_current_skill(&c));
        assert_eq!(legacy.refusal(&c), None);
        assert_eq!(legacy.skill.as_ref().map(|r| r.version), Some(2));
        assert_eq!(record(&legacy).script_revision, 1);
    }

    #[test]
    fn s12_skip_keeps_open_item_in_export_and_new_round_resumes_after_limit() {
        use crate::skills::export::InterviewExportLabels;

        let c = catalog();
        let mut s = SkillState::default();
        assert!(is_ask(s.start(
            &c,
            QUESTIONNAIRE,
            "Compartilhar resumo",
            ""
        )));
        s.apply_reply(
            &c,
            "m1",
            r#"{"gaps":[{"id":"retencao","question":"Por quanto tempo guardar?","impact":2}],"next":{"id":"acesso","question":"Quem acessa?","impact":3,"options":[{"title":"Somente eu"}]},"done":false}"#,
        );
        assert!(is_ask(s.answer(&c, "acesso", "Somente eu", None, true)));
        s.apply_reply(
            &c,
            "m2",
            r#"{"gaps":[],"next":{"id":"retencao","question":"Por quanto tempo guardar?","impact":2},"resolved":["convite"],"done":false}"#,
        );
        assert!(is_ask(s.skip(&c, "retencao", "Deixar em aberto")));
        s.apply_reply(&c, "m3", r#"{"next":null,"done":true,"summary":"fim"}"#);

        let exported = record(&s).to_markdown(&InterviewExportLabels {
            goal: "Pedido",
            open: "Em aberto",
            review: "antes",
            ..InterviewExportLabels::for_lang(Lang::PtBr)
        });
        assert!(exported.contains("- Por quanto tempo guardar?"));

        // Nova rodada reinicia o ciclo e pede a próxima pergunta.
        assert!(is_ask(s.new_round(&c, "Iniciar nova rodada")));
        assert_eq!(record(&s).cycle.map(|cy| cy.asked), Some(0));
    }

    #[test]
    fn cps11_cps13_cps14_skill_state_flows_mask_secrets_and_never_send_unasked() {
        use crate::skills::catalog::{ASSESS, INVESTIGATE_BUG, QUALITY_REVIEW};
        use crate::skills::interview::{AssessmentVerdict, FindingStatus};

        let c = catalog();

        // CPS11: avaliar-ideia — máscara no motivo, decisão vazia mantém revisão, adiar é LocalOnly.
        let mut s11 = SkillState::default();
        assert!(is_ask(s11.start(&c, ASSESS, "Sincronizar entrevistas", "")));
        s11.apply_reply(
            &c,
            "m1",
            r#"{"done":true,"assessment":{"facts":[],"assumptions":["trocam de aparelho"],"gaps":["sem evidencia"],"experiment":{"action":"medir","abandon":"<20%"},"recommendation":"avancar","verdict":"avancar"}}"#,
        );
        let rev = record(&s11).revision;
        assert_eq!(
            s11.record_assessment_verdict(&c, None, None),
            Ok(Step::LocalOnly)
        );
        assert_eq!(record(&s11).revision, rev);
        assert_eq!(
            s11.record_assessment_verdict(
                &c,
                Some(AssessmentVerdict::Adiar),
                Some("motivo SEGREDO")
            ),
            Ok(Step::LocalOnly)
        );
        assert_eq!(
            record(&s11)
                .assessment
                .as_ref()
                .and_then(|a| a.reason.as_deref()),
            Some("motivo ***")
        );

        // CPS13: revisar-qualidade — corrigir/inaplicável locais, reavaliar envia só escolhidos.
        let mut s13 = SkillState::default();
        assert!(is_ask(s13.start(
            &c,
            QUALITY_REVIEW,
            "Sincronizar rapidamente mesmo offline",
            ""
        )));
        s13.apply_reply(
            &c,
            "m1",
            r#"{"done":true,"findings":[{"id":"prazo","kind":"ausencia","domain":"criterios","why":"Falta prazo","question":"Qual prazo?"},{"id":"reconexao","kind":"ambiguidade","domain":"excecoes","quote":"mesmo offline","why":"Vago","question":"Quando retoma?"}]}"#,
        );
        assert_eq!(
            s13.mark_finding_inapplicable(&c, "reconexao", "   "),
            Err(SkillError::EmptyText)
        );
        assert_eq!(
            s13.fix_finding(
                &c,
                "prazo",
                "Sincronizar em 5s após reconectar mesmo offline SEGREDO",
                None
            ),
            Ok(Step::LocalOnly)
        );
        assert!(!record(&s13).goal.contains("SEGREDO"));
        let step = s13.reevaluate_findings(&c, &["reconexao".into()], "Reavaliar");
        assert!(
            matches!(step, Ok(Step::Ask(ref t)) if t.contains("reconexao") && !t.contains("prazo"))
        );
        let sys = s13.system(&c, "m").expect("sys");
        assert!(sys.contains("reconexao") && !sys.contains("[prazo]"));
        s13.apply_reply(&c, "m2", r#"{"done":true,"resolved":["reconexao"]}"#);
        assert_eq!(record(&s13).findings[1].status, FindingStatus::Corrigido);

        // CPS14: investigar-bug — sem reprodução não aprova; recusar encerra local; só depois não prova regressão.
        let mut s14 = SkillState::default();
        assert!(is_ask(s14.start(
            &c,
            INVESTIGATE_BUG,
            "Perda da última resposta após reiniciar",
            ""
        )));
        s14.apply_reply(
            &c,
            "m1",
            r#"{"done":true,"bug":{"diagnosis":{"evidence":[],"hypothesis":"x","certain":true,"collect":["pegar log"]}}}"#,
        );
        assert_eq!(s14.approve_bug_diagnosis(true), Err(SkillError::EmptyText));
        assert!(s14.bug_fix_prompt(Lang::PtBr).is_none());

        assert_eq!(
            s14.update_bug_report(
                &c,
                BugReport {
                    version: Some("1.4.0".into()),
                    environment: Some("Windows SEGREDO".into()),
                    steps: Some("1. Enviar\n2. Reiniciar".into()),
                    expected: Some("Manter resposta".into()),
                    observed: Some("Sumiu resposta".into()),
                    frequency: Some("sempre".into()),
                }
            ),
            Ok(Step::LocalOnly)
        );
        assert!(!serde_json::to_string(&s14).unwrap().contains("SEGREDO"));
        assert_eq!(s14.approve_bug_diagnosis(false), Ok(Step::LocalOnly));
        assert_eq!(record(&s14).status, InterviewStatus::Done);
        assert!(s14.bug_fix_prompt(Lang::PtBr).is_none());

        assert_eq!(s14.approve_bug_diagnosis(true), Ok(Step::LocalOnly));
        assert_eq!(
            s14.record_bug_proof(
                &c,
                None,
                Some(RegressionProof {
                    config: "Win11 SEGREDO".into(),
                    result: "pass".into(),
                })
            ),
            Ok(Step::LocalOnly)
        );
        assert!(!record(&s14).bug.as_ref().unwrap().regression_proven());
        let fix = s14.bug_fix_prompt(Lang::PtBr).expect("prompt");
        assert!(fix.contains("Sem prova de regressão completa"));
        assert!(!fix.contains("SEGREDO"));
    }
}
