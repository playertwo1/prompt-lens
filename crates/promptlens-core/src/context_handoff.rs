//! S21 — Retomada independente de sessão.
//!
//! Monta um pacote mínimo de retomada (objetivo, ponto de parada, limites, decisões, revisão,
//! caminhos, provas, pendências, bloqueios e próxima ação autorizada), redige dados sensíveis
//! antes da exportação, reconferindo caminhos e revisão na leitura para invalidar conclusões
//! cuja prova foi removida ou cuja revisão mudou, e garante estado de despacho seguro alinhado a
//! S9 (nunca repetir envio incerto ou já despachado).

use crate::context::secrets::redact_secrets_detailed;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// Estado de despacho seguro alinhado a S9.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum DispatchState {
    /// Ainda não foi enviado.
    NotSent,
    /// Despacho confirmado.
    Dispatched { dispatch_id: String },
    /// Envio interrompido/incerto: proibido repetir automaticamente.
    Uncertain { dispatch_id: String, reason: String },
    /// Falha explícita antes da entrega (sem envio incerto).
    Failed { reason: String },
}

/// Prova referenciada pelo pacote de retomada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffProof {
    pub id: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub revision: String,
}

/// Conclusão registrada no pacote e vinculada a uma revisão e a provas específicas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffConclusion {
    pub id: String,
    pub statement: String,
    #[serde(default)]
    pub proof_ids: Vec<String>,
    pub revision: String,
}

/// Rascunho de entrada para gerar o pacote mínimo de retomada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffPackageDraft {
    pub package_id: String,
    pub objective: String,
    pub stop_point: String,
    #[serde(default)]
    pub limits: Vec<String>,
    #[serde(default)]
    pub decisions: Vec<String>,
    pub revision: String,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub proofs: Vec<HandoffProof>,
    #[serde(default)]
    pub conclusions: Vec<HandoffConclusion>,
    #[serde(default)]
    pub pending_items: Vec<String>,
    #[serde(default)]
    pub blockers: Vec<String>,
    pub next_authorized_action: String,
    pub dispatch_state: DispatchState,
}

/// Pacote mínimo sanitizado pronto para transferência sem histórico de conversa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffPackage {
    pub package_id: String,
    pub objective: String,
    pub stop_point: String,
    pub limits: Vec<String>,
    pub decisions: Vec<String>,
    pub revision: String,
    pub paths: Vec<String>,
    pub proofs: Vec<HandoffProof>,
    pub conclusions: Vec<HandoffConclusion>,
    pub pending_items: Vec<String>,
    pub blockers: Vec<String>,
    pub next_authorized_action: String,
    pub dispatch_state: DispatchState,
    /// Quantidade total de segredos mascarados antes da exportação.
    pub redacted_count: usize,
    /// Rótulos das categorias omitidas/mascaradas (sem nunca incluir o valor bruto).
    pub omitted_sensitive_labels: Vec<String>,
}

/// Erros ao montar o pacote mínimo de retomada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandoffPackageError {
    MissingRequiredField(&'static str),
}

/// Fotografia do ambiente real usada na leitura para reconferir revisão, caminhos e provas.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationSnapshot {
    pub current_revision: String,
    pub existing_paths: HashSet<String>,
    pub available_proof_ids: HashSet<String>,
}

/// Alerta emitido quando um dado do pacote diverge do ambiente atual e precisa ser verificado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum VerificationAlert {
    RevisionChanged { expected: String, actual: String },
    MissingPath { path: String },
    MissingProof { proof_id: String },
    UncertainDispatchPresent { dispatch_id: String, reason: String },
}

/// Situação de cada conclusão após reconferência de revisão e provas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ConclusionValidity {
    Valid,
    Invalidated { reasons: Vec<String> },
}

/// Conclusão avaliada na sessão limpa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedConclusion {
    pub id: String,
    pub statement: String,
    pub validity: ConclusionValidity,
}

/// Estado reconstituído por uma sessão limpa a partir exclusivamente do pacote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumedSession {
    pub objective: String,
    pub stop_point: String,
    pub limits: Vec<String>,
    pub decisions: Vec<String>,
    pub pending_items: Vec<String>,
    pub blockers: Vec<String>,
    pub next_authorized_action: String,
    pub dispatch_state: DispatchState,
    pub verified_conclusions: Vec<VerifiedConclusion>,
    pub items_to_verify: Vec<VerificationAlert>,
}

