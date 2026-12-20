//! Resumo local de continuidade sanitizado e transferência segura (W3.3).

use crate::context::secrets::redact_secrets_counted;

/// Fonte de contexto candidata a compor o resumo de continuidade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffSource {
    /// Caminho ou identificador da fonte.
    pub path: String,
    /// Conteúdo textual da fonte.
    pub content: String,
    /// Indica se o usuário autorizou a inclusão desta fonte no resumo.
    pub authorized: bool,
}

/// Rascunho local de continuidade antes da sanitização e do aceite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffDraft {
    /// Objetivo atual da tarefa ou sessão.
    pub objective: String,
    /// Decisões já tomadas.
    pub decisions: Vec<String>,
    /// Pendências e próximos passos.
    pub pending_items: Vec<String>,
    /// Fontes candidatas (apenas as autorizadas serão incluídas).
    pub sources: Vec<HandoffSource>,
    /// Conta de destino pretendida.
    pub target_account: String,
    /// Provedor de destino pretendido.
    pub target_provider: String,
}

/// Prévia sanitizada pronta para revisão e aceite explícito do usuário.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffPreview {
    /// Texto final sanitizado com segredos mascarados.
    pub sanitized_text: String,
    /// Quantidade de segredos mascarados durante a sanitização.
    pub redacted_count: usize,
    /// Caminhos das fontes autorizadas incluídas na prévia.
    pub included_sources: Vec<String>,
    /// Hash de vínculo entre destinatário (`target_account` + `target_provider`) e `sanitized_text`.
    pub binding_hash: String,
}

/// Decisão explícita do usuário sobre a transferência do resumo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDecision {
    /// Autoriza o envio do resumo sanitizado para o destinatário vinculado.
    Approve,
    /// Recusa o envio; nenhum byte deve ser transmitido.
    Decline,
}

/// Resultado de uma tentativa de transferência.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferOutcome {
    /// Transferência realizada com sucesso.
    Transferred {
        /// Quantidade de bytes enviados ao destinatário.
        bytes_sent: usize,
    },
    /// Transferência recusada pelo usuário (zero bytes transmitidos).
    Declined,
}

/// Erros de validação ou envio durante a confirmação da transferência.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferError {
    /// O destinatário (`target_account` ou `target_provider`) foi alterado após a prévia.
    DestinationChanged,
    /// O hash aprovado pelo usuário não corresponde à prévia atual.
    HashMismatch,
    /// O canal de envio retornou erro.
    SendFailed(String),
}

/// Construtor e validador de resumos locais de continuidade.
pub struct HandoffBuilder;

impl HandoffBuilder {
    /// Gera uma prévia sanitizada a partir de `draft`, excluindo fontes não autorizadas
    /// e mascarando segredos via [`redact_secrets_counted`].
    #[must_use]
    pub fn build_preview(draft: &HandoffDraft) -> HandoffPreview {
        let mut raw = String::new();
        raw.push_str("# Objetivo\n");
        raw.push_str(draft.objective.trim());
        raw.push('\n');

        if !draft.decisions.is_empty() {
            raw.push_str("\n# Decisões\n");
            for item in &draft.decisions {
                raw.push_str("- ");
                raw.push_str(item.trim());
                raw.push('\n');
            }
        }

        if !draft.pending_items.is_empty() {
            raw.push_str("\n# Pendências\n");
            for item in &draft.pending_items {
                raw.push_str("- ");
                raw.push_str(item.trim());
                raw.push('\n');
            }
        }

        let mut included_sources = Vec::new();
        let authorized_sources: Vec<&HandoffSource> =
            draft.sources.iter().filter(|s| s.authorized).collect();

        if !authorized_sources.is_empty() {
            raw.push_str("\n# Fontes autorizadas\n");
            for source in authorized_sources {
                included_sources.push(source.path.clone());
                raw.push_str("## ");
                raw.push_str(source.path.trim());
                raw.push('\n');
                raw.push_str(source.content.trim());
                raw.push('\n');
            }
        }

        let (sanitized_text, redacted_count) = redact_secrets_counted(&raw);
        let binding_hash = compute_binding_hash(
            &draft.target_account,
            &draft.target_provider,
            &sanitized_text,
        );

        HandoffPreview {
            sanitized_text,
            redacted_count,
            included_sources,
            binding_hash,
        }
    }

