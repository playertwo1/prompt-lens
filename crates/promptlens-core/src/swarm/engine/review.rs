//! Pareceres, objeções e invalidação em cascata.

use super::*;

impl Session {
    /// Registra o parecer contido em `response` sobre `target`. A mesma resposta não é registrada duas vezes.
    pub(super) async fn record_verdict(
        &self,
        reviewer: &SwarmTaskSpec,
        target: &SwarmArtifact,
        response: &SwarmArtifact,
    ) -> Option<SwarmReview> {
        let review_id = response.key();
        if let Some(known) = self.run()?.reviews.iter().find(|r| r.id == review_id) {
            return Some(known.clone());
        }
        let parsed = parse_verdict(&response.content);
        let version = parsed.declared_artifact_version.unwrap_or(target.version);
        let stale = version != target.version;
        // Revisor que só pergunta também deixa pendência visível para quem corrige.
        let messages = if parsed.objections.is_empty() && reviewer.role != SwarmRole::Arbiter {
            parsed.question.iter().cloned().collect()
        } else {
            parsed.objections
        };
        let mut notes = messages.clone();
        if stale {
            notes.insert(
                0,
                format!(
                    "Parecer desatualizado: avaliou versão {version} em vez de {}.",
                    target.version
                ),
            );
        }
        let objections: Vec<SwarmObjection> = notes
            .into_iter()
            .map(|message| SwarmObjection {
                id: self.new_id(),
                task_id: reviewer.id.clone(),
                reviewer_role: reviewer.role,
                target_artifact_id: target.id.clone(),
                target_artifact_version: version,
                message,
                resolved: false,
                invalidated: stale,
            })
            .collect();
        let review = SwarmReview {
            id: review_id,
            task_id: reviewer.id.clone(),
            reviewer_role: reviewer.role,
            account: reviewer.account.clone(),
            model_id: reviewer.model_id.clone(),
            target_artifact_id: target.id.clone(),
            target_artifact_version: version,
            verdict: parsed.verdict,
            objections: messages,
            question: parsed.question,
            minority: parsed.minority,
            raw_text: response.content.clone(),
            created_at: self.inner.now(),
            invalidated: stale,
        };
        self.change_and_save(|run| {
            run.reviews.push(review.clone());
            run.objections.extend(objections);
        })
        .await?;
        Some(review)
    }

    pub(super) async fn resolve_objections(&self, artifact_id: &str) {
        self.change_and_save(|run| {
            for o in &mut run.objections {
                if o.target_artifact_id == artifact_id && !o.invalidated {
                    o.resolved = true;
                }
            }
        })
        .await;
    }

    /// Resposta idêntica à anterior não é progresso: as objeções passam para a versão nova.
    pub(super) async fn keep_objections_open(
        &self,
        artifact: &SwarmArtifact,
        open: Vec<SwarmObjection>,
    ) {
        let mut carried = open;
        if carried.is_empty() {
            carried.push(SwarmObjection {
                id: String::new(),
                task_id: artifact.task_id.clone(),
                reviewer_role: SwarmRole::Challenger,
                target_artifact_id: String::new(),
                target_artifact_version: 0,
                message: "Sem progresso: resposta idêntica à iteração anterior.".into(),
                resolved: false,
                invalidated: false,
            });
        }
        for o in &mut carried {
            o.id = self.new_id();
            o.target_artifact_id.clone_from(&artifact.id);
            o.target_artifact_version = artifact.version;
        }
        self.change_and_save(|run| run.objections.extend(carried))
            .await;
    }
}

/// Invalida pareceres, objeções e artefatos derivados de versões anteriores a `version`.
pub(super) fn invalidate_dependents(run: &mut SwarmRun, artifact_id: &str, version: i32) {
    let mut stale: HashSet<ArtifactRef> = HashSet::new();
    let is_stale = |stale: &HashSet<ArtifactRef>, r: &ArtifactRef| {
        (r.artifact_id == artifact_id && r.version < version) || stale.contains(r)
    };
    loop {
        let before = stale.len();
        for artifact in run.artifacts.iter_mut().filter(|a| !a.invalidated) {
            let current = artifact.id == artifact_id && artifact.version == version;
            if !current && artifact.input_refs.iter().any(|r| is_stale(&stale, r)) {
                artifact.invalidated = true;
                stale.insert(artifact.reference());
            }
        }
        if stale.len() == before {
            break;
        }
    }
    let target = |id: &str, version: i32| ArtifactRef {
        artifact_id: id.into(),
        version,
    };
    for r in &mut run.reviews {
        r.invalidated |= is_stale(
            &stale,
            &target(&r.target_artifact_id, r.target_artifact_version),
        );
    }
    for o in &mut run.objections {
        o.invalidated |= is_stale(
            &stale,
            &target(&o.target_artifact_id, o.target_artifact_version),
        );
    }
}