/// Resultado de uma tentativa de despacho seguro (S9 + S21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchAttemptOutcome {
    Dispatched { dispatch_id: String },
    BlockedAlreadyDispatched { dispatch_id: String },
    BlockedUncertain { dispatch_id: String, reason: String },
    RecordedUncertain { dispatch_id: String, reason: String },
}

/// Resultado de transporte devolvido pela função de envio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportOutcome {
    Confirmed,
    /// Erro ambíguo (timeout, queda de conexão após escrita) onde o servidor pode ter recebido.
    Uncertain(String),
}

/// Monta o pacote mínimo de retomada validando campos obrigatórios e redigindo dados sensíveis.
pub fn build_handoff_package(
    draft: &HandoffPackageDraft,
) -> Result<HandoffPackage, HandoffPackageError> {
    if draft.objective.trim().is_empty() {
        return Err(HandoffPackageError::MissingRequiredField("objective"));
    }
    if draft.stop_point.trim().is_empty() {
        return Err(HandoffPackageError::MissingRequiredField("stop_point"));
    }
    if draft.next_authorized_action.trim().is_empty() {
        return Err(HandoffPackageError::MissingRequiredField(
            "next_authorized_action",
        ));
    }

    let mut redacted_count = 0usize;
    let mut labels = Vec::new();

    let mut sanitize = |input: &str| -> String {
        let report = redact_secrets_detailed(input);
        redacted_count += report.count;
        for entry in report.entries {
            if !labels.contains(&entry.label) {
                labels.push(entry.label);
            }
        }
        report.text
    };

    let objective = sanitize(draft.objective.trim());
    let stop_point = sanitize(draft.stop_point.trim());
    let limits = draft.limits.iter().map(|s| sanitize(s.trim())).collect();
    let decisions = draft.decisions.iter().map(|s| sanitize(s.trim())).collect();
    let pending_items = draft
        .pending_items
        .iter()
        .map(|s| sanitize(s.trim()))
        .collect();
    let blockers = draft.blockers.iter().map(|s| sanitize(s.trim())).collect();
    let next_authorized_action = sanitize(draft.next_authorized_action.trim());

    let proofs = draft
        .proofs
        .iter()
        .map(|p| HandoffProof {
            id: p.id.clone(),
            description: sanitize(p.description.trim()),
            path: p.path.clone(),
            revision: p.revision.clone(),
        })
        .collect();

    let conclusions = draft
        .conclusions
        .iter()
        .map(|c| HandoffConclusion {
            id: c.id.clone(),
            statement: sanitize(c.statement.trim()),
            proof_ids: c.proof_ids.clone(),
            revision: c.revision.clone(),
        })
        .collect();

    let dispatch_state = match &draft.dispatch_state {
        DispatchState::Uncertain {
            dispatch_id,
            reason,
        } => DispatchState::Uncertain {
            dispatch_id: dispatch_id.clone(),
            reason: sanitize(reason),
        },
        DispatchState::Failed { reason } => DispatchState::Failed {
            reason: sanitize(reason),
        },
        other => other.clone(),
    };

    Ok(HandoffPackage {
        package_id: draft.package_id.clone(),
        objective,
        stop_point,
        limits,
        decisions,
        revision: draft.revision.clone(),
        paths: draft.paths.clone(),
        proofs,
        conclusions,
        pending_items,
        blockers,
        next_authorized_action,
        dispatch_state,
        redacted_count,
        omitted_sensitive_labels: labels,
    })
}

