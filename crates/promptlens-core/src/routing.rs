//! Roteamento de contas/provedores com filtro de capacidades, custo e privacidade,
//! prévia mascarada de fallback e suspensão em efeito incerto (W2.3).

use std::collections::HashSet;

use crate::context::secrets::redact_secrets_counted;

/// Candidato de rota (conta + provedor + modelo) elegível para envio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteCandidate {
    /// Identificador único da conta.
    pub account_id: String,
    /// Nome do provedor (ex.: `"openai"`, `"anthropic"`).
    pub provider: String,
    /// Identificador do modelo.
    pub model: String,
    /// Indica se o candidato aceita entradas com imagem.
    pub supports_images: bool,
    /// Indica se o candidato suporta chamada de ferramentas.
    pub supports_tools: bool,
    /// Faixa máxima de custo permitida/associada ao candidato.
    pub max_cost_tier: u8,
    /// Indica se o candidato pode processar dados privados.
    pub allows_private_data: bool,
    /// Indica se o candidato está disponível no momento.
    pub available: bool,
}

/// Requisitos mínimos exigidos pela requisição atual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteRequirements {
    /// Requisição contém imagens.
    pub needs_images: bool,
    /// Requisição exige suporte a ferramentas.
    pub needs_tools: bool,
    /// Faixa máxima de custo aceita pelo usuário.
    pub max_cost_tier: u8,
    /// Conteúdo contém dados privados.
    pub is_private: bool,
}

/// Prévia mascarada exibida ao usuário antes de autorizar fallback entre contas/provedores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackPreview {
    /// Conta de destino sugerida para o fallback.
    pub destination_account: String,
    /// Provedor de destino sugerido para o fallback.
    pub destination_provider: String,
    /// Payload com segredos mascarados.
    pub masked_payload: String,
    /// Quantidade de segredos mascarados na prévia.
    pub redacted_count: usize,
    /// Hash determinístico do conteúdo original para invalidar aceite se o texto mudar.
    pub content_hash: u64,
}

/// Decisão do usuário diante de uma [`FallbackPreview`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackDecision {
    /// Usuário recusou o fallback (nenhuma transmissão alternativa deve ocorrer).
    Decline,
    /// Usuário aceitou o fallback para o `content_hash` exibido na prévia.
    Accept {
        /// Hash do conteúdo aprovado na prévia.
        approved_hash: u64,
    },
}

/// Motivo de suspensão de uma rota após falha com efeito colateral incerto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteSuspended {
    /// Timeout após envio iniciado, sem confirmação se o provedor processou a requisição.
    UncertainOutcome {
        /// Conta suspensa.
        account_id: String,
        /// Provedor suspenso.
        provider: String,
        /// Descrição do timeout/efeito incerto.
        reason: String,
    },
}

/// Resultado de uma tentativa de envio ao provedor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    /// Envio concluído com sucesso.
    Delivered(String),
    /// Timeout após efeito incerto; não deve haver repetição automática.
    TimeoutUncertain(String),
}

/// Resultado final da coordenação de rota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDispatchResult {
    /// Conta utilizada no envio.
    pub account_id: String,
    /// Provedor utilizado no envio.
    pub provider: String,
    /// Resposta entregue pelo provedor.
    pub response: String,
    /// Indica se o envio ocorreu via fallback.
    pub used_fallback: bool,
}

/// Erros produzidos pelo [`FallbackCoordinator`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutingError {
    /// Nenhum candidato atende aos requisitos de capacidade, custo, privacidade e disponibilidade.
    NoEligibleCandidate,
    /// Destino primário indisponível antes do envio; prévia mascarada preparada para decisão.
    PrimaryUnavailable {
        /// Prévia mascarada para confirmação do usuário.
        preview: FallbackPreview,
    },
    /// Usuário recusou o fallback.
    UserDeclined,
    /// Conteúdo mudou entre a geração da prévia e o aceite do usuário.
    ContentChanged {
        /// Hash esperado para o conteúdo atual.
        expected_hash: u64,
        /// Hash aprovado anteriormente pelo usuário.
        approved_hash: u64,
    },
    /// Rota suspensa por efeito incerto; repetição automática bloqueada.
    Suspended(RouteSuspended),
}