    /// Valida a decisão do usuário e o vínculo de destinatário antes de transmitir.
    ///
    /// - Se `decision` for [`TransferDecision::Decline`], retorna [`TransferOutcome::Declined`]
    ///   sem invocar `sender` (0 bytes transmitidos).
    /// - Se `target_account` ou `target_provider` diferirem do vínculo da prévia, retorna
    ///   [`TransferError::DestinationChanged`].
    /// - Se `approved_hash` não coincidir com `preview.binding_hash`, retorna
    ///   [`TransferError::HashMismatch`].
    /// - Caso contrário, envia `preview.sanitized_text` exatamente uma vez via `sender`.
    pub fn confirm_and_transfer<F>(
        preview: &HandoffPreview,
        approved_hash: &str,
        target_account: &str,
        target_provider: &str,
        decision: TransferDecision,
        mut sender: F,
    ) -> Result<TransferOutcome, TransferError>
    where
        F: FnMut(&str) -> Result<(), String>,
    {
        if decision == TransferDecision::Decline {
            return Ok(TransferOutcome::Declined);
        }

        let current_hash =
            compute_binding_hash(target_account, target_provider, &preview.sanitized_text);
        if current_hash != preview.binding_hash {
            return Err(TransferError::DestinationChanged);
        }

        if approved_hash != preview.binding_hash {
            return Err(TransferError::HashMismatch);
        }

        sender(&preview.sanitized_text).map_err(TransferError::SendFailed)?;
        Ok(TransferOutcome::Transferred {
            bytes_sent: preview.sanitized_text.len(),
        })
    }
}

fn compute_binding_hash(
    target_account: &str,
    target_provider: &str,
    sanitized_text: &str,
) -> String {
    // FNV-1a 64-bit determinístico com separador explícito de campos.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for field in [target_account, target_provider, sanitized_text] {
        for byte in field.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_draft() -> HandoffDraft {
        HandoffDraft {
            objective: "Continuar implementação da camada W3".to_string(),
            decisions: vec!["Usar sanitização local antes do envio".to_string()],
            pending_items: vec!["Validar aceite explícito".to_string()],
            sources: vec![
                HandoffSource {
                    path: "src/main.rs".to_string(),
                    content: "let token = \"ghp_1234567890abcdef1234567890abcdef1234\";"
                        .to_string(),
                    authorized: true,
                },
                HandoffSource {
                    path: "secrets/private.env".to_string(),
                    content: "PRIVATE_EXCLUDED_MARKER=super_secret_value".to_string(),
                    authorized: false,
                },
            ],
            target_account: "conta-a".to_string(),
            target_provider: "anthropic".to_string(),
        }
    }

    #[test]
    fn c3_rw3_3_redacts_secrets_and_excludes_unauthorized_sources() {
        let draft = sample_draft();
        let preview = HandoffBuilder::build_preview(&draft);

        assert!(preview.redacted_count >= 1);
        assert_eq!(preview.included_sources, vec!["src/main.rs".to_string()]);
        assert!(
            !preview
                .sanitized_text
                .contains("ghp_1234567890abcdef1234567890abcdef1234")
        );
        assert!(!preview.sanitized_text.contains("PRIVATE_EXCLUDED_MARKER"));
        assert!(!preview.sanitized_text.contains("secrets/private.env"));

        let mut sent_payloads = Vec::new();
        let outcome = HandoffBuilder::confirm_and_transfer(
            &preview,
            &preview.binding_hash,
            "conta-a",
            "anthropic",
            TransferDecision::Approve,
            |payload| {
                sent_payloads.push(payload.to_string());
                Ok(())
            },
        )
        .expect("transferência válida deve suceder");

        assert_eq!(
            outcome,
            TransferOutcome::Transferred {
                bytes_sent: preview.sanitized_text.len()
            }
        );
        assert_eq!(sent_payloads.len(), 1);
        assert_eq!(sent_payloads[0], preview.sanitized_text);
        assert!(!sent_payloads[0].contains("ghp_1234567890abcdef1234567890abcdef1234"));
        assert!(!sent_payloads[0].contains("PRIVATE_EXCLUDED_MARKER"));
    }

    #[test]
    fn c3_rw3_3_changing_destination_requires_new_approval() {
        let draft = sample_draft();
        let preview = HandoffBuilder::build_preview(&draft);

        let mut calls = 0usize;
        let err_account = HandoffBuilder::confirm_and_transfer(
            &preview,
            &preview.binding_hash,
            "conta-b",
            "anthropic",
            TransferDecision::Approve,
            |_| {
                calls += 1;
                Ok(())
            },
        )
        .unwrap_err();
        assert_eq!(err_account, TransferError::DestinationChanged);
        assert_eq!(calls, 0);

        let err_provider = HandoffBuilder::confirm_and_transfer(
            &preview,
            &preview.binding_hash,
            "conta-a",
            "openai",
            TransferDecision::Approve,
            |_| {
                calls += 1;
                Ok(())
            },
        )
        .unwrap_err();
        assert_eq!(err_provider, TransferError::DestinationChanged);
        assert_eq!(calls, 0);
    }

    #[test]
    fn c3_rw3_3_decline_transmits_zero_bytes() {
        let draft = sample_draft();
        let preview = HandoffBuilder::build_preview(&draft);

        let mut calls = 0usize;
        let outcome = HandoffBuilder::confirm_and_transfer(
            &preview,
            &preview.binding_hash,
            "conta-a",
            "anthropic",
            TransferDecision::Decline,
            |_| {
                calls += 1;
                Ok(())
            },
        )
        .expect("recusa não deve falhar");

        assert_eq!(outcome, TransferOutcome::Declined);
        assert_eq!(calls, 0);
    }
}