/// Reconstrói o estado numa sessão limpa lendo apenas `package` e reconferindo revisão,
/// caminhos e provas contra `snapshot`.
#[must_use]
pub fn resume_from_package(
    package: &HandoffPackage,
    snapshot: &VerificationSnapshot,
) -> ResumedSession {
    let mut items_to_verify = Vec::new();

    let revision_matches = package.revision == snapshot.current_revision;
    if !revision_matches {
        items_to_verify.push(VerificationAlert::RevisionChanged {
            expected: package.revision.clone(),
            actual: snapshot.current_revision.clone(),
        });
    }

    for path in &package.paths {
        if !snapshot.existing_paths.contains(path) {
            items_to_verify.push(VerificationAlert::MissingPath { path: path.clone() });
        }
    }

    let proof_map: BTreeMap<&str, &HandoffProof> =
        package.proofs.iter().map(|p| (p.id.as_str(), p)).collect();

    for proof in &package.proofs {
        let proof_missing = !snapshot.available_proof_ids.contains(&proof.id);
        let proof_path_missing = proof
            .path
            .as_ref()
            .is_some_and(|p| !snapshot.existing_paths.contains(p));
        if proof_missing || proof_path_missing {
            items_to_verify.push(VerificationAlert::MissingProof {
                proof_id: proof.id.clone(),
            });
        }
    }

    if let DispatchState::Uncertain {
        dispatch_id,
        reason,
    } = &package.dispatch_state
    {
        items_to_verify.push(VerificationAlert::UncertainDispatchPresent {
            dispatch_id: dispatch_id.clone(),
            reason: reason.clone(),
        });
    }

    let verified_conclusions = package
        .conclusions
        .iter()
        .map(|c| {
            let mut reasons = Vec::new();
            if c.revision != snapshot.current_revision {
                reasons.push(format!(
                    "revisão alterada: conclusão ligada a '{}', ambiente atual em '{}'",
                    c.revision, snapshot.current_revision
                ));
            }
            for proof_id in &c.proof_ids {
                if !snapshot.available_proof_ids.contains(proof_id) {
                    reasons.push(format!("prova '{proof_id}' removida ou indisponível"));
                } else if let Some(proof) = proof_map.get(proof_id.as_str()) {
                    if proof.revision != snapshot.current_revision {
                        reasons.push(format!(
                            "prova '{proof_id}' é da revisão '{}' (atual: '{}')",
                            proof.revision, snapshot.current_revision
                        ));
                    }
                    if let Some(path) = &proof.path
                        && !snapshot.existing_paths.contains(path)
                    {
                        reasons.push(format!("caminho da prova '{path}' ausente"));
                    }
                }
            }

            let validity = if reasons.is_empty() {
                ConclusionValidity::Valid
            } else {
                ConclusionValidity::Invalidated { reasons }
            };
            VerifiedConclusion {
                id: c.id.clone(),
                statement: c.statement.clone(),
                validity,
            }
        })
        .collect();

    ResumedSession {
        objective: package.objective.clone(),
        stop_point: package.stop_point.clone(),
        limits: package.limits.clone(),
        decisions: package.decisions.clone(),
        pending_items: package.pending_items.clone(),
        blockers: package.blockers.clone(),
        next_authorized_action: package.next_authorized_action.clone(),
        dispatch_state: package.dispatch_state.clone(),
        verified_conclusions,
        items_to_verify,
    }
}

/// Coordenador de despacho seguro alinhado a S9: impede repetição de envio incerto ou já enviado.
#[derive(Debug, Clone, Default)]
pub struct SafeDispatchGuard {
    states: BTreeMap<String, DispatchState>,
}

impl SafeDispatchGuard {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Semeia o estado conhecido a partir de um pacote retomado.
    pub fn register_from_package(&mut self, package: &HandoffPackage) {
        match &package.dispatch_state {
            DispatchState::Dispatched { dispatch_id }
            | DispatchState::Uncertain { dispatch_id, .. } => {
                self.states
                    .insert(dispatch_id.clone(), package.dispatch_state.clone());
            }
            DispatchState::NotSent | DispatchState::Failed { .. } => {}
        }
    }