/// Coordenador de roteamento, prévia mascarada de fallback e suspensão por efeito incerto.
#[derive(Debug, Default)]
pub struct FallbackCoordinator {
    suspended_accounts: HashSet<String>,
}

impl FallbackCoordinator {
    /// Cria um novo coordenador sem rotas suspensas.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Retorna `true` se a conta estiver suspensa por efeito incerto.
    #[must_use]
    pub fn is_suspended(&self, account_id: &str) -> bool {
        self.suspended_accounts.contains(account_id)
    }

    /// Libera manualmente uma conta suspensa após verificação externa.
    pub fn clear_suspension(&mut self, account_id: &str) {
        self.suspended_accounts.remove(account_id);
    }

    /// Verifica se um candidato atende aos requisitos e não está suspenso.
    #[must_use]
    pub fn is_eligible(&self, candidate: &RouteCandidate, req: &RouteRequirements) -> bool {
        if !candidate.available || self.is_suspended(&candidate.account_id) {
            return false;
        }
        if req.needs_images && !candidate.supports_images {
            return false;
        }
        if req.needs_tools && !candidate.supports_tools {
            return false;
        }
        if candidate.max_cost_tier > req.max_cost_tier {
            return false;
        }
        if req.is_private && !candidate.allows_private_data {
            return false;
        }
        true
    }

    /// Filtra candidatos elegíveis por capacidades, custo, privacidade, disponibilidade e suspensão.
    #[must_use]
    pub fn filter_candidates<'a>(
        &self,
        candidates: &'a [RouteCandidate],
        req: &RouteRequirements,
    ) -> Vec<&'a RouteCandidate> {
        candidates
            .iter()
            .filter(|candidate| self.is_eligible(candidate, req))
            .collect()
    }

    /// Gera uma [`FallbackPreview`] mascarando segredos e calculando o hash do conteúdo.
    #[must_use]
    pub fn prepare_fallback_preview(
        &self,
        destination: &RouteCandidate,
        payload: &str,
    ) -> FallbackPreview {
        let (masked_payload, redacted_count) = redact_secrets_counted(payload);
        FallbackPreview {
            destination_account: destination.account_id.clone(),
            destination_provider: destination.provider.clone(),
            masked_payload,
            redacted_count,
            content_hash: fnv1a_64(payload.as_bytes()),
        }
    }

    /// Despacha o `payload` para o destino primário ou, se indisponível antes do envio,
    /// coordena o fallback com prévia mascarada e validação de aceite.
    ///
    /// - Se `primary` estiver indisponível antes do envio e `decision` for `None`, retorna
    ///   [`RoutingError::PrimaryUnavailable`] com a prévia mascarada e zero transmissões.
    /// - Se `decision` for `Some(FallbackDecision::Decline)`, retorna [`RoutingError::UserDeclined`]
    ///   com zero transmissões alternativas.
    /// - Se `decision` for `Some(FallbackDecision::Accept { approved_hash })`, valida o hash do
    ///   conteúdo; se divergir, retorna [`RoutingError::ContentChanged`] sem transmitir. Caso
    ///   contrário, envia exatamente uma vez o `masked_payload`.
    /// - Se o envio retornar [`SendOutcome::TimeoutUncertain`], suspende a conta e retorna
    ///   [`RoutingError::Suspended`] sem repetir automaticamente.
    pub fn dispatch<F>(
        &mut self,
        primary: &RouteCandidate,
        fallbacks: &[RouteCandidate],
        req: &RouteRequirements,
        payload: &str,
        decision: Option<FallbackDecision>,
        mut send: F,
    ) -> Result<RouteDispatchResult, RoutingError>
    where
        F: FnMut(&RouteCandidate, &str) -> SendOutcome,
    {
        if self.is_suspended(&primary.account_id) {
            return Err(RoutingError::Suspended(RouteSuspended::UncertainOutcome {
                account_id: primary.account_id.clone(),
                provider: primary.provider.clone(),
                reason: "conta já suspensa por efeito incerto anterior".to_string(),
            }));
        }

        if self.is_eligible(primary, req) {
            return self.execute_send(primary, payload, false, &mut send);
        }

        let fallback = self
            .filter_candidates(fallbacks, req)
            .into_iter()
            .next()
            .ok_or(RoutingError::NoEligibleCandidate)?;

        let preview = self.prepare_fallback_preview(fallback, payload);

        match decision {
            None => Err(RoutingError::PrimaryUnavailable { preview }),
            Some(FallbackDecision::Decline) => Err(RoutingError::UserDeclined),
            Some(FallbackDecision::Accept { approved_hash }) => {
                if approved_hash != preview.content_hash {
                    return Err(RoutingError::ContentChanged {
                        expected_hash: preview.content_hash,
                        approved_hash,
                    });
                }
                self.execute_send(fallback, &preview.masked_payload, true, &mut send)
            }
        }
    }

    fn execute_send<F>(
        &mut self,
        target: &RouteCandidate,
        wire_payload: &str,
        used_fallback: bool,
        send: &mut F,
    ) -> Result<RouteDispatchResult, RoutingError>
    where
        F: FnMut(&RouteCandidate, &str) -> SendOutcome,
    {
        match send(target, wire_payload) {
            SendOutcome::Delivered(response) => Ok(RouteDispatchResult {
                account_id: target.account_id.clone(),
                provider: target.provider.clone(),
                response,
                used_fallback,
            }),
            SendOutcome::TimeoutUncertain(reason) => {
                self.suspended_accounts.insert(target.account_id.clone());
                Err(RoutingError::Suspended(RouteSuspended::UncertainOutcome {
                    account_id: target.account_id.clone(),
                    provider: target.provider.clone(),
                    reason,
                }))
            }
        }
    }
}