    /// Tenta executar o despacho `dispatch_id` no máximo uma vez.
    ///
    /// Se o despacho já foi confirmado ou ficou `Uncertain`, bloqueia imediatamente sem chamar
    /// `send_fn`. Se `send_fn` devolver `TransportOutcome::Uncertain`, grava `Uncertain` para
    /// bloquear qualquer reenvio posterior.
    pub fn dispatch_once<F>(&mut self, dispatch_id: &str, mut send_fn: F) -> DispatchAttemptOutcome
    where
        F: FnMut() -> TransportOutcome,
    {
        if let Some(existing) = self.states.get(dispatch_id) {
            match existing {
                DispatchState::Dispatched { dispatch_id } => {
                    return DispatchAttemptOutcome::BlockedAlreadyDispatched {
                        dispatch_id: dispatch_id.clone(),
                    };
                }
                DispatchState::Uncertain {
                    dispatch_id,
                    reason,
                } => {
                    return DispatchAttemptOutcome::BlockedUncertain {
                        dispatch_id: dispatch_id.clone(),
                        reason: reason.clone(),
                    };
                }
                DispatchState::NotSent | DispatchState::Failed { .. } => {}
            }
        }

        match send_fn() {
            TransportOutcome::Confirmed => {
                self.states.insert(
                    dispatch_id.to_string(),
                    DispatchState::Dispatched {
                        dispatch_id: dispatch_id.to_string(),
                    },
                );
                DispatchAttemptOutcome::Dispatched {
                    dispatch_id: dispatch_id.to_string(),
                }
            }
            TransportOutcome::Uncertain(reason) => {
                self.states.insert(
                    dispatch_id.to_string(),
                    DispatchState::Uncertain {
                        dispatch_id: dispatch_id.to_string(),
                        reason: reason.clone(),
                    },
                );
                DispatchAttemptOutcome::RecordedUncertain {
                    dispatch_id: dispatch_id.to_string(),
                    reason,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_draft() -> HandoffPackageDraft {
        let fake_gh_token = concat!("ghp_", "1234567890abcdef1234567890abcdef1234");
        HandoffPackageDraft {
            package_id: "pkg-s21-01".into(),
            objective: "Concluir integração do login sem tocar em cobrança".into(),
            stop_point: "Validação de token concluída; falta teste de expiração".into(),
            limits: vec!["Não alterar módulo de pagamento".into()],
            decisions: vec![format!(
                "Usar sessão curta; nunca expor token {fake_gh_token}"
            )],
            revision: "abc1234".into(),
            paths: vec![
                "src/auth/login.rs".into(),
                "tests/auth_login_test.rs".into(),
            ],
            proofs: vec![
                HandoffProof {
                    id: "proof-login-unit".into(),
                    description: "Teste unitário de login verde".into(),
                    path: Some("tests/auth_login_test.rs".into()),
                    revision: "abc1234".into(),
                },
                HandoffProof {
                    id: "proof-token-check".into(),
                    description: "Verificação de assinatura JWT".into(),
                    path: Some("src/auth/login.rs".into()),
                    revision: "abc1234".into(),
                },
            ],
            conclusions: vec![
                HandoffConclusion {
                    id: "conc-login-ok".into(),
                    statement: "Login básico validado com prova unitária".into(),
                    proof_ids: vec!["proof-login-unit".into()],
                    revision: "abc1234".into(),
                },
                HandoffConclusion {
                    id: "conc-jwt-ok".into(),
                    statement: "Assinatura JWT conferida".into(),
                    proof_ids: vec!["proof-token-check".into()],
                    revision: "abc1234".into(),
                },
            ],
            pending_items: vec!["Adicionar teste de expiração de sessão".into()],
            blockers: vec![],
            next_authorized_action: "Criar teste de expiração em tests/auth_login_test.rs".into(),
            dispatch_state: DispatchState::NotSent,
        }
    }

    #[test]
    fn cps21_clean_session_resumes_state_and_redacts_sensitive_data() {
        let draft = sample_draft();
        let pkg = build_handoff_package(&draft).expect("valid package");

        // Segredo foi redigido antes da exportação.
        assert!(pkg.redacted_count >= 1);
        assert!(!pkg.omitted_sensitive_labels.is_empty());
        let json = serde_json::to_string(&pkg).unwrap();
        assert!(!json.contains("1234567890abcdef1234567890abcdef1234"));

        // Sessão limpa recebe apenas o pacote serializado/desserializado.
        let transferred: HandoffPackage = serde_json::from_str(&json).unwrap();
        let snapshot = VerificationSnapshot {
            current_revision: "abc1234".into(),
            existing_paths: HashSet::from([
                "src/auth/login.rs".to_string(),
                "tests/auth_login_test.rs".to_string(),
            ]),
            available_proof_ids: HashSet::from([
                "proof-login-unit".to_string(),
                "proof-token-check".to_string(),
            ]),
        };

        let resumed = resume_from_package(&transferred, &snapshot);
        assert_eq!(resumed.objective, draft.objective);
        assert_eq!(resumed.stop_point, draft.stop_point);
        assert_eq!(resumed.decisions.len(), 1);
        assert_eq!(resumed.pending_items, draft.pending_items);
        assert_eq!(resumed.next_authorized_action, draft.next_authorized_action);
        assert!(resumed.items_to_verify.is_empty());
        assert!(
            resumed
                .verified_conclusions
                .iter()
                .all(|c| c.validity == ConclusionValidity::Valid)
        );
    }

    #[test]
    fn cps21_revision_change_and_removed_proof_invalidate_corresponding_conclusions() {
        let pkg = build_handoff_package(&sample_draft()).unwrap();

        // Altera revisão e remove a prova `proof-login-unit`.
        let drifted = VerificationSnapshot {
            current_revision: "def9999".into(),
            existing_paths: HashSet::from(["src/auth/login.rs".to_string()]),
            available_proof_ids: HashSet::from(["proof-token-check".to_string()]),
        };

        let resumed = resume_from_package(&pkg, &drifted);
        assert!(resumed.items_to_verify.iter().any(|a| matches!(
            a,
            VerificationAlert::RevisionChanged { expected, actual }
                if expected == "abc1234" && actual == "def9999"
        )));
        assert!(resumed.items_to_verify.iter().any(|a| matches!(
            a,
            VerificationAlert::MissingProof { proof_id } if proof_id == "proof-login-unit"
        )));

        let conc_login = resumed
            .verified_conclusions
            .iter()
            .find(|c| c.id == "conc-login-ok")
            .unwrap();
        match &conc_login.validity {
            ConclusionValidity::Invalidated { reasons } => {
                assert!(reasons.iter().any(|r| r.contains("revisão alterada")));
                assert!(reasons.iter().any(|r| r.contains("proof-login-unit")));
            }
            ConclusionValidity::Valid => panic!("expected conclusion to be invalidated"),
        }
    }

    #[test]
    fn cps21_no_duplicate_dispatch_on_uncertain_or_confirmed_send() {
        let mut draft = sample_draft();
        draft.dispatch_state = DispatchState::Uncertain {
            dispatch_id: "disp-42".into(),
            reason: "timeout após escrita no socket".into(),
        };
        let pkg = build_handoff_package(&draft).unwrap();

        let mut guard = SafeDispatchGuard::new();
        guard.register_from_package(&pkg);

        // Tentativa de repetir envio incerto é bloqueada com 0 chamadas ao transporte.
        let mut transport_calls = 0usize;
        let outcome = guard.dispatch_once("disp-42", || {
            transport_calls += 1;
            TransportOutcome::Confirmed
        });
        assert!(matches!(
            outcome,
            DispatchAttemptOutcome::BlockedUncertain { .. }
        ));
        assert_eq!(transport_calls, 0);

        // Novo despacho que fica incerto na 1ª chamada nunca dispara uma 2ª vez.
        let mut uncertain_calls = 0usize;
        let first = guard.dispatch_once("disp-43", || {
            uncertain_calls += 1;
            TransportOutcome::Uncertain("conexão caiu".into())
        });
        assert!(matches!(
            first,
            DispatchAttemptOutcome::RecordedUncertain { .. }
        ));
        let second = guard.dispatch_once("disp-43", || {
            uncertain_calls += 1;
            TransportOutcome::Confirmed
        });
        assert!(matches!(
            second,
            DispatchAttemptOutcome::BlockedUncertain { .. }
        ));
        assert_eq!(uncertain_calls, 1);

        // Despacho confirmado também nunca duplica.
        let mut confirmed_calls = 0usize;
        let ok_first = guard.dispatch_once("disp-44", || {
            confirmed_calls += 1;
            TransportOutcome::Confirmed
        });
        assert!(matches!(
            ok_first,
            DispatchAttemptOutcome::Dispatched { .. }
        ));
        let ok_second = guard.dispatch_once("disp-44", || {
            confirmed_calls += 1;
            TransportOutcome::Confirmed
        });
        assert!(matches!(
            ok_second,
            DispatchAttemptOutcome::BlockedAlreadyDispatched { .. }
        ));
        assert_eq!(confirmed_calls, 1);
    }
}