/// Hash FNV-1a de 64 bits determinístico para detectar alteração de conteúdo.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: &str, provider: &str) -> RouteCandidate {
        RouteCandidate {
            account_id: id.to_string(),
            provider: provider.to_string(),
            model: "gpt-test".to_string(),
            supports_images: true,
            supports_tools: true,
            max_cost_tier: 2,
            allows_private_data: true,
            available: true,
        }
    }

    fn default_req() -> RouteRequirements {
        RouteRequirements {
            needs_images: false,
            needs_tools: false,
            max_cost_tier: 3,
            is_private: false,
        }
    }

    #[test]
    fn filters_by_capabilities_cost_and_privacy() {
        let coordinator = FallbackCoordinator::new();
        let mut no_images = candidate("no-img", "p1");
        no_images.supports_images = false;

        let mut expensive = candidate("expensive", "p2");
        expensive.max_cost_tier = 5;

        let mut non_private = candidate("public-only", "p3");
        non_private.allows_private_data = false;

        let valid = candidate("valid", "p4");

        let req = RouteRequirements {
            needs_images: true,
            needs_tools: true,
            max_cost_tier: 3,
            is_private: true,
        };

        let all = [no_images, expensive, non_private, valid];
        let filtered = coordinator.filter_candidates(&all, &req);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].account_id, "valid");
    }

    #[test]
    fn primary_unavailable_before_send_prepares_masked_preview_without_sending() {
        let mut coordinator = FallbackCoordinator::new();
        let mut primary = candidate("primary-acc", "openai");
        primary.available = false;
        let fallback = candidate("backup-acc", "anthropic");

        let payload = "Use key sk-1234567890abcdefghijklmnop and token ghp_1234567890abcdefghij";
        let mut send_calls = 0usize;

        let res = coordinator.dispatch(
            &primary,
            &[fallback],
            &default_req(),
            payload,
            None,
            |_, _| {
                send_calls += 1;
                SendOutcome::Delivered("ok".to_string())
            },
        );

        assert_eq!(send_calls, 0);
        match res {
            Err(RoutingError::PrimaryUnavailable { preview }) => {
                assert_eq!(preview.destination_account, "backup-acc");
                assert_eq!(preview.destination_provider, "anthropic");
                assert!(preview.redacted_count >= 2);
                assert!(
                    !preview
                        .masked_payload
                        .contains("sk-1234567890abcdefghijklmnop")
                );
                assert!(!preview.masked_payload.contains("ghp_1234567890abcdefghij"));
            }
            other => panic!("esperado PrimaryUnavailable, obtido {other:?}"),
        }
    }

    #[test]
    fn decline_keeps_zero_alternative_transmissions() {
        let mut coordinator = FallbackCoordinator::new();
        let mut primary = candidate("primary-acc", "openai");
        primary.available = false;
        let fallback = candidate("backup-acc", "anthropic");

        let mut send_calls = 0usize;
        let res = coordinator.dispatch(
            &primary,
            &[fallback],
            &default_req(),
            "Bearer secret-token-value-12345",
            Some(FallbackDecision::Decline),
            |_, _| {
                send_calls += 1;
                SendOutcome::Delivered("ok".to_string())
            },
        );

        assert_eq!(res, Err(RoutingError::UserDeclined));
        assert_eq!(send_calls, 0);
    }

    #[test]
    fn accept_sends_once_without_secrets() {
        let mut coordinator = FallbackCoordinator::new();
        let mut primary = candidate("primary-acc", "openai");
        primary.available = false;
        let fallback = candidate("backup-acc", "anthropic");

        let payload = "Authorization: Bearer supersecret_token_1234567890";
        let preview = coordinator.prepare_fallback_preview(&fallback, payload);

        let mut sent_payloads = Vec::new();
        let res = coordinator.dispatch(
            &primary,
            &[fallback],
            &default_req(),
            payload,
            Some(FallbackDecision::Accept {
                approved_hash: preview.content_hash,
            }),
            |target, wire_payload| {
                sent_payloads.push((target.account_id.clone(), wire_payload.to_string()));
                SendOutcome::Delivered("accepted".to_string())
            },
        );

        assert_eq!(
            res,
            Ok(RouteDispatchResult {
                account_id: "backup-acc".to_string(),
                provider: "anthropic".to_string(),
                response: "accepted".to_string(),
                used_fallback: true,
            })
        );
        assert_eq!(sent_payloads.len(), 1);
        assert_eq!(sent_payloads[0].0, "backup-acc");
        assert!(!sent_payloads[0].1.contains("supersecret_token_1234567890"));
    }

    #[test]
    fn content_change_invalidates_acceptance() {
        let mut coordinator = FallbackCoordinator::new();
        let mut primary = candidate("primary-acc", "openai");
        primary.available = false;
        let fallback = candidate("backup-acc", "anthropic");

        let original_preview = coordinator.prepare_fallback_preview(&fallback, "payload original");
        let mut send_calls = 0usize;

        let res = coordinator.dispatch(
            &primary,
            &[fallback],
            &default_req(),
            "payload alterado",
            Some(FallbackDecision::Accept {
                approved_hash: original_preview.content_hash,
            }),
            |_, _| {
                send_calls += 1;
                SendOutcome::Delivered("ok".to_string())
            },
        );

        assert_eq!(send_calls, 0);
        assert!(matches!(res, Err(RoutingError::ContentChanged { .. })));
    }

    #[test]
    fn timeout_after_uncertain_outcome_suspends_route_without_auto_retry() {
        let mut coordinator = FallbackCoordinator::new();
        let primary = candidate("primary-acc", "openai");
        let fallback = candidate("backup-acc", "anthropic");

        let mut send_calls = 0usize;
        let first = coordinator.dispatch(
            &primary,
            std::slice::from_ref(&fallback),
            &default_req(),
            "hello",
            None,
            |_, _| {
                send_calls += 1;
                SendOutcome::TimeoutUncertain("gateway timeout after write".to_string())
            },
        );

        assert_eq!(send_calls, 1);
        assert!(matches!(
            first,
            Err(RoutingError::Suspended(
                RouteSuspended::UncertainOutcome { .. }
            ))
        ));
        assert!(coordinator.is_suspended("primary-acc"));

        // Nova tentativa na mesma rota suspensa não deve disparar envio automático.
        let second = coordinator.dispatch(
            &primary,
            &[fallback],
            &default_req(),
            "hello",
            None,
            |_, _| {
                send_calls += 1;
                SendOutcome::Delivered("should not run".to_string())
            },
        );

        assert_eq!(send_calls, 1);
        assert!(matches!(
            second,
            Err(RoutingError::Suspended(
                RouteSuspended::UncertainOutcome { .. }
            ))
        ));
    }
}
