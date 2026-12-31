//! Coleta de contexto + "Melhorar" + teste de conexão, prontos para rodar fora da thread de UI.

use crate::backend::{Backend, profiles_from_clis};
use promptlens_core::attachments::{
    AttachmentError, ImageSupport, RedactedAttachment, RedactedFileGuard, SavedAttachment,
    image_support,
};
use promptlens_core::cli_runner::{CliKind, DetectedCli, probe_cli_auth, resolve_executable_async};
use promptlens_core::context::secrets::{RedactionEntry, redact_secrets_detailed};
use promptlens_core::context::{AttachedImage, CancellationToken, ContextBlock};
use promptlens_core::error::{ErrorCode, LlmError};
use promptlens_core::fallback::{
    ChainOptions, ChainProfile, DefaultCompleter, FallbackOn, StreamSender, Telemetry,
};
use promptlens_core::pipeline::{Attachments, EnhanceError, EnhanceOutput, run_enhance};
use promptlens_core::presets::{
    EnvKeyFallback, Profile, ProviderKind, candidates, effective_base_url, effective_model,
    env_profiles, resolve_key,
};
use promptlens_core::prompts::{
    EnhanceInput, EnhanceParams, OptimizationTarget, Style, build_enhance_input,
};
use promptlens_core::providers::{ApiConfig, ImageData, ModelInfo, fetch_models, is_local_url};
use promptlens_core::rules::Structure;
use promptlens_platform::traits::SecretStore;
use std::collections::HashMap;
use std::io::Read as _;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Orçamento total de bytes de texto de anexos retido para conferência de fidelidade.
pub(crate) const FIDELITY_ATTACHMENT_BUDGET_BYTES: usize = 512 * 1024;

/// Tudo o que a chamada precisa, já copiado do estado (a tarefa não toca na UI).
pub struct RunJob {
    pub backend: Arc<Backend>,
    pub prompt: String,
    pub prior_result: Option<String>,
    pub refinement: Option<String>,
    pub continuation: bool,
    pub context: ContextBlock,
    pub target: OptimizationTarget,
    pub style: Style,
    pub structure: Option<Structure>,
    pub agent: Option<String>,
    pub output_language: String,
    pub custom_instructions: String,
    pub rules: Vec<String>,
    pub attachments: Vec<SavedAttachment>,
    pub mask_secrets: bool,
    pub profiles: Vec<Profile>,
    pub clis: Vec<DetectedCli>,
    pub preferred: Option<String>,
    pub fallback: bool,
    pub fallback_on: FallbackOn,
    pub timeout_s: u64,
    pub allow_env: bool,
    pub skill_directive: Option<String>,
    pub swarm_directive: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedactionSource {
    Prompt,
    PriorResult,
    Refinement,
    Rules,
    Structure,
    CustomInstructions,
    Attachment(String),
    Context(String),
}

impl RedactionSource {
    pub fn label(&self, lang: crate::i18n::Lang) -> String {
        match self {
            Self::Prompt => crate::i18n::tx(lang, "ui.redact_src_prompt").to_string(),
            Self::PriorResult => crate::i18n::tx(lang, "ui.redact_src_prior_result").to_string(),
            Self::Refinement => crate::i18n::tx(lang, "ui.redact_src_refinement").to_string(),
            Self::Rules => crate::i18n::tx(lang, "ui.redact_src_rules").to_string(),
            Self::Structure => crate::i18n::tx(lang, "ui.redact_src_structure").to_string(),
            Self::CustomInstructions => {
                crate::i18n::tx(lang, "ui.redact_src_instructions").to_string()
            }
            Self::Attachment(name) => format!(
                "{}: {name}",
                crate::i18n::tx(lang, "ui.redact_src_attachments")
            ),
            Self::Context(label) => label.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactionGroup {
    pub source: RedactionSource,
    pub entries: Vec<RedactionEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DroppedAttachmentReason {
    NotFound,
    PermissionDenied,
    Io(String),
    Empty,
    TooLarge { limit: usize, actual: usize },
    UnsupportedType,
    TooManyImages,
    ModelUnsupportedImage,
}

impl DroppedAttachmentReason {
    pub fn from_error(err: &AttachmentError) -> Self {
        match err {
            AttachmentError::Empty => Self::Empty,
            AttachmentError::TooLarge { limit, actual } => Self::TooLarge {
                limit: *limit,
                actual: *actual,
            },
            AttachmentError::UnsupportedType => Self::UnsupportedType,
            AttachmentError::TooManyImages => Self::TooManyImages,
            AttachmentError::Io(e) => match e.kind() {
                std::io::ErrorKind::NotFound => Self::NotFound,
                std::io::ErrorKind::PermissionDenied => Self::PermissionDenied,
                _ => Self::Io(e.to_string()),
            },
        }
    }

    pub fn label(&self, lang: crate::i18n::Lang) -> String {
        match self {
            Self::NotFound => crate::i18n::tx(lang, "ui.attach_reason_not_found").to_string(),
            Self::PermissionDenied => {
                crate::i18n::tx(lang, "ui.attach_reason_permission").to_string()
            }
            Self::Io(msg) => msg.clone(),
            Self::Empty => crate::i18n::tx(lang, "ui.attach_reason_empty").to_string(),
            Self::TooLarge { .. } => {
                crate::i18n::tx(lang, "ui.attach_reason_too_large").to_string()
            }
            Self::UnsupportedType => {
                crate::i18n::tx(lang, "ui.attach_reason_unsupported").to_string()
            }
            Self::TooManyImages => {
                crate::i18n::tx(lang, "ui.attach_reason_too_many_images").to_string()
            }
            Self::ModelUnsupportedImage => {
                crate::i18n::tx(lang, "ui.attach_reason_model_no_image").to_string()
            }
        }
    }

    pub fn hint(&self, lang: crate::i18n::Lang) -> &'static str {
        match self {
            Self::NotFound => crate::i18n::tx(lang, "ui.attach_hint_not_found"),
            Self::PermissionDenied => crate::i18n::tx(lang, "ui.attach_hint_permission"),
            Self::Io(_) => crate::i18n::tx(lang, "ui.attach_hint_io"),
            Self::Empty => crate::i18n::tx(lang, "ui.attach_hint_empty"),
            Self::TooLarge { .. } => crate::i18n::tx(lang, "ui.attach_hint_too_large"),
            Self::UnsupportedType => crate::i18n::tx(lang, "ui.attach_hint_unsupported"),
            Self::TooManyImages => crate::i18n::tx(lang, "ui.attach_hint_too_many_images"),
            Self::ModelUnsupportedImage => crate::i18n::tx(lang, "ui.attach_hint_model_no_image"),
        }
    }
}

pub fn summarize_dropped_attachments(
    lang: crate::i18n::Lang,
    dropped: &[DroppedAttachment],
) -> Option<String> {
    let first = dropped.first()?;
    if dropped.len() == 1 {
        let reason = first.reason.label(lang);
        Some(crate::i18n::trx(
            lang,
            "ui.attach_skipped_one",
            &[("name", &first.name), ("reason", &reason)],
        ))
    } else {
        let count_str = dropped.len().to_string();
        Some(crate::i18n::trx(
            lang,
            "ui.attach_skipped_many",
            &[("count", &count_str), ("first", &first.name)],
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedAttachment {
    pub name: String,
    pub path: String,
    pub reason: DroppedAttachmentReason,
}

impl DroppedAttachment {
    pub fn from_attachment(attachment: &SavedAttachment, err: &AttachmentError) -> Self {
        Self {
            name: attachment.name.clone(),
            path: attachment.path.to_string_lossy().into_owned(),
            reason: DroppedAttachmentReason::from_error(err),
        }
    }
}

pub struct RunOutcome {
    pub result: Result<EnhanceOutput, EnhanceError>,
    /// `id do perfil -> rótulo` para montar o log de fallback.
    pub labels: HashMap<String, String>,
    pub prompt_secrets: usize,
    pub sent_prompt: String,
    pub redactions: Vec<RedactionGroup>,
    pub redacted_files: Vec<Arc<RedactedFileGuard>>,
    pub telemetry: Option<Telemetry>,
    pub dropped_attachments: Vec<DroppedAttachment>,
    /// Contexto preparado (já mascarado quando `mask_secrets` está ativo e limitado por orçamento)
    /// para conferência de fidelidade fora da thread de UI. `None` em erro, cancelamento,
    /// truncamento, bypass ou comparação A/B.
    pub fidelity_context: Option<String>,
}

fn merge_entries(target: &mut Vec<RedactionEntry>, incoming: Vec<RedactionEntry>) {
    for entry in incoming {
        if let Some(existing) = target
            .iter_mut()
            .find(|e| e.placeholder == entry.placeholder && e.label == entry.label)
        {
            existing.count += entry.count;
        } else {
            target.push(entry);
        }
    }
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    &s[..s.floor_char_boundary(max_bytes)]
}

fn read_bounded_text_prefix(path: &Path, max_bytes: usize) -> std::io::Result<String> {
    let file = std::fs::File::open(path)?;
    if max_bytes == 0 {
        return Ok(String::new());
    }
    let mut buf = Vec::new();
    file.take(max_bytes as u64).read_to_end(&mut buf)?;
    let decoded = match buf.as_slice() {
        [0xFF, 0xFE, rest @ ..] => {
            let units: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            String::from_utf16_lossy(&units)
        }
        [0xFE, 0xFF, rest @ ..] => {
            let units: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes(*c))
                .collect();
            String::from_utf16_lossy(&units)
        }
        bytes => match std::str::from_utf8(bytes) {
            Ok(valid) => return Ok(valid.to_string()),
            Err(err) if err.error_len().is_none() => {
                // Corte no limite exato do orçamento no meio de um caractere UTF-8 multi-byte.
                return Ok(std::str::from_utf8(&bytes[..err.valid_up_to()])
                    .unwrap_or_default()
                    .to_string());
            }
            Err(_) => String::from_utf8_lossy(bytes).into_owned(),
        },
    };
    Ok(truncate_utf8_bytes(&decoded, max_bytes).to_string())
}

#[derive(Default)]
struct PreparedInputs {
    prompt: String,
    prior_result: Option<String>,
    refinement: Option<String>,
    rules: Vec<String>,
    structure: Option<Structure>,
    custom_instructions: String,
    other_files: Vec<String>,
    /// Nomes dos anexos de texto aceitos (não descartados) para conferência de fidelidade.
    accepted_attachment_names: Vec<String>,
    /// Trechos de texto dos anexos aceitos dentro do orçamento fixo de bytes para fidelidade.
    fidelity_attachment_texts: Vec<String>,
    fidelity_attachment_bytes: usize,
    /// Mantém cópias temporárias mascaradas vivas até serem transferidas para `RunOutcome`.
    redacted_files: Vec<RedactedAttachment>,
    redactions: Vec<RedactionGroup>,
    dropped_attachments: Vec<DroppedAttachment>,
    total_secrets: usize,
}

impl PreparedInputs {
    fn push_fidelity_attachment_text(&mut self, text: &str, budget: usize) {
        let remaining = budget.saturating_sub(self.fidelity_attachment_bytes);
        if remaining == 0 || text.is_empty() {
            return;
        }
        let slice = truncate_utf8_bytes(text, remaining);
        if !slice.is_empty() {
            self.fidelity_attachment_bytes += slice.len();
            self.fidelity_attachment_texts.push(slice.to_string());
        }
    }

    fn record_redacted_attachment(
        &mut self,
        attachment: &SavedAttachment,
        result: Result<RedactedAttachment, AttachmentError>,
        fidelity_attachment_budget: usize,
    ) {
        match result {
            Ok(mut item) => {
                if item.report.count > 0 {
                    self.total_secrets += item.report.count;
                    self.redactions.push(RedactionGroup {
                        source: RedactionSource::Attachment(attachment.name.clone()),
                        entries: item.report.entries.clone(),
                    });
                }
                self.other_files
                    .push(item.path.to_string_lossy().into_owned());
                self.accepted_attachment_names.push(attachment.name.clone());
                self.push_fidelity_attachment_text(&item.report.text, fidelity_attachment_budget);
                // Libera o texto completo mascarado após extrair o prefixo dentro do orçamento.
                item.report.text = String::new();
                self.redacted_files.push(item);
            }
            Err(err) => {
                self.dropped_attachments
                    .push(DroppedAttachment::from_attachment(attachment, &err));
            }
        }
    }
}

/// Monta o contexto de fidelidade a partir das entradas já preparadas, mascaradas e validadas.
fn build_fidelity_context(
    block: &ContextBlock,
    prepared: &PreparedInputs,
    images: &[AttachedImage],
) -> String {
    let mut out = String::new();
    for item in &block.items {
        out.push_str(&item.label);
        out.push('\n');
        out.push_str(&item.content);
        out.push('\n');
    }
    for rule in &prepared.rules {
        out.push_str(rule);
        out.push('\n');
    }
    out.push_str(&prepared.custom_instructions);
    out.push('\n');
    for text in &prepared.fidelity_attachment_texts {
        out.push_str(text);
        out.push('\n');
    }
    for name in &prepared.accepted_attachment_names {
        out.push_str(name);
        out.push('\n');
    }
    for img in images {
        out.push_str(&img.name);
        out.push('\n');
    }
    if let Some(structure) = &prepared.structure {
        out.push_str(&structure.label);
        out.push('\n');
        for section in &structure.sections {
            out.push_str(section);
            out.push('\n');
        }
    }
    // O texto de correção cita o que foi acrescentado: não pode servir de origem.
    if let Some(text) = prepared
        .refinement
        .as_deref()
        .filter(|text| !crate::views::improve::fidelity::is_correction(text))
    {
        out.push_str(text);
        out.push('\n');
    }
    out
}

struct OwnedTextInputs {
    prompt: String,
    prior_result: Option<String>,
    refinement: Option<String>,
    rules: Vec<String>,
    structure: Option<Structure>,
    custom_instructions: String,
}

enum PrepareOutcome {
    Ready(PreparedInputs),
    Cancelled(PreparedInputs),
}

fn redact_structure(st: &Structure) -> (Structure, usize, Vec<RedactionEntry>) {
    let mut struct_entries = Vec::new();
    let mut total_secrets = 0usize;
    let label_rep = redact_secrets_detailed(&st.label);
    total_secrets += label_rep.count;
    merge_entries(&mut struct_entries, label_rep.entries);
    let mut sections = Vec::with_capacity(st.sections.len());
    for sec in &st.sections {
        let sec_rep = redact_secrets_detailed(sec);
        total_secrets += sec_rep.count;
        merge_entries(&mut struct_entries, sec_rep.entries);
        sections.push(sec_rep.text);
    }
    (
        Structure {
            label: label_rep.text,
            sections,
            ..st.clone()
        },
        total_secrets,
        struct_entries,
    )
}

fn redact_ab_structures(
    structure_a: Option<Structure>,
    structure_b: Option<Structure>,
    mask_secrets: bool,
) -> (
    Option<Structure>,
    Option<Structure>,
    usize,
    Vec<RedactionEntry>,
) {
    if !mask_secrets {
        return (structure_a, structure_b, 0, Vec::new());
    }
    let mut total = 0usize;
    let mut entries = Vec::new();
    let same_structure = structure_a.is_some() && structure_a == structure_b;
    let redacted_a = structure_a.map(|st| {
        let (redacted, count, st_entries) = redact_structure(&st);
        total += count;
        merge_entries(&mut entries, st_entries);
        redacted
    });
    let redacted_b = if same_structure {
        redacted_a.clone()
    } else {
        structure_b.map(|st| {
            let (redacted, count, st_entries) = redact_structure(&st);
            total += count;
            merge_entries(&mut entries, st_entries);
            redacted
        })
    };
    (redacted_a, redacted_b, total, entries)
}

fn prepare_text_inputs(inputs: &OwnedTextInputs) -> PreparedInputs {
    let mut redactions = Vec::new();
    let mut total_secrets = 0usize;

    let prompt_rep = redact_secrets_detailed(&inputs.prompt);
    if prompt_rep.count > 0 {
        total_secrets += prompt_rep.count;
        redactions.push(RedactionGroup {
            source: RedactionSource::Prompt,
            entries: prompt_rep.entries,
        });
    }

    let prior_result = inputs.prior_result.as_deref().map(|prior| {
        let rep = redact_secrets_detailed(prior);
        if rep.count > 0 {
            total_secrets += rep.count;
            redactions.push(RedactionGroup {
                source: RedactionSource::PriorResult,
                entries: rep.entries,
            });
        }
        rep.text
    });

    let refinement = inputs.refinement.as_deref().map(|refine| {
        let rep = redact_secrets_detailed(refine);
        if rep.count > 0 {
            total_secrets += rep.count;
            redactions.push(RedactionGroup {
                source: RedactionSource::Refinement,
                entries: rep.entries,
            });
        }
        rep.text
    });

    let mut sent_rules = Vec::with_capacity(inputs.rules.len());
    let mut rule_entries = Vec::new();
    for rule in &inputs.rules {
        let rep = redact_secrets_detailed(rule);
        total_secrets += rep.count;
        merge_entries(&mut rule_entries, rep.entries);
        sent_rules.push(rep.text);
    }
    if !rule_entries.is_empty() {
        redactions.push(RedactionGroup {
            source: RedactionSource::Rules,
            entries: rule_entries,
        });
    }

    let sent_structure = inputs.structure.as_ref().map(|st| {
        let (redacted, count, struct_entries) = redact_structure(st);
        total_secrets += count;
        if !struct_entries.is_empty() {
            redactions.push(RedactionGroup {
                source: RedactionSource::Structure,
                entries: struct_entries,
            });
        }
        redacted
    });

    let instr_rep = redact_secrets_detailed(&inputs.custom_instructions);
    if instr_rep.count > 0 {
        total_secrets += instr_rep.count;
        redactions.push(RedactionGroup {
            source: RedactionSource::CustomInstructions,
            entries: instr_rep.entries,
        });
    }

    PreparedInputs {
        prompt: prompt_rep.text,
        prior_result,
        refinement,
        rules: sent_rules,
        structure: sent_structure,
        custom_instructions: instr_rep.text,
        other_files: Vec::new(),
        accepted_attachment_names: Vec::new(),
        fidelity_attachment_texts: Vec::new(),
        fidelity_attachment_bytes: 0,
        redacted_files: Vec::new(),
        redactions,
        dropped_attachments: Vec::new(),
        total_secrets,
    }
}

fn unmasked_inputs(
    inputs: &OwnedTextInputs,
    attachments: &[SavedAttachment],
    fidelity_attachment_budget: usize,
    cancel: &CancellationToken,
) -> PreparedInputs {
    let mut other_files = Vec::new();
    let mut accepted_attachment_names = Vec::new();
    let mut fidelity_attachment_texts = Vec::new();
    let mut fidelity_attachment_bytes = 0usize;
    let mut dropped_attachments = Vec::new();
    for a in attachments.iter().filter(|a| !a.is_image()) {
        if cancel.is_cancelled() {
            break;
        }
        let remaining = fidelity_attachment_budget.saturating_sub(fidelity_attachment_bytes);
        if remaining > 0 {
            match read_bounded_text_prefix(&a.path, remaining) {
                Ok(text) => {
                    other_files.push(a.path.to_string_lossy().into_owned());
                    accepted_attachment_names.push(a.name.clone());
                    if !text.is_empty() {
                        fidelity_attachment_bytes += text.len();
                        fidelity_attachment_texts.push(text);
                    }
                }
                Err(err) => {
                    let err = AttachmentError::Io(err);
                    dropped_attachments.push(DroppedAttachment::from_attachment(a, &err));
                }
            }
        } else {
            match std::fs::metadata(&a.path) {
                Ok(_) => {
                    other_files.push(a.path.to_string_lossy().into_owned());
                    accepted_attachment_names.push(a.name.clone());
                }
                Err(err) => {
                    let err = AttachmentError::Io(err);
                    dropped_attachments.push(DroppedAttachment::from_attachment(a, &err));
                }
            }
        }
    }
    PreparedInputs {
        prompt: inputs.prompt.clone(),
        prior_result: inputs.prior_result.clone(),
        refinement: inputs.refinement.clone(),
        rules: inputs.rules.clone(),
        structure: inputs.structure.clone(),
        custom_instructions: inputs.custom_instructions.clone(),
        other_files,
        accepted_attachment_names,
        fidelity_attachment_texts,
        fidelity_attachment_bytes,
        redacted_files: Vec::new(),
        redactions: Vec::new(),
        dropped_attachments,
        total_secrets: 0,
    }
}

async fn cleanup_redacted_files(redacted_files: Vec<RedactedAttachment>) {
    for attachment in redacted_files {
        if let Some(guard) = attachment.into_guard() {
            guard.remove_async().await;
        }
    }
}

async fn cancel_prepared_inputs(
    mut prepared: PreparedInputs,
    in_flight: Option<RedactedAttachment>,
) -> PrepareOutcome {
    if let Some(guard) = in_flight.and_then(RedactedAttachment::into_guard) {
        guard.remove_async().await;
    }
    let created = std::mem::take(&mut prepared.redacted_files);
    prepared.other_files.clear();
    prepared.accepted_attachment_names.clear();
    prepared.fidelity_attachment_texts.clear();
    prepared.fidelity_attachment_bytes = 0;
    cleanup_redacted_files(created).await;
    PrepareOutcome::Cancelled(prepared)
}

#[cfg(test)]
fn prepare_inputs_with_refinement(
    inputs: OwnedTextInputs,
    attachments: &[SavedAttachment],
    mask_secrets: bool,
) -> PreparedInputs {
    prepare_inputs_with_refinement_and_budget(
        inputs,
        attachments,
        mask_secrets,
        FIDELITY_ATTACHMENT_BUDGET_BYTES,
    )
}

#[cfg(test)]
fn prepare_inputs_with_refinement_and_budget(
    inputs: OwnedTextInputs,
    attachments: &[SavedAttachment],
    mask_secrets: bool,
    fidelity_attachment_budget: usize,
) -> PreparedInputs {
    if !mask_secrets {
        return unmasked_inputs(
            &inputs,
            attachments,
            fidelity_attachment_budget,
            &CancellationToken::new(),
        );
    }

    let mut prepared = prepare_text_inputs(&inputs);
    for a in attachments.iter().filter(|a| !a.is_image()) {
        // Sem cópia mascarada o anexo fica de fora: o original nunca segue cru.
        prepared.record_redacted_attachment(
            a,
            RedactedAttachment::prepare(a),
            fidelity_attachment_budget,
        );
    }
    prepared
}

#[cfg(test)]
fn prepare_inputs(
    prompt: &str,
    rules: &[String],
    structure: Option<&Structure>,
    custom_instructions: &str,
    attachments: &[SavedAttachment],
    mask_secrets: bool,
) -> PreparedInputs {
    prepare_inputs_with_refinement(
        OwnedTextInputs {
            prompt: prompt.to_string(),
            prior_result: None,
            refinement: None,
            rules: rules.to_vec(),
            structure: structure.cloned(),
            custom_instructions: custom_instructions.to_string(),
        },
        attachments,
        mask_secrets,
    )
}

#[cfg(test)]
async fn prepare_inputs_async(
    prompt: &str,
    rules: &[String],
    structure: Option<&Structure>,
    custom_instructions: &str,
    attachments: &[SavedAttachment],
    mask_secrets: bool,
    cancel: &CancellationToken,
) -> PrepareOutcome {
    prepare_job_inputs_async(
        OwnedTextInputs {
            prompt: prompt.to_string(),
            prior_result: None,
            refinement: None,
            rules: rules.to_vec(),
            structure: structure.cloned(),
            custom_instructions: custom_instructions.to_string(),
        },
        attachments,
        mask_secrets,
        FIDELITY_ATTACHMENT_BUDGET_BYTES,
        cancel,
    )
    .await
}

async fn prepare_job_inputs_async(
    inputs: OwnedTextInputs,
    attachments: &[SavedAttachment],
    mask_secrets: bool,
    fidelity_attachment_budget: usize,
    cancel: &CancellationToken,
) -> PrepareOutcome {
    let runtime = promptlens_core::runtime::shared();
    if !mask_secrets {
        let attachments = attachments.to_vec();
        let cancel_clone = cancel.clone();
        let mut prepared = runtime
            .spawn_blocking(move || {
                unmasked_inputs(
                    &inputs,
                    &attachments,
                    fidelity_attachment_budget,
                    &cancel_clone,
                )
            })
            .await
            .unwrap_or_default();
        return if cancel.is_cancelled() {
            prepared.accepted_attachment_names.clear();
            prepared.fidelity_attachment_texts.clear();
            prepared.fidelity_attachment_bytes = 0;
            PrepareOutcome::Cancelled(prepared)
        } else {
            PrepareOutcome::Ready(prepared)
        };
    }

    let mut prepared = runtime
        .spawn_blocking(move || prepare_text_inputs(&inputs))
        .await
        .unwrap_or_default();

    for a in attachments.iter().filter(|a| !a.is_image()) {
        if cancel.is_cancelled() {
            return cancel_prepared_inputs(prepared, None).await;
        }
        // Sem cópia mascarada o anexo fica de fora: o original nunca segue cru.
        match RedactedAttachment::prepare_async(a).await {
            Ok(item) if cancel.is_cancelled() => {
                return cancel_prepared_inputs(prepared, Some(item)).await;
            }
            result => prepared.record_redacted_attachment(a, result, fidelity_attachment_budget),
        }
    }

    if cancel.is_cancelled() {
        return cancel_prepared_inputs(prepared, None).await;
    }

    PrepareOutcome::Ready(prepared)
}

enum ImageLoadResult {
    Data(Result<ImageData, AttachmentError>),
    Exists(Result<(), AttachmentError>),
}

async fn prepare_images(
    attachments: &[SavedAttachment],
    wants_data: bool,
    wants_files: bool,
    cancel: &CancellationToken,
) -> Option<(Attachments, Vec<AttachedImage>, Vec<DroppedAttachment>)> {
    if cancel.is_cancelled() {
        return None;
    }

    let runtime = promptlens_core::runtime::shared();
    let mut handles = Vec::new();
    let mut dropped = Vec::new();
    for a in attachments.iter().filter(|a| a.is_image()) {
        if !wants_data && !wants_files {
            dropped.push(DroppedAttachment {
                name: a.name.clone(),
                path: a.path.to_string_lossy().into_owned(),
                reason: DroppedAttachmentReason::ModelUnsupportedImage,
            });
            continue;
        }
        let attachment = a.clone();
        let cancel_clone = cancel.clone();
        let handle = if wants_data {
            let task_attachment = attachment.clone();
            runtime.spawn(async move {
                if cancel_clone.is_cancelled() {
                    return None;
                }
                Some(ImageLoadResult::Data(
                    task_attachment.image_data_async().await,
                ))
            })
        } else {
            let path = attachment.path.clone();
            runtime.spawn_blocking(move || {
                if cancel_clone.is_cancelled() {
                    return None;
                }
                Some(ImageLoadResult::Exists(
                    std::fs::metadata(&path)
                        .map(|_| ())
                        .map_err(AttachmentError::Io),
                ))
            })
        };
        handles.push((attachment, handle));
    }

    let mut attached = Attachments::default();
    let mut images = Vec::new();
    let mut iter = handles.into_iter();
    while let Some((a, handle)) = iter.next() {
        if cancel.is_cancelled() {
            handle.abort();
            for (_, rest) in iter {
                rest.abort();
            }
            return None;
        }
        let res = match handle.await {
            Ok(Some(res)) => res,
            Ok(None) => {
                for (_, rest) in iter {
                    rest.abort();
                }
                return None;
            }
            Err(e) => {
                let err = AttachmentError::Io(std::io::Error::other(e.to_string()));
                dropped.push(DroppedAttachment::from_attachment(&a, &err));
                continue;
            }
        };
        if cancel.is_cancelled() {
            for (_, rest) in iter {
                rest.abort();
            }
            return None;
        }
        match res {
            ImageLoadResult::Data(Ok(data)) => {
                attached.images.push(data);
                if wants_files {
                    attached
                        .image_paths
                        .push(a.path.to_string_lossy().into_owned());
                }
                images.push(AttachedImage {
                    path: a.path.to_string_lossy().into_owned(),
                    name: a.name.clone(),
                    bytes: a.bytes,
                });
            }
            ImageLoadResult::Data(Err(err)) => {
                dropped.push(DroppedAttachment::from_attachment(&a, &err));
            }
            ImageLoadResult::Exists(Ok(())) => {
                if wants_files {
                    attached
                        .image_paths
                        .push(a.path.to_string_lossy().into_owned());
                }
                images.push(AttachedImage {
                    path: a.path.to_string_lossy().into_owned(),
                    name: a.name.clone(),
                    bytes: a.bytes,
                });
            }
            ImageLoadResult::Exists(Err(err)) => {
                dropped.push(DroppedAttachment::from_attachment(&a, &err));
            }
        }
    }
    Some((attached, images, dropped))
}

async fn cancelled_outcome(
    labels: HashMap<String, String>,
    prepared: PreparedInputs,
) -> RunOutcome {
    let PreparedInputs {
        prompt: sent_prompt,
        redacted_files,
        redactions,
        dropped_attachments,
        total_secrets: prompt_secrets,
        ..
    } = prepared;
    cleanup_redacted_files(redacted_files).await;
    RunOutcome {
        result: Err(EnhanceError {
            error: LlmError::new(ErrorCode::Cancelled, "error.cancelled"),
            attempts: Vec::new(),
        }),
        labels,
        prompt_secrets,
        sent_prompt,
        redactions,
        redacted_files: Vec::new(),
        telemetry: None,
        dropped_attachments,
        fidelity_context: None,
    }
}

async fn finish_outcome(
    result: Result<EnhanceOutput, EnhanceError>,
    labels: HashMap<String, String>,
    prepared: PreparedInputs,
    telemetry: Option<Telemetry>,
) -> RunOutcome {
    let PreparedInputs {
        prompt: sent_prompt,
        redacted_files,
        redactions,
        dropped_attachments,
        total_secrets: prompt_secrets,
        ..
    } = prepared;
    let redacted_files = if result.is_ok() {
        redacted_files
            .into_iter()
            .filter_map(RedactedAttachment::into_guard)
            .map(Arc::new)
            .collect()
    } else {
        cleanup_redacted_files(redacted_files).await;
        Vec::new()
    };
    RunOutcome {
        result,
        labels,
        prompt_secrets,
        sent_prompt,
        redactions,
        redacted_files,
        telemetry,
        dropped_attachments,
        fidelity_context: None,
    }
}

const MIN_ENHANCE_TIMEOUT_SECS: u64 = 5;

fn resolve_profiles_and_labels(
    profiles: Vec<Profile>,
    clis: &[DetectedCli],
    allow_env: bool,
) -> (Vec<Profile>, HashMap<String, String>) {
    let env = EnvKeyFallback::new(allow_env);
    resolve_profiles_and_labels_with(profiles, clis, allow_env, |v| env.get(v))
}

fn resolve_profiles_and_labels_with(
    mut profiles: Vec<Profile>,
    clis: &[DetectedCli],
    allow_env: bool,
    env_get: impl Fn(&str) -> Option<String>,
) -> (Vec<Profile>, HashMap<String, String>) {
    if profiles.is_empty() {
        profiles = profiles_from_clis(clis);
    }
    if profiles.is_empty() {
        profiles = env_profiles(0, allow_env, env_get);
    }
    let labels: HashMap<String, String> = profiles
        .iter()
        .map(|p| (p.id.clone(), p.label.clone()))
        .collect();
    (profiles, labels)
}

fn resolve_single_profile_chain(
    profiles: &[Profile],
    target_id: &str,
    backend: &Backend,
    env: &EnvKeyFallback,
    allow_env: bool,
    cancel: &CancellationToken,
) -> Vec<ChainProfile> {
    if cancel.is_cancelled() {
        return Vec::new();
    }
    let Some(profile) = profiles
        .iter()
        .find(|p| p.enabled && p.id == target_id)
        .cloned()
    else {
        return Vec::new();
    };
    let key = resolve_key(
        &profile,
        |k| backend.secrets.get(k).ok().flatten(),
        |v| env.get(v),
        allow_env,
    )
    .key;
    vec![ChainProfile { profile, key }]
}

fn chain_image_requirements<'a>(
    chains: impl IntoIterator<Item = &'a ChainProfile>,
) -> (bool, bool) {
    let mut wants_data = false;
    let mut wants_files = false;
    for item in chains {
        match image_support(&item.profile) {
            ImageSupport::Data => wants_data = true,
            ImageSupport::File => wants_files = true,
            ImageSupport::None => {}
        }
    }
    (wants_data, wants_files)
}

trait ChainImageSupport {
    fn image_requirements(&self) -> (bool, bool);
}

impl ChainImageSupport for Vec<ChainProfile> {
    fn image_requirements(&self) -> (bool, bool) {
        chain_image_requirements(self.iter())
    }
}

impl ChainImageSupport for (Vec<ChainProfile>, Vec<ChainProfile>) {
    fn image_requirements(&self) -> (bool, bool) {
        chain_image_requirements(self.0.iter().chain(self.1.iter()))
    }
}

struct PreparedStage<C> {
    chains: C,
    prepared: PreparedInputs,
    attached: Attachments,
    images: Vec<AttachedImage>,
    labels: HashMap<String, String>,
    wants_data: bool,
    wants_files: bool,
    base_dropped_attachments: Vec<DroppedAttachment>,
}

async fn prepare_stage<C>(
    text_inputs: OwnedTextInputs,
    attachments: &[SavedAttachment],
    mask_secrets: bool,
    fidelity_attachment_budget: usize,
    labels: HashMap<String, String>,
    cancel: &CancellationToken,
    build_chains: impl FnOnce() -> C + Send + 'static,
) -> Result<PreparedStage<C>, Box<RunOutcome>>
where
    C: ChainImageSupport + Default + Send + 'static,
{
    let runtime = promptlens_core::runtime::shared();
    let attachments_for_inputs = attachments.to_vec();
    let cancel_for_inputs = cancel.clone();
    let prepared_task = runtime.spawn(async move {
        prepare_job_inputs_async(
            text_inputs,
            &attachments_for_inputs,
            mask_secrets,
            fidelity_attachment_budget,
            &cancel_for_inputs,
        )
        .await
    });

    let keys_task = runtime.spawn_blocking(build_chains);
    let chains = keys_task.await.unwrap_or_default();
    if cancel.is_cancelled() {
        let prepared = match prepared_task.await {
            Ok(PrepareOutcome::Ready(p) | PrepareOutcome::Cancelled(p)) => p,
            Err(_) => PreparedInputs::default(),
        };
        return Err(Box::new(cancelled_outcome(labels, prepared).await));
    }

    // Imagens: por dados (APIs) e/ou por caminho (Codex), conforme a cadeia aceita.
    let (wants_data, wants_files) = chains.image_requirements();
    let Some((attached, images, dropped_images)) =
        prepare_images(attachments, wants_data, wants_files, cancel).await
    else {
        let prepared = match prepared_task.await {
            Ok(PrepareOutcome::Ready(p) | PrepareOutcome::Cancelled(p)) => p,
            Err(_) => PreparedInputs::default(),
        };
        return Err(Box::new(cancelled_outcome(labels, prepared).await));
    };

    let mut prepared = match prepared_task.await {
        Ok(PrepareOutcome::Ready(p)) => p,
        Ok(PrepareOutcome::Cancelled(mut p)) => {
            p.dropped_attachments.extend(dropped_images);
            return Err(Box::new(cancelled_outcome(labels, p).await));
        }
        Err(_) => PreparedInputs::default(),
    };
    let base_dropped_attachments = prepared.dropped_attachments.clone();
    prepared.dropped_attachments.extend(dropped_images);

    if cancel.is_cancelled() {
        return Err(Box::new(cancelled_outcome(labels, prepared).await));
    }

    Ok(PreparedStage {
        chains,
        prepared,
        attached,
        images,
        labels,
        wants_data,
        wants_files,
        base_dropped_attachments,
    })
}

#[derive(Clone, Copy)]
struct ChainExecOptions {
    timeout_s: u64,
    fallback_on: FallbackOn,
}

fn build_chain_options(timeout_s: u64, fallback_on: FallbackOn) -> ChainOptions {
    ChainOptions {
        timeout: Duration::from_secs(timeout_s.max(MIN_ENHANCE_TIMEOUT_SECS)),
        total: None,
        fallback_on,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Executa a cadeia com completer injetável e mescla telemetria."
)]
async fn execute_enhance_chain_with_completer(
    backend: &Arc<Backend>,
    input: &EnhanceInput,
    chain: &[ChainProfile],
    completer: &dyn promptlens_core::fallback::Completer,
    attached: &Attachments,
    exec: ChainExecOptions,
    cancel: &CancellationToken,
    stream: Option<&StreamSender>,
) -> (Result<EnhanceOutput, EnhanceError>, Option<Telemetry>) {
    let runtime = promptlens_core::runtime::shared();
    let telemetry = Mutex::new(Telemetry::default());
    let opts = build_chain_options(exec.timeout_s, exec.fallback_on);
    let result = run_enhance(
        input,
        chain,
        completer,
        attached,
        &opts,
        cancel,
        Some(&telemetry),
        stream,
    )
    .await;
    let delta: Telemetry = telemetry.into_inner().unwrap_or_else(|e| e.into_inner());
    let backend_save = Arc::clone(backend);
    let snapshot = match runtime
        .spawn_blocking(move || backend_save.storage.merge_telemetry(&delta))
        .await
    {
        Ok(Ok(merged)) => Some(merged),
        _ => None,
    };
    (result, snapshot)
}

async fn execute_enhance_chain(
    backend: &Arc<Backend>,
    input: &EnhanceInput,
    chain: &[ChainProfile],
    attached: &Attachments,
    exec: ChainExecOptions,
    cancel: &CancellationToken,
    stream: Option<&StreamSender>,
) -> (Result<EnhanceOutput, EnhanceError>, Option<Telemetry>) {
    match backend.http_client().map(DefaultCompleter::with_client) {
        Ok(completer) => {
            execute_enhance_chain_with_completer(
                backend, input, chain, &completer, attached, exec, cancel, stream,
            )
            .await
        }
        Err(error) => (
            Err(EnhanceError {
                error,
                attempts: Vec::new(),
            }),
            None,
        ),
    }
}

/// Monta o pedido, resolve a cadeia (chaves no Credential Manager) e chama os modelos.
pub async fn run_job(
    job: RunJob,
    cancel: CancellationToken,
    stream: Option<StreamSender>,
) -> RunOutcome {
    let (profiles, labels) = resolve_profiles_and_labels(job.profiles, &job.clis, job.allow_env);

    let text_inputs = OwnedTextInputs {
        prompt: job.prompt,
        prior_result: job.prior_result,
        refinement: job.refinement,
        rules: job.rules,
        structure: job.structure,
        custom_instructions: job.custom_instructions,
    };
    let preferred = job.preferred;
    let fallback = job.fallback;
    let backend_for_keys = job.backend.clone();
    let allow_env = job.allow_env;
    let cancel_for_keys = cancel.clone();
    let stage = match prepare_stage(
        text_inputs,
        &job.attachments,
        job.mask_secrets,
        FIDELITY_ATTACHMENT_BUDGET_BYTES,
        labels,
        &cancel,
        move || {
            let selected = candidates(&profiles, preferred.as_deref(), fallback);
            let env = EnvKeyFallback::new(allow_env);
            let mut chain = Vec::with_capacity(selected.len());
            for profile in selected {
                if cancel_for_keys.is_cancelled() {
                    break;
                }
                let key = resolve_key(
                    &profile,
                    |k| backend_for_keys.secrets.get(k).ok().flatten(),
                    |v| env.get(v),
                    allow_env,
                )
                .key;
                chain.push(ChainProfile { profile, key });
            }
            chain
        },
    )
    .await
    {
        Ok(stage) => stage,
        Err(outcome) => return *outcome,
    };

    let PreparedStage {
        chains: chain,
        prepared,
        attached,
        images,
        labels,
        ..
    } = stage;

    let mut params = EnhanceParams::new(&prepared.prompt, &job.context);
    params.target = job.target;
    params.style = job.style;
    params.structure = prepared.structure.clone();
    params.agent = job.agent.as_deref();
    params.output_language = &job.output_language;
    params.custom_instructions = &prepared.custom_instructions;
    params.rules = prepared.rules.clone();
    params.images = &images;
    params.other_files = &prepared.other_files;
    params.prior_result = prepared.prior_result.as_deref();
    params.refinement = prepared.refinement.as_deref();
    params.continuation = job.continuation;
    params.skill_directive = job.skill_directive.as_deref();
    params.swarm_directive = job.swarm_directive.as_deref();
    let input = build_enhance_input(&params);

    let (result, updated_telemetry) = execute_enhance_chain(
        &job.backend,
        &input,
        &chain,
        &attached,
        ChainExecOptions {
            timeout_s: job.timeout_s,
            fallback_on: job.fallback_on,
        },
        &cancel,
        stream.as_ref(),
    )
    .await;
    let fidelity_context = result
        .as_ref()
        .ok()
        .filter(|out| !out.truncated && !out.bypassed)
        .map(|_| build_fidelity_context(&job.context, &prepared, &images));
    let mut outcome = finish_outcome(result, labels, prepared, updated_telemetry).await;
    outcome.fidelity_context = fidelity_context;
    outcome
}

/// Parâmetros para uma chamada opcional do leitor novo (R13).
/// Envia apenas `candidate`, sem o pedido original, contexto ou histórico.
pub struct FreshReaderJob {
    pub backend: Arc<Backend>,
    pub candidate: String,
    pub lang: promptlens_core::i18n::Lang,
    pub profiles: Vec<Profile>,
    pub clis: Vec<DetectedCli>,
    pub preferred: Option<String>,
    pub fallback: bool,
    pub fallback_on: FallbackOn,
    pub timeout_s: u64,
    pub allow_env: bool,
}

/// Erro tipado da execução do leitor novo (R13), traduzido pela camada `i18n` segundo `AppState::lang`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FreshReaderError {
    NoProvider,
    Cancelled,
    EmptyResponse,
    Provider(String),
    Unexpected,
}

/// Executa o teste do leitor novo (R13) usando a cadeia ativa de provedores de Melhorar.
pub async fn run_fresh_reader_job(
    job: FreshReaderJob,
    cancel: CancellationToken,
) -> Result<String, FreshReaderError> {
    let (profiles, _labels) = resolve_profiles_and_labels(job.profiles, &job.clis, job.allow_env);
    let selected = candidates(&profiles, job.preferred.as_deref(), job.fallback);
    if selected.is_empty() {
        return Err(FreshReaderError::NoProvider);
    }
    let env = EnvKeyFallback::new(job.allow_env);
    let mut chain = Vec::with_capacity(selected.len());
    for profile in selected {
        if cancel.is_cancelled() {
            return Err(FreshReaderError::Cancelled);
        }
        let key = resolve_key(
            &profile,
            |k| job.backend.secrets.get(k).ok().flatten(),
            |v| env.get(v),
            job.allow_env,
        )
        .key;
        chain.push(ChainProfile { profile, key });
    }
    let completer = job
        .backend
        .http_client()
        .map(DefaultCompleter::with_client)
        .map_err(|e| FreshReaderError::Provider(e.message))?;
    let (system, user) =
        promptlens_core::eval_judge::fresh_reader_prompt_for(&job.candidate, job.lang);
    let req = promptlens_core::fallback::CompletionRequest {
        system: system.to_string(),
        user,
        ..Default::default()
    };
    let opts = build_chain_options(job.timeout_s, job.fallback_on);
    let outcome =
        promptlens_core::fallback::run_chain(&chain, &completer, &req, &opts, &cancel, None, None)
            .await;
    match outcome.result {
        Ok(out) => {
            let text = out.text.trim().to_string();
            if text.is_empty() {
                Err(FreshReaderError::EmptyResponse)
            } else {
                Ok(text)
            }
        }
        Err(err) => {
            if cancel.is_cancelled() {
                Err(FreshReaderError::Cancelled)
            } else {
                Err(FreshReaderError::Provider(err.message))
            }
        }
    }
}

/// Resultado de `test_connection`: latência, catálogo de modelos e flag quando o catálogo online
/// foi ignorado por `prefs.online_models == false` em um provedor remoto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionTestResult {
    pub ms: u64,
    pub models: Vec<ModelInfo>,
    pub online_models_skipped: bool,
}

/// Especificação individual de um slot na comparação A/B (modelo, estilo e estrutura).
#[derive(Debug, Clone)]
pub struct AbSlotSpec {
    pub profile_id: String,
    pub style: Style,
    pub structure: Option<Structure>,
}

/// Trabalho compartilhado para comparação A/B: coleta/mascara entradas uma única vez antes de
/// disparar Slot A e Slot B em paralelo.
pub struct AbRunJob {
    pub backend: Arc<Backend>,
    pub prompt: String,
    pub context: ContextBlock,
    pub slot_a: AbSlotSpec,
    pub slot_b: AbSlotSpec,
    pub target: OptimizationTarget,
    pub agent: Option<String>,
    pub output_language: String,
    pub custom_instructions: String,
    pub rules: Vec<String>,
    pub skill_directive: Option<String>,
    pub swarm_directive: Option<String>,
    pub attachments: Vec<SavedAttachment>,
    pub mask_secrets: bool,
    pub profiles: Vec<Profile>,
    pub clis: Vec<DetectedCli>,
    pub fallback_on: FallbackOn,
    pub timeout_s: u64,
    pub allow_env: bool,
}

/// Modelo interno já mascarado para reconstruir `EnhanceInput` de um slot A/B em retries
/// quando a lista de imagens efetivas muda (ex.: upgrade de `None` para `Data`/`File` ou downgrade).
struct PreparedAbInputTemplate {
    context: ContextBlock,
    target: OptimizationTarget,
    agent: Option<String>,
    output_language: String,
    custom_instructions: String,
    rules: Vec<String>,
    skill_directive: Option<String>,
    swarm_directive: Option<String>,
    other_files: Vec<String>,
    slot_a_style: Style,
    slot_a_structure: Option<Structure>,
    slot_b_style: Style,
    slot_b_structure: Option<Structure>,
}

impl PreparedAbInputTemplate {
    fn build_input(
        &self,
        sent_prompt: &str,
        use_slot_b: bool,
        images: &[AttachedImage],
    ) -> EnhanceInput {
        let (style, structure) = if use_slot_b {
            (self.slot_b_style, self.slot_b_structure.clone())
        } else {
            (self.slot_a_style, self.slot_a_structure.clone())
        };
        let mut params = EnhanceParams::new(sent_prompt, &self.context);
        params.target = self.target;
        params.style = style;
        params.structure = structure;
        params.agent = self.agent.as_deref();
        params.output_language = &self.output_language;
        params.custom_instructions = &self.custom_instructions;
        params.rules = self.rules.clone();
        params.skill_directive = self.skill_directive.as_deref();
        params.swarm_directive = self.swarm_directive.as_deref();
        params.images = images;
        params.other_files = &self.other_files;
        build_enhance_input(&params)
    }
}

/// Entradas preparadas uma única vez para os dois slots A/B.
pub struct PreparedAbJob {
    pub backend: Arc<Backend>,
    pub input_a: EnhanceInput,
    pub input_b: EnhanceInput,
    pub attached: Attachments,
    pub attachments: Vec<SavedAttachment>,
    pub chain_a: Vec<ChainProfile>,
    pub chain_b: Vec<ChainProfile>,
    pub labels: HashMap<String, String>,
    pub prompt_secrets: usize,
    pub sent_prompt: String,
    pub redactions: Vec<RedactionGroup>,
    pub redacted_files: Vec<Arc<RedactedFileGuard>>,
    pub dropped_attachments: Vec<DroppedAttachment>,
    pub timeout_s: u64,
    pub fallback_on: FallbackOn,
    prepared_image_data: bool,
    prepared_image_files: bool,
    base_dropped_attachments: Vec<DroppedAttachment>,
    input_template: PreparedAbInputTemplate,
}

impl std::fmt::Debug for PreparedAbJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedAbJob")
            .field("chain_a_len", &self.chain_a.len())
            .field("chain_b_len", &self.chain_b.len())
            .field("prompt_secrets", &self.prompt_secrets)
            .field("timeout_s", &self.timeout_s)
            .field("fallback_on", &self.fallback_on)
            .finish_non_exhaustive()
    }
}

/// Prepara contexto, mascaramento de segredos, anexos e credenciais uma única vez para A/B.
pub async fn prepare_ab_job(
    job: AbRunJob,
    cancel: CancellationToken,
) -> Result<PreparedAbJob, Box<RunOutcome>> {
    let (profiles, labels) = resolve_profiles_and_labels(job.profiles, &job.clis, job.allow_env);

    let text_inputs = OwnedTextInputs {
        prompt: job.prompt,
        prior_result: None,
        refinement: None,
        rules: job.rules,
        structure: None,
        custom_instructions: job.custom_instructions,
    };
    let mask_secrets = job.mask_secrets;
    let profile_a = job.slot_a.profile_id;
    let profile_b = job.slot_b.profile_id;
    let backend_for_keys = job.backend.clone();
    let allow_env = job.allow_env;
    let cancel_for_keys = cancel.clone();
    let PreparedStage {
        chains: (chain_a, chain_b),
        mut prepared,
        attached,
        images,
        labels,
        wants_data,
        wants_files,
        base_dropped_attachments,
    } = prepare_stage(
        text_inputs,
        &job.attachments,
        mask_secrets,
        0,
        labels,
        &cancel,
        move || {
            let env = EnvKeyFallback::new(allow_env);
            let chain_a = resolve_single_profile_chain(
                &profiles,
                &profile_a,
                &backend_for_keys,
                &env,
                allow_env,
                &cancel_for_keys,
            );
            let chain_b = if profile_b == profile_a {
                chain_a.clone()
            } else {
                resolve_single_profile_chain(
                    &profiles,
                    &profile_b,
                    &backend_for_keys,
                    &env,
                    allow_env,
                    &cancel_for_keys,
                )
            };
            (chain_a, chain_b)
        },
    )
    .await?;

    let (structure_a, structure_b, struct_secrets, struct_entries) =
        redact_ab_structures(job.slot_a.structure, job.slot_b.structure, mask_secrets);
    if !struct_entries.is_empty() {
        prepared.total_secrets += struct_secrets;
        prepared.redactions.push(RedactionGroup {
            source: RedactionSource::Structure,
            entries: struct_entries,
        });
    }

    let input_template = PreparedAbInputTemplate {
        context: job.context,
        target: job.target,
        agent: job.agent,
        output_language: job.output_language,
        custom_instructions: prepared.custom_instructions,
        rules: prepared.rules,
        skill_directive: job.skill_directive,
        swarm_directive: job.swarm_directive,
        other_files: prepared.other_files,
        slot_a_style: job.slot_a.style,
        slot_a_structure: structure_a,
        slot_b_style: job.slot_b.style,
        slot_b_structure: structure_b,
    };
    let input_a = input_template.build_input(&prepared.prompt, false, &images);
    let input_b = input_template.build_input(&prepared.prompt, true, &images);

    let redacted_files = prepared
        .redacted_files
        .into_iter()
        .filter_map(RedactedAttachment::into_guard)
        .map(Arc::new)
        .collect();

    Ok(PreparedAbJob {
        backend: job.backend,
        input_a,
        input_b,
        attached,
        attachments: job.attachments,
        chain_a,
        chain_b,
        labels,
        prompt_secrets: prepared.total_secrets,
        sent_prompt: prepared.prompt,
        redactions: prepared.redactions,
        redacted_files,
        dropped_attachments: prepared.dropped_attachments,
        timeout_s: job.timeout_s,
        fallback_on: job.fallback_on,
        prepared_image_data: wants_data,
        prepared_image_files: wants_files,
        base_dropped_attachments,
        input_template,
    })
}

/// Resolve a cadeia de credenciais de um único perfil A/B em segundo plano (sem recoletar contexto).
pub async fn resolve_ab_slot_chain(
    backend: Arc<Backend>,
    profiles: Vec<Profile>,
    clis: Vec<DetectedCli>,
    target_profile_id: String,
    allow_env: bool,
    cancel: CancellationToken,
) -> (Vec<ChainProfile>, HashMap<String, String>) {
    let runtime = promptlens_core::runtime::shared();
    runtime
        .spawn_blocking(move || {
            let (profiles, labels) = resolve_profiles_and_labels(profiles, &clis, allow_env);
            let env = EnvKeyFallback::new(allow_env);
            let chain = resolve_single_profile_chain(
                &profiles,
                &target_profile_id,
                &backend,
                &env,
                allow_env,
                &cancel,
            );
            (chain, labels)
        })
        .await
        .unwrap_or_default()
}

/// Executa um único slot (Slot A ou Slot B) usando o [`PreparedAbJob`] compartilhado.
pub async fn run_ab_slot(
    prepared: Arc<PreparedAbJob>,
    use_slot_b: bool,
    cancel: CancellationToken,
    stream: Option<StreamSender>,
) -> RunOutcome {
    let chain = if use_slot_b {
        &prepared.chain_b
    } else {
        &prepared.chain_a
    };
    run_ab_slot_with_chain(
        &prepared,
        use_slot_b,
        chain,
        None,
        prepared.timeout_s,
        prepared.fallback_on,
        cancel,
        stream,
    )
    .await
}

enum SlotExecutionPayload<'a> {
    Cached {
        input: &'a EnhanceInput,
        attached: &'a Attachments,
        dropped_attachments: &'a [DroppedAttachment],
    },
    Prepared {
        input: Box<EnhanceInput>,
        attached: Attachments,
        dropped_attachments: Vec<DroppedAttachment>,
    },
}

impl<'a> SlotExecutionPayload<'a> {
    fn input(&self) -> &EnhanceInput {
        match self {
            Self::Cached { input, .. } => input,
            Self::Prepared { input, .. } => input,
        }
    }

    fn attached(&self) -> &Attachments {
        match self {
            Self::Cached { attached, .. } => attached,
            Self::Prepared { attached, .. } => attached,
        }
    }

    fn into_dropped_attachments(self) -> Vec<DroppedAttachment> {
        match self {
            Self::Cached {
                dropped_attachments,
                ..
            } => dropped_attachments.to_vec(),
            Self::Prepared {
                dropped_attachments,
                ..
            } => dropped_attachments,
        }
    }
}

async fn resolve_ab_slot_payload<'a>(
    prepared: &'a PreparedAbJob,
    use_slot_b: bool,
    chain: &[ChainProfile],
    cancel: &CancellationToken,
) -> Option<SlotExecutionPayload<'a>> {
    let base_input = if use_slot_b {
        &prepared.input_b
    } else {
        &prepared.input_a
    };
    let has_images = prepared.attachments.iter().any(SavedAttachment::is_image);
    if !has_images || chain.is_empty() {
        return Some(SlotExecutionPayload::Cached {
            input: base_input,
            attached: &prepared.attached,
            dropped_attachments: &prepared.dropped_attachments,
        });
    }

    let wants_data = chain
        .iter()
        .any(|c| image_support(&c.profile) == ImageSupport::Data);
    let wants_files = chain
        .iter()
        .any(|c| image_support(&c.profile) == ImageSupport::File);

    let cache_satisfies_chain = if wants_data || wants_files {
        (!wants_data || prepared.prepared_image_data)
            && (!wants_files || prepared.prepared_image_files)
    } else {
        !prepared.prepared_image_data && !prepared.prepared_image_files
    };
    if cache_satisfies_chain {
        return Some(SlotExecutionPayload::Cached {
            input: base_input,
            attached: &prepared.attached,
            dropped_attachments: &prepared.dropped_attachments,
        });
    }

    let (attached, images, dropped_images) =
        prepare_images(&prepared.attachments, wants_data, wants_files, cancel).await?;
    let mut dropped_attachments = prepared.base_dropped_attachments.clone();
    dropped_attachments.extend(dropped_images);
    let input = prepared
        .input_template
        .build_input(&prepared.sent_prompt, use_slot_b, &images);

    Some(SlotExecutionPayload::Prepared {
        input: Box::new(input),
        attached,
        dropped_attachments,
    })
}

/// Executa um único slot A/B com cadeia, timeout e rótulos resolvidos para retry ou troca de modelo.
#[expect(
    clippy::too_many_arguments,
    reason = "Executa um slot A/B individual com entrada preparada, cadeia resolvida, timeout e canal de streaming."
)]
pub async fn run_ab_slot_with_chain(
    prepared: &PreparedAbJob,
    use_slot_b: bool,
    chain: &[ChainProfile],
    labels_override: Option<&HashMap<String, String>>,
    timeout_s: u64,
    fallback_on: FallbackOn,
    cancel: CancellationToken,
    stream: Option<StreamSender>,
) -> RunOutcome {
    if cancel.is_cancelled() {
        return RunOutcome {
            result: Err(EnhanceError {
                error: LlmError::new(ErrorCode::Cancelled, "error.cancelled"),
                attempts: Vec::new(),
            }),
            labels: labels_override.unwrap_or(&prepared.labels).clone(),
            prompt_secrets: prepared.prompt_secrets,
            sent_prompt: prepared.sent_prompt.clone(),
            redactions: prepared.redactions.clone(),
            redacted_files: Vec::new(),
            telemetry: None,
            dropped_attachments: prepared.dropped_attachments.clone(),
            fidelity_context: None,
        };
    }

    let completer = match prepared
        .backend
        .http_client()
        .map(DefaultCompleter::with_client)
    {
        Ok(completer) => completer,
        Err(error) => {
            return RunOutcome {
                result: Err(EnhanceError {
                    error,
                    attempts: Vec::new(),
                }),
                labels: labels_override.unwrap_or(&prepared.labels).clone(),
                prompt_secrets: prepared.prompt_secrets,
                sent_prompt: prepared.sent_prompt.clone(),
                redactions: prepared.redactions.clone(),
                redacted_files: Vec::new(),
                telemetry: None,
                dropped_attachments: prepared.dropped_attachments.clone(),
                fidelity_context: None,
            };
        }
    };

    run_ab_slot_with_completer(
        prepared,
        use_slot_b,
        chain,
        &completer,
        labels_override,
        timeout_s,
        fallback_on,
        cancel,
        stream,
    )
    .await
}

#[expect(
    clippy::too_many_arguments,
    reason = "Executa um slot A/B individual com completer injetável para testes e execução real."
)]
async fn run_ab_slot_with_completer(
    prepared: &PreparedAbJob,
    use_slot_b: bool,
    chain: &[ChainProfile],
    completer: &dyn promptlens_core::fallback::Completer,
    labels_override: Option<&HashMap<String, String>>,
    timeout_s: u64,
    fallback_on: FallbackOn,
    cancel: CancellationToken,
    stream: Option<StreamSender>,
) -> RunOutcome {
    let (result, updated_telemetry, dropped_attachments) = if cancel.is_cancelled() {
        (
            Err(EnhanceError {
                error: LlmError::new(ErrorCode::Cancelled, "error.cancelled"),
                attempts: Vec::new(),
            }),
            None,
            prepared.dropped_attachments.clone(),
        )
    } else if let Some(payload) =
        resolve_ab_slot_payload(prepared, use_slot_b, chain, &cancel).await
    {
        let (result, snapshot) = execute_enhance_chain_with_completer(
            &prepared.backend,
            payload.input(),
            chain,
            completer,
            payload.attached(),
            ChainExecOptions {
                timeout_s,
                fallback_on,
            },
            &cancel,
            stream.as_ref(),
        )
        .await;
        (result, snapshot, payload.into_dropped_attachments())
    } else {
        (
            Err(EnhanceError {
                error: LlmError::new(ErrorCode::Cancelled, "error.cancelled"),
                attempts: Vec::new(),
            }),
            None,
            prepared.dropped_attachments.clone(),
        )
    };

    let redacted_files = if result.is_ok() {
        prepared.redacted_files.clone()
    } else {
        Vec::new()
    };

    RunOutcome {
        result,
        labels: labels_override.unwrap_or(&prepared.labels).clone(),
        prompt_secrets: prepared.prompt_secrets,
        sent_prompt: prepared.sent_prompt.clone(),
        redactions: prepared.redactions.clone(),
        redacted_files,
        telemetry: updated_telemetry,
        dropped_attachments,
        fidelity_context: None,
    }
}

/// `Testar conexão`: CLIs executam uma sonda real de autenticação (timeout de 45 s); APIs listam
/// os modelos do provedor quando `online_models` está ativo ou a URL é local (`is_local_url`).
pub async fn test_connection(
    backend: Arc<Backend>,
    profile: Profile,
    key_override: Option<String>,
    allow_env: bool,
    allow_saved_secret: bool,
    online_models: bool,
    cancel: CancellationToken,
) -> Result<ConnectionTestResult, LlmError> {
    if cancel.is_cancelled() {
        return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
    }
    let started = Instant::now();
    if profile.provider == ProviderKind::Cli {
        let kind = CliKind::from_preset(&profile.preset)
            .ok_or_else(|| LlmError::new(ErrorCode::InvalidParams, "error.not_cli_profile"))?;
        let executable = promptlens_core::runtime::race_cancel(
            &cancel,
            resolve_executable_async(kind, profile.command.clone()),
        )
        .await
        .ok_or_else(|| LlmError::new(ErrorCode::Cancelled, "error.cancelled"))?
        .ok_or_else(|| LlmError::new(ErrorCode::ActionFailed, "error.cli_not_found"))?;
        probe_cli_auth(
            kind,
            executable,
            effective_model(&profile),
            profile.custom_args.clone(),
            &cancel,
        )
        .await?;
        return Ok(ConnectionTestResult {
            ms: started.elapsed().as_millis() as u64,
            models: Vec::new(),
            online_models_skipped: false,
        });
    }
    let base_url = effective_base_url(&profile);
    if !online_models && !is_local_url(&base_url) {
        return Ok(ConnectionTestResult {
            ms: started.elapsed().as_millis() as u64,
            models: Vec::new(),
            online_models_skipped: true,
        });
    }
    let key = match key_override.filter(|k| !k.trim().is_empty()) {
        Some(k) => Some(k),
        None => {
            let backend_for_key = Arc::clone(&backend);
            let profile_for_key = profile.clone();
            let key_task = promptlens_core::runtime::shared().spawn_blocking(move || {
                let env = EnvKeyFallback::new(allow_env);
                resolve_key(
                    &profile_for_key,
                    |k| {
                        if allow_saved_secret {
                            backend_for_key.secrets.get(k).ok().flatten()
                        } else {
                            None
                        }
                    },
                    |v| env.get(v),
                    allow_env,
                )
                .key
            });
            promptlens_core::runtime::race_cancel(&cancel, key_task)
                .await
                .ok_or_else(|| LlmError::new(ErrorCode::Cancelled, "error.cancelled"))?
                .map_err(|e| {
                    LlmError::new(ErrorCode::ActionFailed, "error.network")
                        .with_detail(e.to_string())
                })?
        }
    };
    let cfg = ApiConfig::from_profile(&profile, key);
    let client = backend.http_client()?;
    let models = promptlens_core::runtime::race_cancel(
        &cancel,
        fetch_models(&client, &cfg, Duration::from_secs(15)),
    )
    .await
    .ok_or_else(|| LlmError::new(ErrorCode::Cancelled, "error.cancelled"))??;
    Ok(ConnectionTestResult {
        ms: started.elapsed().as_millis() as u64,
        models,
        online_models_skipped: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use promptlens_core::attachments::{AttachmentKind, SavedAttachment};

    #[test]
    fn non_utf8_attachments_are_never_sent_unmasked() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-enc-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let secret = "sk-proj-abcdef1234567890abcdef123456";
        let text = format!("OPENAI_API_KEY={secret}\n");
        let mut latin1 = b"caf\xe9\n".to_vec();
        latin1.extend_from_slice(text.as_bytes());
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        for (name, bytes) in [("latin1.env", latin1), ("utf16.log", utf16)] {
            let path = dir.join(name);
            std::fs::write(&path, &bytes).unwrap();
            let attachments = [SavedAttachment {
                path: path.clone(),
                name: name.into(),
                bytes: bytes.len() as u64,
                kind: AttachmentKind::Text,
            }];
            let prepared = prepare_inputs("p", &[], None, "", &attachments, true);
            assert_eq!(prepared.total_secrets, 1, "{name}");
            let sent = std::fs::read_to_string(&prepared.other_files[0]).unwrap();
            assert!(!sent.contains(secret), "{name}");
        }
        // Anexo ilegível não vai adiante sem máscara e é registrado em dropped_attachments.
        let missing = [SavedAttachment {
            path: dir.join("gone.txt"),
            name: "gone.txt".into(),
            bytes: 1,
            kind: AttachmentKind::Text,
        }];
        let prepared = prepare_inputs("p", &[], None, "", &missing, true);
        assert!(prepared.other_files.is_empty());
        assert_eq!(prepared.dropped_attachments.len(), 1);
        assert_eq!(prepared.dropped_attachments[0].name, "gone.txt");
        assert_eq!(
            prepared.dropped_attachments[0].reason,
            DroppedAttachmentReason::NotFound
        );
        let outcome = promptlens_core::runtime::shared().block_on(finish_outcome(
            Ok(EnhanceOutput {
                text: "enhanced".into(),
                profile_id: None,
                model: None,
                ms: 5,
                bypassed: false,
                truncated: false,
                attempts: Vec::new(),
            }),
            HashMap::new(),
            prepared,
            None,
        ));
        assert_eq!(outcome.dropped_attachments.len(), 1);
        assert_eq!(outcome.dropped_attachments[0].name, "gone.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_image_load_populates_dropped_attachments_and_omits_phantom_metadata() {
        use promptlens_core::attachments::ImageType;

        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-img-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let valid_path = dir.join("ok.png");
        let png_bytes: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00];
        std::fs::write(&valid_path, png_bytes).unwrap();
        let missing_path = dir.join("missing.png");

        let attachments = vec![
            SavedAttachment {
                path: valid_path.clone(),
                name: "ok.png".into(),
                bytes: png_bytes.len() as u64,
                kind: AttachmentKind::Image(ImageType::Png),
            },
            SavedAttachment {
                path: missing_path,
                name: "missing.png".into(),
                bytes: 42,
                kind: AttachmentKind::Image(ImageType::Png),
            },
        ];

        let cancel = CancellationToken::new();
        let (attached, images, dropped) = promptlens_core::runtime::shared()
            .block_on(prepare_images(&attachments, true, true, &cancel))
            .expect("not cancelled");

        assert_eq!(attached.images.len(), 1);
        assert_eq!(attached.image_paths.len(), 1);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].name, "ok.png");
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].name, "missing.png");
        assert_eq!(dropped[0].reason, DroppedAttachmentReason::NotFound);

        let ctx = ContextBlock::default();
        let mut params = EnhanceParams::new("improve this", &ctx);
        params.images = &images;
        let built = build_enhance_input(&params);
        assert!(built.user.contains("ok.png"));
        assert!(!built.user.contains("missing.png"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsupported_chain_drops_images_without_phantom_metadata() {
        use crate::i18n::Lang;
        use promptlens_core::attachments::ImageType;

        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-noimg-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let img_path = dir.join("screen.png");
        let png_bytes: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00];
        std::fs::write(&img_path, png_bytes).unwrap();

        let attachments = vec![SavedAttachment {
            path: img_path,
            name: "screen.png".into(),
            bytes: png_bytes.len() as u64,
            kind: AttachmentKind::Image(ImageType::Png),
        }];

        let cancel = CancellationToken::new();
        let (attached, images, dropped) = promptlens_core::runtime::shared()
            .block_on(prepare_images(&attachments, false, false, &cancel))
            .expect("not cancelled");

        assert!(attached.images.is_empty());
        assert!(attached.image_paths.is_empty());
        assert!(images.is_empty());
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].name, "screen.png");
        assert_eq!(
            dropped[0].reason,
            DroppedAttachmentReason::ModelUnsupportedImage
        );

        let pt = summarize_dropped_attachments(Lang::PtBr, &dropped).unwrap();
        let en = summarize_dropped_attachments(Lang::En, &dropped).unwrap();
        assert!(pt.contains("screen.png"));
        assert!(pt.contains("modelo não suporta imagens"));
        assert!(en.contains("screen.png"));
        assert!(en.contains("model does not support images"));
        assert!(!dropped[0].reason.hint(Lang::PtBr).is_empty());
        assert!(!dropped[0].reason.hint(Lang::En).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_inputs_masks_all_channels_when_enabled() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-test-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file_path = dir.join("creds.txt");
        let file_secret = "OPENAI_API_KEY=sk-proj-abcdef1234567890abcdef123456";
        std::fs::write(&file_path, file_secret).unwrap();

        let prompt = "Check sk-proj-11223344556677889900aabbccdd";
        let rules = vec!["Use ghp_a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8".to_string()];
        let structure = Structure {
            id: "custom".into(),
            label: "Spec sk-proj-99887766554433221100ffeeddcc".into(),
            sections: vec!["Auth: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9".into()],
        };
        let custom = "Header: sk-ant-api03-abcdef1234567890abcdef12";
        let attachments = vec![SavedAttachment {
            path: file_path.clone(),
            name: "creds.txt".into(),
            bytes: file_secret.len() as u64,
            kind: AttachmentKind::Text,
        }];

        let prepared = prepare_inputs(prompt, &rules, Some(&structure), custom, &attachments, true);
        assert!(prepared.prompt.contains("[REDACTED_"));
        assert!(!prepared.prompt.contains("11223344556677889900"));
        assert!(prepared.rules[0].contains("[REDACTED_GITHUB_TOKEN"));
        assert!(!prepared.rules[0].contains("a1b2c3d4e5f6g7h8"));
        let st = prepared.structure.as_ref().unwrap();
        assert!(st.label.contains("[REDACTED_"));
        assert!(st.sections[0].contains("[REDACTED_BEARER_TOKEN"));
        assert!(prepared.custom_instructions.contains("[REDACTED_"));
        assert_eq!(prepared.other_files.len(), 1);
        assert_ne!(prepared.other_files[0], file_path.to_string_lossy());
        let redacted_disk = std::fs::read_to_string(&prepared.other_files[0]).unwrap();
        assert!(redacted_disk.contains("[REDACTED_OPENAI_API_KEY]"));
        assert!(!redacted_disk.contains("abcdef1234567890"));
        assert_eq!(prepared.total_secrets, 6);
        assert_eq!(prepared.redactions.len(), 5);

        // When mask_secrets is false, inputs pass through unmodified
        let unmasked = prepare_inputs(
            prompt,
            &rules,
            Some(&structure),
            custom,
            &attachments,
            false,
        );
        assert_eq!(unmasked.prompt, prompt);
        assert_eq!(unmasked.rules, rules);
        assert_eq!(unmasked.custom_instructions, custom);
        assert_eq!(unmasked.total_secrets, 0);
        assert!(unmasked.redactions.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finish_outcome_keeps_redacted_files_on_ok_and_deletes_on_error_or_cancel() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-guard-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file_path = dir.join("creds.env");
        let file_secret = "OPENAI_API_KEY=sk-proj-abcdef1234567890abcdef123456";
        std::fs::write(&file_path, file_secret).unwrap();
        let attachments = vec![SavedAttachment {
            path: file_path,
            name: "creds.env".into(),
            bytes: file_secret.len() as u64,
            kind: AttachmentKind::Text,
        }];

        let rt = promptlens_core::runtime::shared();

        // Ok outcome transfers guard ownership and keeps the masked file alive until drop.
        let prepared_ok = prepare_inputs("p", &[], None, "", &attachments, true);
        let ok_temp = std::path::PathBuf::from(&prepared_ok.other_files[0]);
        let outcome_ok = rt.block_on(finish_outcome(
            Ok(EnhanceOutput {
                text: "enhanced".into(),
                truncated: false,
                profile_id: None,
                model: None,
                ms: 10,
                bypassed: false,
                attempts: Vec::new(),
            }),
            HashMap::new(),
            prepared_ok,
            None,
        ));
        assert_eq!(outcome_ok.redacted_files.len(), 1);
        assert!(ok_temp.exists());
        drop(outcome_ok);
        assert!(!ok_temp.exists());

        // Err outcome deletes masked files immediately.
        let prepared_err = prepare_inputs("p", &[], None, "", &attachments, true);
        let err_temp = std::path::PathBuf::from(&prepared_err.other_files[0]);
        let outcome_err = rt.block_on(finish_outcome(
            Err(EnhanceError {
                error: LlmError::new(ErrorCode::ActionFailed, "error.network"),
                attempts: Vec::new(),
            }),
            HashMap::new(),
            prepared_err,
            None,
        ));
        assert!(outcome_err.redacted_files.is_empty());
        assert!(!err_temp.exists());

        // Cancelled outcome deletes masked files immediately.
        let prepared_cancel = prepare_inputs("p", &[], None, "", &attachments, true);
        let cancel_temp = std::path::PathBuf::from(&prepared_cancel.other_files[0]);
        let outcome_cancel = rt.block_on(cancelled_outcome(HashMap::new(), prepared_cancel));
        assert!(outcome_cancel.redacted_files.is_empty());
        assert!(!cancel_temp.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_inputs_async_stops_early_when_cancelled() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-cancel-prep-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let secret = concat!("sk-proj-", "abcdef1234567890abcdef123456");
        let file_path = dir.join("creds.env");
        std::fs::write(&file_path, format!("OPENAI_API_KEY={secret}\n")).unwrap();
        let attachments = vec![SavedAttachment {
            path: file_path,
            name: "creds.env".into(),
            bytes: 64,
            kind: AttachmentKind::Text,
        }];

        let runtime = promptlens_core::runtime::shared();
        let cancel = CancellationToken::new();
        cancel.cancel();

        let prompt = format!("Check {secret}");
        let masked = match runtime.block_on(prepare_inputs_async(
            &prompt,
            &[],
            None,
            "",
            &attachments,
            true,
            &cancel,
        )) {
            PrepareOutcome::Cancelled(p) => p,
            PrepareOutcome::Ready(_) => panic!("expected cancelled outcome"),
        };
        assert!(!masked.prompt.contains(secret));
        assert!(masked.other_files.is_empty());
        assert!(masked.redacted_files.is_empty());
        assert!(masked.dropped_attachments.is_empty());

        let unmasked = match runtime.block_on(prepare_inputs_async(
            &prompt,
            &[],
            None,
            "",
            &attachments,
            false,
            &cancel,
        )) {
            PrepareOutcome::Cancelled(p) => p,
            PrepareOutcome::Ready(_) => panic!("expected cancelled outcome"),
        };
        assert_eq!(unmasked.prompt, prompt);
        assert!(unmasked.other_files.is_empty());
        assert!(unmasked.dropped_attachments.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_images_loads_in_parallel_and_preserves_order() {
        use promptlens_core::attachments::ImageType;

        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-img-order-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let png_a: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x01];
        let png_b: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x02];
        let path_a = dir.join("img_a.png");
        let path_b = dir.join("img_b.png");
        let note_path = dir.join("note.txt");
        std::fs::write(&path_a, png_a).unwrap();
        std::fs::write(&path_b, png_b).unwrap();
        std::fs::write(&note_path, b"hello").unwrap();

        let attachments = vec![
            SavedAttachment {
                path: path_a.clone(),
                name: "img_a.png".into(),
                bytes: png_a.len() as u64,
                kind: AttachmentKind::Image(ImageType::Png),
            },
            SavedAttachment {
                path: dir.join("missing_1.png"),
                name: "missing_1.png".into(),
                bytes: 10,
                kind: AttachmentKind::Image(ImageType::Png),
            },
            SavedAttachment {
                path: note_path,
                name: "note.txt".into(),
                bytes: 5,
                kind: AttachmentKind::Text,
            },
            SavedAttachment {
                path: path_b.clone(),
                name: "img_b.png".into(),
                bytes: png_b.len() as u64,
                kind: AttachmentKind::Image(ImageType::Png),
            },
            SavedAttachment {
                path: dir.join("missing_2.png"),
                name: "missing_2.png".into(),
                bytes: 20,
                kind: AttachmentKind::Image(ImageType::Png),
            },
        ];

        let runtime = promptlens_core::runtime::shared();
        let cancel = CancellationToken::new();

        let (attached, images, dropped) = runtime
            .block_on(prepare_images(&attachments, true, true, &cancel))
            .expect("not cancelled");
        assert_eq!(attached.images.len(), 2);
        assert_ne!(attached.images[0].base64, attached.images[1].base64);
        assert_eq!(
            attached.image_paths,
            vec![
                path_a.to_string_lossy().into_owned(),
                path_b.to_string_lossy().into_owned(),
            ]
        );
        assert_eq!(
            images.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(),
            vec!["img_a.png", "img_b.png"]
        );
        assert_eq!(
            dropped.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            vec!["missing_1.png", "missing_2.png"]
        );

        let (attached_meta, images_meta, dropped_meta) = runtime
            .block_on(prepare_images(&attachments, false, true, &cancel))
            .expect("not cancelled");
        assert!(attached_meta.images.is_empty());
        assert_eq!(attached_meta.image_paths, attached.image_paths);
        assert_eq!(
            images_meta
                .iter()
                .map(|i| i.name.as_str())
                .collect::<Vec<_>>(),
            vec!["img_a.png", "img_b.png"]
        );
        assert_eq!(
            dropped_meta
                .iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>(),
            vec!["missing_1.png", "missing_2.png"]
        );

        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(
            runtime
                .block_on(prepare_images(&attachments, true, true, &cancelled))
                .is_none()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_job_does_not_block_shared_runtime_workers() {
        use promptlens_core::storage::Storage;

        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-nonblock-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let storage = Storage::open(dir.join("storage")).unwrap();
        let backend = Backend::for_test(storage);

        let secret = concat!("sk-proj-", "11223344556677889900aabbccdd");
        let mut large_text = String::with_capacity(2 * 1024 * 1024);
        for i in 0..20_000 {
            large_text.push_str("line ");
            large_text.push_str(&i.to_string());
            large_text.push_str(" payload without secrets padding text\n");
        }
        large_text.push_str("OPENAI_API_KEY=");
        large_text.push_str(secret);
        large_text.push('\n');

        let large_path = dir.join("large.log");
        std::fs::write(&large_path, &large_text).unwrap();
        let attachments = vec![SavedAttachment {
            path: large_path,
            name: "large.log".into(),
            bytes: large_text.len() as u64,
            kind: AttachmentKind::Text,
        }];

        let make_job = |backend: Arc<Backend>, attachments: Vec<SavedAttachment>| RunJob {
            backend,
            prompt: format!("Improve {secret}"),
            prior_result: None,
            refinement: None,
            continuation: false,
            context: ContextBlock::default(),
            target: OptimizationTarget::UserPrompt,
            style: Style::Balanced,
            structure: None,
            agent: None,
            output_language: "en".into(),
            custom_instructions: String::new(),
            rules: Vec::new(),
            attachments,
            mask_secrets: true,
            profiles: Vec::new(),
            clis: Vec::new(),
            preferred: None,
            fallback: false,
            fallback_on: FallbackOn::default(),
            timeout_s: 5,
            allow_env: false,
            skill_directive: None,
            swarm_directive: None,
        };

        let runtime = promptlens_core::runtime::shared();
        let (probe_latency, outcome1, outcome2, cancelled_outcome) = runtime.block_on(async {
            let j1 = runtime.spawn(run_job(
                make_job(backend.clone(), attachments.clone()),
                CancellationToken::new(),
                None,
            ));
            let j2 = runtime.spawn(run_job(
                make_job(backend.clone(), attachments.clone()),
                CancellationToken::new(),
                None,
            ));

            let started = Instant::now();
            let (tx, rx) = async_channel::bounded::<Instant>(1);
            let probe = runtime.spawn(async move {
                let _ = tx.send(Instant::now()).await;
            });
            let probed_at = rx.recv().await.unwrap();
            let _ = probe.await;
            let probe_latency = probed_at.saturating_duration_since(started);

            let o1 = j1.await.unwrap();
            let o2 = j2.await.unwrap();

            let pre_cancel = CancellationToken::new();
            pre_cancel.cancel();
            let o_cancel = run_job(
                make_job(backend.clone(), attachments.clone()),
                pre_cancel,
                None,
            )
            .await;

            (probe_latency, o1, o2, o_cancel)
        });

        // Probe must run on the 2-worker runtime without waiting for blocking input preparation.
        assert!(
            probe_latency < Duration::from_millis(250),
            "shared runtime async probe stalled for {probe_latency:?}"
        );
        assert!(outcome1.result.is_err());
        assert!(outcome1.redacted_files.is_empty());
        assert!(outcome2.result.is_err());
        assert!(outcome2.redacted_files.is_empty());

        let cancel_err = cancelled_outcome.result.unwrap_err();
        assert_eq!(cancel_err.error.code, ErrorCode::Cancelled);
        assert_eq!(cancel_err.error.message, "error.cancelled");
        assert!(!cancelled_outcome.sent_prompt.contains(secret));
        assert!(cancelled_outcome.redacted_files.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_inputs_async_keeps_shared_runtime_responsive_and_cleans_up_on_cancel() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-async-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let mut payload = "benign log line without secrets\n".repeat(160_000);
        payload.push_str("OPENAI_API_KEY=sk-proj-abcdef1234567890abcdef123456\n");
        let large_a = dir.join("large-a.log");
        let large_b = dir.join("large-b.log");
        std::fs::write(&large_a, &payload).unwrap();
        std::fs::write(&large_b, &payload).unwrap();

        let attachments = vec![
            SavedAttachment {
                path: large_a,
                name: "large-a.log".into(),
                bytes: payload.len() as u64,
                kind: AttachmentKind::Text,
            },
            SavedAttachment {
                path: large_b,
                name: "large-b.log".into(),
                bytes: payload.len() as u64,
                kind: AttachmentKind::Text,
            },
        ];

        let rt = promptlens_core::runtime::shared();

        // 1. Verify two concurrent redaction jobs do not starve the 2-worker shared runtime.
        let (tx, rx) = async_channel::unbounded::<Instant>();
        let stop_ticker = Arc::new(AtomicBool::new(false));
        let stop_for_thread = Arc::clone(&stop_ticker);
        let ticker = std::thread::spawn(move || {
            for _ in 0..200 {
                if stop_for_thread.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
                if tx.send_blocking(Instant::now()).is_err() {
                    break;
                }
            }
        });

        let peak_jitter = rt.block_on(async {
            let max_jitter = Arc::new(Mutex::new(Duration::ZERO));
            let jitter_ref = Arc::clone(&max_jitter);
            let watcher = rt.spawn(async move {
                while let Ok(sent_at) = rx.recv().await {
                    let delay = sent_at.elapsed();
                    let mut peak = jitter_ref.lock().unwrap();
                    if delay > *peak {
                        *peak = delay;
                    }
                }
            });

            let cancel = CancellationToken::new();
            let a1 = attachments.clone();
            let a2 = attachments.clone();
            let c1 = cancel.clone();
            let c2 = cancel.clone();
            let j1 = rt.spawn(async move {
                match prepare_inputs_async("p", &[], None, "", &a1, true, &c1).await {
                    PrepareOutcome::Ready(prepared) => {
                        assert_eq!(prepared.other_files.len(), 2);
                        let paths: Vec<std::path::PathBuf> = prepared
                            .other_files
                            .iter()
                            .map(std::path::PathBuf::from)
                            .collect();
                        cleanup_redacted_files(prepared.redacted_files).await;
                        for p in paths {
                            assert!(!p.exists());
                        }
                    }
                    PrepareOutcome::Cancelled(_) => panic!("unexpected cancellation"),
                }
            });
            let j2 = rt.spawn(async move {
                match prepare_inputs_async("p", &[], None, "", &a2, true, &c2).await {
                    PrepareOutcome::Ready(prepared) => {
                        assert_eq!(prepared.other_files.len(), 2);
                        let paths: Vec<std::path::PathBuf> = prepared
                            .other_files
                            .iter()
                            .map(std::path::PathBuf::from)
                            .collect();
                        cleanup_redacted_files(prepared.redacted_files).await;
                        for p in paths {
                            assert!(!p.exists());
                        }
                    }
                    PrepareOutcome::Cancelled(_) => panic!("unexpected cancellation"),
                }
            });

            j1.await.unwrap();
            j2.await.unwrap();
            stop_ticker.store(true, Ordering::Relaxed);
            let _ = ticker.join();
            watcher.await.unwrap();
            *max_jitter.lock().unwrap()
        });

        assert!(
            peak_jitter < Duration::from_millis(150),
            "2-worker shared runtime starved during prepare_inputs_async: peak jitter {peak_jitter:?}"
        );

        // 2. Verify cancellation during preparation cleans up temp files and returns Cancelled.
        let cancel_now = CancellationToken::new();
        cancel_now.cancel();
        let outcome = rt.block_on(async {
            match prepare_inputs_async("p", &[], None, "", &attachments, true, &cancel_now).await {
                PrepareOutcome::Cancelled(prepared) => {
                    assert!(prepared.redacted_files.is_empty());
                    assert!(prepared.other_files.is_empty());
                    cancelled_outcome(HashMap::new(), prepared).await
                }
                PrepareOutcome::Ready(_) => panic!("expected cancelled outcome"),
            }
        });
        assert!(outcome.redacted_files.is_empty());
        assert!(matches!(
            outcome.result,
            Err(EnhanceError { error, .. }) if error.code == ErrorCode::Cancelled
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_prepared_inputs_removes_created_and_in_flight_temp_files() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-cancel-helper-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let created_src = dir.join("created.txt");
        let in_flight_src = dir.join("in-flight.txt");
        let created_body = format!(
            "GITHUB_TOKEN={}\n",
            concat!("ghp_", "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8")
        );
        let in_flight_body = format!(
            "OPENAI_API_KEY={}\n",
            concat!("sk-proj-", "1111222233334444555566667777")
        );
        std::fs::write(&created_src, &created_body).unwrap();
        std::fs::write(&in_flight_src, &in_flight_body).unwrap();

        let created_att = SavedAttachment {
            path: created_src.clone(),
            name: "created.txt".into(),
            bytes: created_body.len() as u64,
            kind: AttachmentKind::Text,
        };
        let in_flight_att = SavedAttachment {
            path: in_flight_src.clone(),
            name: "in-flight.txt".into(),
            bytes: in_flight_body.len() as u64,
            kind: AttachmentKind::Text,
        };

        let created_redacted = RedactedAttachment::prepare(&created_att).unwrap();
        let created_temp = created_redacted.path.clone();
        assert_ne!(created_temp, created_src);
        assert!(created_temp.exists());

        let in_flight_redacted = RedactedAttachment::prepare(&in_flight_att).unwrap();
        let in_flight_temp = in_flight_redacted.path.clone();
        assert_ne!(in_flight_temp, in_flight_src);
        assert!(in_flight_temp.exists());

        let mut prepared = PreparedInputs::default();
        prepared.record_redacted_attachment(
            &created_att,
            Ok(created_redacted),
            FIDELITY_ATTACHMENT_BUDGET_BYTES,
        );
        assert_eq!(prepared.other_files.len(), 1);
        assert_eq!(prepared.redacted_files.len(), 1);

        let rt = promptlens_core::runtime::shared();
        match rt.block_on(cancel_prepared_inputs(prepared, Some(in_flight_redacted))) {
            PrepareOutcome::Cancelled(cancelled) => {
                assert!(cancelled.other_files.is_empty());
                assert!(cancelled.redacted_files.is_empty());
                assert!(cancelled.fidelity_attachment_texts.is_empty());
                assert_eq!(cancelled.fidelity_attachment_bytes, 0);
                assert_eq!(cancelled.total_secrets, 1);
                assert_eq!(cancelled.redactions.len(), 1);
            }
            PrepareOutcome::Ready(_) => panic!("expected cancelled outcome"),
        }
        assert!(!created_temp.exists());
        assert!(!in_flight_temp.exists());
        assert!(created_src.exists());
        assert!(in_flight_src.exists());

        // Also verify cancelling with no in-flight attachment cleans up already-created files.
        let created_only = RedactedAttachment::prepare(&created_att).unwrap();
        let created_only_temp = created_only.path.clone();
        assert!(created_only_temp.exists());

        let mut prepared_only = PreparedInputs::default();
        prepared_only.record_redacted_attachment(
            &created_att,
            Ok(created_only),
            FIDELITY_ATTACHMENT_BUDGET_BYTES,
        );
        match rt.block_on(cancel_prepared_inputs(prepared_only, None)) {
            PrepareOutcome::Cancelled(cancelled) => {
                assert!(cancelled.other_files.is_empty());
                assert!(cancelled.redacted_files.is_empty());
            }
            PrepareOutcome::Ready(_) => panic!("expected cancelled outcome"),
        }
        assert!(!created_only_temp.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn record_redacted_attachment_matches_between_sync_and_async_callers() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-record-helper-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let secret_token = concat!("ghp_", "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8");
        let secret_path = dir.join("secret.txt");
        let plain_path = dir.join("plain.txt");
        let missing_path = dir.join("missing.txt");
        let secret_body = format!("Auth with {secret_token}\n");
        let plain_body = "no secrets here\n";
        std::fs::write(&secret_path, &secret_body).unwrap();
        std::fs::write(&plain_path, plain_body).unwrap();

        let attachments = vec![
            SavedAttachment {
                path: secret_path.clone(),
                name: "secret.txt".into(),
                bytes: secret_body.len() as u64,
                kind: AttachmentKind::Text,
            },
            SavedAttachment {
                path: plain_path.clone(),
                name: "plain.txt".into(),
                bytes: plain_body.len() as u64,
                kind: AttachmentKind::Text,
            },
            SavedAttachment {
                path: missing_path,
                name: "missing.txt".into(),
                bytes: 0,
                kind: AttachmentKind::Text,
            },
        ];

        let sync_prepared = prepare_inputs_with_refinement(
            OwnedTextInputs {
                prompt: "Inspect attachments".into(),
                prior_result: None,
                refinement: None,
                rules: Vec::new(),
                structure: None,
                custom_instructions: String::new(),
            },
            &attachments,
            true,
        );

        let rt = promptlens_core::runtime::shared();
        let cancel = CancellationToken::new();
        let async_prepared = match rt.block_on(prepare_job_inputs_async(
            OwnedTextInputs {
                prompt: "Inspect attachments".into(),
                prior_result: None,
                refinement: None,
                rules: Vec::new(),
                structure: None,
                custom_instructions: String::new(),
            },
            &attachments,
            true,
            FIDELITY_ATTACHMENT_BUDGET_BYTES,
            &cancel,
        )) {
            PrepareOutcome::Ready(prepared) => prepared,
            PrepareOutcome::Cancelled(_) => panic!("unexpected cancellation"),
        };

        assert_eq!(sync_prepared.total_secrets, 1);
        assert_eq!(sync_prepared.total_secrets, async_prepared.total_secrets);
        assert_eq!(sync_prepared.redactions, async_prepared.redactions);
        assert_eq!(sync_prepared.redactions.len(), 1);
        assert_eq!(
            sync_prepared.redactions[0].source,
            RedactionSource::Attachment("secret.txt".into())
        );
        assert_eq!(
            sync_prepared.dropped_attachments,
            async_prepared.dropped_attachments
        );
        assert_eq!(sync_prepared.dropped_attachments.len(), 1);
        assert_eq!(sync_prepared.dropped_attachments[0].name, "missing.txt");
        assert_eq!(
            sync_prepared.dropped_attachments[0].reason,
            DroppedAttachmentReason::NotFound
        );

        assert_eq!(sync_prepared.other_files.len(), 2);
        assert_eq!(async_prepared.other_files.len(), 2);
        assert_eq!(sync_prepared.redacted_files.len(), 2);
        assert_eq!(async_prepared.redacted_files.len(), 2);

        // First attachment was redacted to a distinct temp file; second kept its original path.
        assert_ne!(
            std::path::PathBuf::from(&sync_prepared.other_files[0]),
            secret_path
        );
        assert_ne!(
            std::path::PathBuf::from(&async_prepared.other_files[0]),
            secret_path
        );
        assert_eq!(
            std::path::PathBuf::from(&sync_prepared.other_files[1]),
            plain_path
        );
        assert_eq!(
            std::path::PathBuf::from(&async_prepared.other_files[1]),
            plain_path
        );

        let sync_masked = std::fs::read_to_string(&sync_prepared.other_files[0]).unwrap();
        let async_masked = std::fs::read_to_string(&async_prepared.other_files[0]).unwrap();
        assert_eq!(sync_masked, async_masked);
        assert!(sync_masked.contains("[REDACTED_GITHUB_TOKEN"));
        assert!(!sync_masked.contains(secret_token));

        rt.block_on(cleanup_redacted_files(sync_prepared.redacted_files));
        rt.block_on(cleanup_redacted_files(async_prepared.redacted_files));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_inputs_masks_prior_result_and_refinement_secrets() {
        let prior_secret = concat!("sk-proj-", "1111222233334444555566667777");
        let refine_secret = concat!("ghp_", "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8");
        let prepared = prepare_inputs_with_refinement(
            OwnedTextInputs {
                prompt: "Fix login timeout".into(),
                prior_result: Some(format!("Use key {prior_secret}")),
                refinement: Some(format!("Auth with {refine_secret}")),
                rules: Vec::new(),
                structure: None,
                custom_instructions: String::new(),
            },
            &[],
            true,
        );
        let prior = prepared.prior_result.as_deref().unwrap();
        let refinement = prepared.refinement.as_deref().unwrap();
        assert!(prior.contains("[REDACTED_"));
        assert!(!prior.contains(prior_secret));
        assert!(refinement.contains("[REDACTED_GITHUB_TOKEN"));
        assert!(!refinement.contains(refine_secret));
        assert_eq!(prepared.total_secrets, 2);
        assert!(
            prepared
                .redactions
                .iter()
                .any(|g| g.source == RedactionSource::PriorResult)
        );
        assert!(
            prepared
                .redactions
                .iter()
                .any(|g| g.source == RedactionSource::Refinement)
        );

        let unmasked = prepare_inputs_with_refinement(
            OwnedTextInputs {
                prompt: "Fix login timeout".into(),
                prior_result: Some(format!("Use key {prior_secret}")),
                refinement: Some(format!("Auth with {refine_secret}")),
                rules: Vec::new(),
                structure: None,
                custom_instructions: String::new(),
            },
            &[],
            false,
        );
        assert_eq!(
            unmasked.prior_result.as_deref(),
            Some(format!("Use key {prior_secret}").as_str())
        );
        assert_eq!(
            unmasked.refinement.as_deref(),
            Some(format!("Auth with {refine_secret}").as_str())
        );
        assert_eq!(unmasked.total_secrets, 0);
    }

    #[test]
    fn prepare_inputs_continuation_attributes_partial_draft_secrets_to_prior_result() {
        let partial_secret = concat!("sk-proj-", "9999888877776666555544443333");
        let prepared = prepare_inputs_with_refinement(
            OwnedTextInputs {
                prompt: "/tdd fix login timeout".into(),
                prior_result: Some(format!("/tdd ## Goal\nUse key {partial_secret}")),
                refinement: None,
                rules: Vec::new(),
                structure: None,
                custom_instructions: String::new(),
            },
            &[],
            true,
        );
        let prior = prepared.prior_result.as_deref().unwrap();
        assert!(prior.contains("[REDACTED_"));
        assert!(!prior.contains(partial_secret));
        assert_eq!(prepared.prompt, "/tdd fix login timeout");
        assert_eq!(prepared.total_secrets, 1);
        assert!(
            prepared
                .redactions
                .iter()
                .any(|g| g.source == RedactionSource::PriorResult)
        );
        assert!(
            !prepared
                .redactions
                .iter()
                .any(|g| g.source == RedactionSource::Prompt)
        );
    }

    #[test]
    fn test_connection_aborts_when_cancelled_before_or_during_fetch_models() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-test-cancel-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let storage = promptlens_core::storage::Storage::open(dir.join("storage")).unwrap();
        let backend = Backend::for_test(storage);
        let rt = promptlens_core::runtime::shared();

        // 1. Pre-cancelled token immediately returns ErrorCode::Cancelled for both API and CLI profiles.
        let pre_cancel = CancellationToken::new();
        pre_cancel.cancel();
        let api_profile = Profile::from_preset("p-api", "anthropic");
        let err = rt
            .block_on(test_connection(
                Arc::clone(&backend),
                api_profile,
                Some("test-key".into()),
                false,
                false,
                true,
                pre_cancel.clone(),
            ))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Cancelled);
        assert_eq!(err.message, "error.cancelled");

        let cli_profile = Profile::from_preset("p-cli", "claude-code");
        let cli_err = rt
            .block_on(test_connection(
                Arc::clone(&backend),
                cli_profile,
                None,
                false,
                false,
                true,
                pre_cancel,
            ))
            .unwrap_err();
        assert_eq!(cli_err.code, ErrorCode::Cancelled);

        // 2. Cancelling while fetch_models is stalled on a slow server aborts promptly.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            if let Ok((_stream, _)) = listener.accept() {
                std::thread::sleep(Duration::from_secs(5));
            }
        });

        let mut slow_profile = Profile::from_preset("p-slow", "custom");
        slow_profile.base_url = format!("http://{addr}/v1");
        slow_profile.model = "local-model".into();

        let live_cancel = CancellationToken::new();
        let cancel_trigger = live_cancel.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            cancel_trigger.cancel();
        });
        let started = Instant::now();
        let err = rt
            .block_on(test_connection(
                backend,
                slow_profile,
                None,
                false,
                false,
                true,
                live_cancel,
            ))
            .unwrap_err();
        canceller.join().unwrap();
        assert_eq!(err.code, ErrorCode::Cancelled);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "test_connection took too long to abort on cancel: {:?}",
            started.elapsed()
        );

        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_connection_skips_remote_fetch_when_online_models_disabled() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-online-gate-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let storage = promptlens_core::storage::Storage::open(dir.join("storage")).unwrap();
        let backend = Backend::for_test(storage);
        let rt = promptlens_core::runtime::shared();

        // Remote OpenAI profile with online_models = false skips fetch_models without network I/O.
        let remote_profile = Profile::from_preset("p-remote", "openai");
        let res = rt
            .block_on(test_connection(
                Arc::clone(&backend),
                remote_profile,
                Some("test-key".into()),
                false,
                false,
                false,
                CancellationToken::new(),
            ))
            .unwrap();
        assert!(res.online_models_skipped);
        assert!(res.models.is_empty());

        // Custom remote HTTPS profile also skips fetch_models when online_models = false.
        let mut custom_remote = Profile::from_preset("p-custom-remote", "custom");
        custom_remote.base_url = "https://nonexistent.invalid/v1".into();
        custom_remote.model = "custom-model".into();
        let res = rt
            .block_on(test_connection(
                Arc::clone(&backend),
                custom_remote,
                Some("test-key".into()),
                false,
                false,
                false,
                CancellationToken::new(),
            ))
            .unwrap();
        assert!(res.online_models_skipped);
        assert!(res.models.is_empty());

        // Local loopback URL still fetches models even when online_models = false, returning >8 models.
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let items: Vec<String> = (1..=12)
                    .map(|i| format!(r#"{{"id":"model-{i:02}"}}"#))
                    .collect();
                let body = format!(r#"{{"data":[{}]}}"#, items.join(","));
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let mut local_profile = Profile::from_preset("p-local", "custom");
        local_profile.base_url = format!("http://{addr}/v1");
        local_profile.model = "model-01".into();
        let local_res = rt
            .block_on(test_connection(
                backend,
                local_profile,
                None,
                false,
                false,
                false,
                CancellationToken::new(),
            ))
            .unwrap();
        server.join().unwrap();
        assert!(!local_res.online_models_skipped);
        assert_eq!(local_res.models.len(), 12);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_ab_job_builds_empty_chain_for_disabled_target_without_fallback() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-ab-disabled-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let storage = promptlens_core::storage::Storage::open(dir.join("storage")).unwrap();
        let backend = Backend::for_test(storage);
        let rt = promptlens_core::runtime::shared();

        let mut enabled_first = Profile::from_preset("p-enabled", "openai");
        enabled_first.enabled = true;
        let mut disabled_target = Profile::from_preset("p-disabled", "anthropic");
        disabled_target.enabled = false;

        let job = AbRunJob {
            backend,
            prompt: "Improve this prompt".into(),
            context: ContextBlock::default(),
            slot_a: AbSlotSpec {
                profile_id: "p-disabled".into(),
                style: Style::Balanced,
                structure: None,
            },
            slot_b: AbSlotSpec {
                profile_id: "p-enabled".into(),
                style: Style::Balanced,
                structure: None,
            },
            target: OptimizationTarget::UserPrompt,
            agent: None,
            output_language: "auto".into(),
            custom_instructions: String::new(),
            rules: Vec::new(),
            skill_directive: None,
            swarm_directive: None,
            attachments: Vec::new(),
            mask_secrets: false,
            profiles: vec![enabled_first, disabled_target],
            clis: Vec::new(),
            fallback_on: FallbackOn::default(),
            timeout_s: 30,
            allow_env: false,
        };

        let prepared = rt
            .block_on(prepare_ab_job(job, CancellationToken::new()))
            .unwrap_or_else(|_| panic!("expected prepare_ab_job to succeed"));

        assert!(
            prepared.chain_a.is_empty(),
            "disabled target must not fall back to list[0]"
        );
        assert_eq!(prepared.chain_b.len(), 1);
        assert_eq!(prepared.chain_b[0].profile.id, "p-enabled");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_ab_job_builds_distinct_slot_inputs_and_merges_structure_redactions_once() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-ab-variants-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let storage = promptlens_core::storage::Storage::open(dir.join("storage")).unwrap();
        let backend = Backend::for_test(storage);
        let rt = promptlens_core::runtime::shared();

        let profile = Profile::from_preset("single-model", "openai");
        let struct_a = Structure {
            id: "custom-a".into(),
            label: "Alpha Spec".into(),
            sections: vec![
                "Diagnosis".into(),
                "Token sk-proj-12345678901234567890123456789012".into(),
            ],
        };
        let struct_b = Structure {
            id: "custom-b".into(),
            label: "Beta Spec".into(),
            sections: vec![
                "Contract".into(),
                "Auth ghp_123456789012345678901234567890123456".into(),
            ],
        };

        let job = AbRunJob {
            backend,
            prompt: "Use key sk-ant-api03-1234567890123456789012345678901234567890".into(),
            context: ContextBlock::default(),
            slot_a: AbSlotSpec {
                profile_id: "single-model".into(),
                style: Style::Bugfix,
                structure: Some(struct_a),
            },
            slot_b: AbSlotSpec {
                profile_id: "single-model".into(),
                style: Style::Detailed,
                structure: Some(struct_b),
            },
            target: OptimizationTarget::UserPrompt,
            agent: None,
            output_language: "en".into(),
            custom_instructions: String::new(),
            rules: Vec::new(),
            skill_directive: Some("Active Skill (Manual): Plan".into()),
            swarm_directive: Some("Active Swarm (Manual): Boost".into()),
            attachments: Vec::new(),
            mask_secrets: true,
            profiles: vec![profile],
            clis: Vec::new(),
            fallback_on: FallbackOn::Transient,
            timeout_s: 30,
            allow_env: false,
        };

        let prepared = rt
            .block_on(prepare_ab_job(job, CancellationToken::new()))
            .unwrap_or_else(|_| panic!("prepare_ab_job should succeed"));

        // Same single model profile resolved for both slots.
        assert_eq!(prepared.chain_a.len(), 1);
        assert_eq!(prepared.chain_b.len(), 1);
        assert_eq!(prepared.chain_a[0].profile.id, "single-model");
        assert_eq!(prepared.chain_b[0].profile.id, "single-model");

        // Distinct per-slot inputs reflecting each slot's style and redacted structure,
        // while both slots receive the active Skills + Swarm directives.
        assert_ne!(prepared.input_a.system, prepared.input_b.system);
        assert!(
            prepared
                .input_a
                .system
                .contains("Active Skill (Manual): Plan")
        );
        assert!(
            prepared
                .input_a
                .system
                .contains("Active Swarm (Manual): Boost")
        );
        assert!(
            prepared
                .input_b
                .system
                .contains("Active Skill (Manual): Plan")
        );
        assert!(
            prepared
                .input_b
                .system
                .contains("Active Swarm (Manual): Boost")
        );
        assert!(prepared.input_a.system.contains("Diagnosis"));
        assert!(
            !prepared
                .input_a
                .system
                .contains("sk-proj-12345678901234567890123456789012")
        );
        assert!(prepared.input_b.system.contains("Contract"));
        assert!(
            !prepared
                .input_b
                .system
                .contains("ghp_123456789012345678901234567890123456")
        );

        // Prompt redacted once (1) + Slot A structure (1) + Slot B structure (1) = 3 total secrets.
        assert!(!prepared.sent_prompt.contains("sk-ant-api03-"));
        assert_eq!(prepared.prompt_secrets, 3);
        let prompt_groups = prepared
            .redactions
            .iter()
            .filter(|g| g.source == RedactionSource::Prompt)
            .count();
        let struct_groups = prepared
            .redactions
            .iter()
            .filter(|g| g.source == RedactionSource::Structure)
            .count();
        assert_eq!(prompt_groups, 1);
        assert_eq!(struct_groups, 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_profiles_and_labels_follows_explicit_cli_then_env_fallback_order() {
        let clis = vec![DetectedCli {
            kind: CliKind::ClaudeCode,
            binary: "claude".into(),
            path: "/usr/bin/claude".into(),
        }];
        let fake_env = |var: &str| {
            if var == "OPENAI_API_KEY" {
                Some("sk-test-env-key".to_string())
            } else {
                None
            }
        };

        // 1. Explicit profiles win over detected CLIs and env vars.
        let mut explicit = Profile::from_preset("explicit-1", "anthropic");
        explicit.label = "My Anthropic".into();
        let (profiles, labels) =
            resolve_profiles_and_labels_with(vec![explicit], &clis, true, fake_env);
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, "explicit-1");
        assert_eq!(
            labels.get("explicit-1").map(String::as_str),
            Some("My Anthropic")
        );

        // 2. Empty explicit profiles fall back to detected CLIs before env vars.
        let (cli_profiles, cli_labels) =
            resolve_profiles_and_labels_with(Vec::new(), &clis, true, fake_env);
        assert_eq!(cli_profiles.len(), 1);
        assert_eq!(cli_profiles[0].id, "auto-claude-code");
        assert_eq!(
            cli_labels.get("auto-claude-code"),
            Some(&cli_profiles[0].label)
        );

        // 3. Empty explicit profiles and no CLIs fall back to env_profiles when allow_env is true.
        let (env_resolved, env_labels) =
            resolve_profiles_and_labels_with(Vec::new(), &[], true, fake_env);
        assert!(!env_resolved.is_empty());
        assert!(env_resolved.iter().any(|p| p.preset == "openai"));
        for p in &env_resolved {
            assert_eq!(env_labels.get(&p.id), Some(&p.label));
        }

        // 4. When allow_env is false, env fallback yields no profiles.
        let (no_env_profiles, no_env_labels) =
            resolve_profiles_and_labels_with(Vec::new(), &[], false, fake_env);
        assert!(no_env_profiles.is_empty());
        assert!(no_env_labels.is_empty());
    }

    #[test]
    fn prepare_stage_cleans_up_redacted_temp_files_when_cancelled_during_chain_lookup() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-stage-cancel-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let secret = concat!("sk-proj-", "11223344556677889900aabbccdd");
        let file_path = dir.join("creds.env");
        let body = format!("OPENAI_API_KEY={secret}\n");
        std::fs::write(&file_path, &body).unwrap();
        let attachments = vec![SavedAttachment {
            path: file_path.clone(),
            name: "creds.env".into(),
            bytes: body.len() as u64,
            kind: AttachmentKind::Text,
        }];

        let rt = promptlens_core::runtime::shared();
        let cancel = CancellationToken::new();
        let cancel_trigger = cancel.clone();
        let mut labels = HashMap::new();
        labels.insert("p-1".into(), "Profile 1".into());

        let outcome = rt
            .block_on(prepare_stage::<Vec<ChainProfile>>(
                OwnedTextInputs {
                    prompt: format!("Check {secret}"),
                    prior_result: None,
                    refinement: None,
                    rules: Vec::new(),
                    structure: None,
                    custom_instructions: String::new(),
                },
                &attachments,
                true,
                FIDELITY_ATTACHMENT_BUDGET_BYTES,
                labels,
                &cancel,
                move || {
                    // Let input preparation create a redacted temp file before cancelling.
                    std::thread::sleep(Duration::from_millis(60));
                    cancel_trigger.cancel();
                    Vec::new()
                },
            ))
            .err()
            .expect("expected cancelled RunOutcome");

        let err = outcome.result.unwrap_err();
        assert_eq!(err.error.code, ErrorCode::Cancelled);
        assert_eq!(err.error.message, "error.cancelled");
        assert_eq!(
            outcome.labels.get("p-1").map(String::as_str),
            Some("Profile 1")
        );
        assert!(!outcome.sent_prompt.contains(secret));
        assert!(outcome.redacted_files.is_empty());
        assert!(file_path.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_chain_options_clamps_timeout_to_minimum_five_seconds() {
        for raw in [0, 1, 4, 5] {
            let opts = build_chain_options(raw, FallbackOn::Any);
            assert_eq!(opts.timeout, Duration::from_secs(MIN_ENHANCE_TIMEOUT_SECS));
            assert_eq!(opts.total, None);
            assert_eq!(opts.fallback_on, FallbackOn::Any);
        }

        let opts = build_chain_options(30, FallbackOn::Transient);
        assert_eq!(opts.timeout, Duration::from_secs(30));
        assert_eq!(opts.total, None);
        assert_eq!(opts.fallback_on, FallbackOn::Transient);
    }

    const TEST_PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];

    struct CaptureAbCompleter {
        requests: std::sync::Mutex<Vec<promptlens_core::fallback::CompletionRequest>>,
    }

    impl CaptureAbCompleter {
        fn new() -> Self {
            Self {
                requests: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn take_requests(&self) -> Vec<promptlens_core::fallback::CompletionRequest> {
            std::mem::take(&mut *self.requests.lock().unwrap())
        }
    }

    impl promptlens_core::fallback::Completer for CaptureAbCompleter {
        fn complete<'a>(
            &'a self,
            _profile: &'a Profile,
            _api_key: Option<&'a str>,
            req: &'a promptlens_core::fallback::CompletionRequest,
            _timeout: Duration,
            _cancel: &'a CancellationToken,
            _stream: Option<&'a StreamSender>,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<promptlens_core::fallback::CompletionOutput, LlmError>,
                    > + Send
                    + 'a,
            >,
        > {
            self.requests.lock().unwrap().push(req.clone());
            Box::pin(async move {
                Ok(promptlens_core::fallback::CompletionOutput {
                    text: "Improved prompt".into(),
                    truncated: false,
                })
            })
        }
    }

    fn make_ab_job_with_image(
        backend: Arc<Backend>,
        profile_a: Profile,
        profile_b: Profile,
        png_path: &std::path::Path,
    ) -> AbRunJob {
        AbRunJob {
            backend,
            prompt: "Inspect screenshot".into(),
            context: ContextBlock::default(),
            slot_a: AbSlotSpec {
                profile_id: profile_a.id.clone(),
                style: Style::Balanced,
                structure: None,
            },
            slot_b: AbSlotSpec {
                profile_id: profile_b.id.clone(),
                style: Style::Balanced,
                structure: None,
            },
            target: OptimizationTarget::UserPrompt,
            agent: None,
            output_language: "en".into(),
            custom_instructions: String::new(),
            rules: Vec::new(),
            skill_directive: None,
            swarm_directive: None,
            attachments: vec![SavedAttachment {
                path: png_path.to_path_buf(),
                name: "screen.png".into(),
                bytes: TEST_PNG.len() as u64,
                kind: AttachmentKind::Image(promptlens_core::attachments::ImageType::Png),
            }],
            mask_secrets: false,
            profiles: vec![profile_a, profile_b],
            clis: Vec::new(),
            fallback_on: FallbackOn::default(),
            timeout_s: 15,
            allow_env: false,
        }
    }

    #[test]
    fn run_ab_slot_prepares_image_data_on_demand_when_switching_from_file_to_data() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-ab-file-to-data-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let png_path = dir.join("screen.png");
        std::fs::write(&png_path, TEST_PNG).unwrap();
        let storage = promptlens_core::storage::Storage::open(dir.join("storage")).unwrap();
        let backend = Backend::for_test(storage);
        let rt = promptlens_core::runtime::shared();

        let codex_a = Profile::from_preset("codex-a", "codex");
        let codex_b = Profile::from_preset("codex-b", "codex");
        let job = make_ab_job_with_image(backend, codex_a, codex_b, &png_path);

        let prepared = rt
            .block_on(prepare_ab_job(job, CancellationToken::new()))
            .unwrap_or_else(|_| panic!("prepare_ab_job should succeed"));
        assert!(prepared.attached.images.is_empty());
        assert_eq!(prepared.attached.image_paths.len(), 1);
        assert_eq!(prepared.attachments.len(), 1);

        let data_profile = Profile::from_preset("openai-retry", "openai");
        let retry_chain = vec![ChainProfile {
            profile: data_profile,
            key: Some("test-key".into()),
        }];
        let completer = CaptureAbCompleter::new();
        let outcome = rt.block_on(run_ab_slot_with_completer(
            &prepared,
            true,
            &retry_chain,
            &completer,
            None,
            15,
            FallbackOn::default(),
            CancellationToken::new(),
            None,
        ));
        assert!(outcome.result.is_ok());
        assert!(outcome.dropped_attachments.is_empty());
        let reqs = completer.take_requests();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].images.len(), 1);
        assert_eq!(reqs[0].images[0].media_type, "image/png");
        assert!(reqs[0].image_paths.is_empty());
        assert!(reqs[0].user.contains("<attached_images>"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_ab_slot_prepares_image_paths_on_demand_when_switching_from_data_to_file() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-ab-data-to-file-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let png_path = dir.join("screen.png");
        std::fs::write(&png_path, TEST_PNG).unwrap();
        let storage = promptlens_core::storage::Storage::open(dir.join("storage")).unwrap();
        let backend = Backend::for_test(storage);
        let rt = promptlens_core::runtime::shared();

        let openai_a = Profile::from_preset("openai-a", "openai");
        let anthropic_b = Profile::from_preset("anthropic-b", "anthropic");
        let job = make_ab_job_with_image(backend, openai_a, anthropic_b, &png_path);

        let prepared = rt
            .block_on(prepare_ab_job(job, CancellationToken::new()))
            .unwrap_or_else(|_| panic!("prepare_ab_job should succeed"));
        assert_eq!(prepared.attached.images.len(), 1);
        assert!(prepared.attached.image_paths.is_empty());

        let file_profile = Profile::from_preset("codex-retry", "codex");
        let retry_chain = vec![ChainProfile {
            profile: file_profile,
            key: None,
        }];
        let completer = CaptureAbCompleter::new();
        let outcome = rt.block_on(run_ab_slot_with_completer(
            &prepared,
            false,
            &retry_chain,
            &completer,
            None,
            15,
            FallbackOn::default(),
            CancellationToken::new(),
            None,
        ));
        assert!(outcome.result.is_ok());
        assert!(outcome.dropped_attachments.is_empty());
        let reqs = completer.take_requests();
        assert_eq!(reqs.len(), 1);
        assert!(reqs[0].images.is_empty());
        assert_eq!(
            reqs[0].image_paths,
            vec![png_path.to_string_lossy().into_owned()]
        );
        assert!(reqs[0].user.contains("<attached_images>"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_ab_slot_reuses_cached_attachments_without_rereading_disk_for_same_image_support() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-ab-cache-reuse-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let png_path = dir.join("screen.png");
        std::fs::write(&png_path, TEST_PNG).unwrap();
        let storage = promptlens_core::storage::Storage::open(dir.join("storage")).unwrap();
        let backend = Backend::for_test(storage);
        let rt = promptlens_core::runtime::shared();

        // 1. Data -> Data reuses cached ImageData even after the source file is removed.
        let openai_a = Profile::from_preset("openai-a", "openai");
        let openai_b = Profile::from_preset("openai-b", "openai");
        let prepared_data = rt
            .block_on(prepare_ab_job(
                make_ab_job_with_image(backend.clone(), openai_a, openai_b, &png_path),
                CancellationToken::new(),
            ))
            .unwrap_or_else(|_| panic!("prepare_ab_job (data) should succeed"));

        // 2. File -> File reuses cached image_paths even after the source file is removed.
        let codex_a = Profile::from_preset("codex-a", "codex");
        let codex_b = Profile::from_preset("codex-b", "codex");
        let prepared_file = rt
            .block_on(prepare_ab_job(
                make_ab_job_with_image(backend, codex_a, codex_b, &png_path),
                CancellationToken::new(),
            ))
            .unwrap_or_else(|_| panic!("prepare_ab_job (file) should succeed"));

        // Remove the file from disk before retrying so any disk read would fail or drop it.
        std::fs::remove_file(&png_path).unwrap();

        let data_completer = CaptureAbCompleter::new();
        let data_retry_chain = vec![ChainProfile {
            profile: Profile::from_preset("anthropic-retry", "anthropic"),
            key: Some("test-key".into()),
        }];
        let data_outcome = rt.block_on(run_ab_slot_with_completer(
            &prepared_data,
            false,
            &data_retry_chain,
            &data_completer,
            None,
            15,
            FallbackOn::default(),
            CancellationToken::new(),
            None,
        ));
        assert!(data_outcome.result.is_ok());
        assert!(data_outcome.dropped_attachments.is_empty());
        let data_reqs = data_completer.take_requests();
        assert_eq!(data_reqs[0].images.len(), 1);

        let file_completer = CaptureAbCompleter::new();
        let file_retry_chain = vec![ChainProfile {
            profile: Profile::from_preset("codex-retry", "codex"),
            key: None,
        }];
        let file_outcome = rt.block_on(run_ab_slot_with_completer(
            &prepared_file,
            true,
            &file_retry_chain,
            &file_completer,
            None,
            15,
            FallbackOn::default(),
            CancellationToken::new(),
            None,
        ));
        assert!(file_outcome.result.is_ok());
        assert!(file_outcome.dropped_attachments.is_empty());
        let file_reqs = file_completer.take_requests();
        assert_eq!(file_reqs[0].image_paths.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_ab_slot_handles_none_upgrade_downgrade_missing_file_and_cancellation() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-ab-none-transitions-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let png_path = dir.join("screen.png");
        std::fs::write(&png_path, TEST_PNG).unwrap();
        let storage = promptlens_core::storage::Storage::open(dir.join("storage")).unwrap();
        let backend = Backend::for_test(storage);
        let rt = promptlens_core::runtime::shared();

        // 1. Initial pair with ImageSupport::None -> upgrade to Data and File.
        let cc_a = Profile::from_preset("cc-a", "claude-code");
        let cc_b = Profile::from_preset("cc-b", "claude-code");
        let prepared_none = rt
            .block_on(prepare_ab_job(
                make_ab_job_with_image(backend.clone(), cc_a, cc_b, &png_path),
                CancellationToken::new(),
            ))
            .unwrap_or_else(|_| panic!("prepare_ab_job (none) should succeed"));
        assert!(prepared_none.attached.images.is_empty());
        assert!(prepared_none.attached.image_paths.is_empty());
        assert!(!prepared_none.input_a.user.contains("<attached_images>"));
        assert_eq!(prepared_none.dropped_attachments.len(), 1);
        assert_eq!(
            prepared_none.dropped_attachments[0].reason,
            DroppedAttachmentReason::ModelUnsupportedImage
        );

        let data_completer = CaptureAbCompleter::new();
        let data_chain = vec![ChainProfile {
            profile: Profile::from_preset("openai-upgrade", "openai"),
            key: Some("test-key".into()),
        }];
        let upgraded_data = rt.block_on(run_ab_slot_with_completer(
            &prepared_none,
            false,
            &data_chain,
            &data_completer,
            None,
            15,
            FallbackOn::default(),
            CancellationToken::new(),
            None,
        ));
        assert!(upgraded_data.result.is_ok());
        assert!(upgraded_data.dropped_attachments.is_empty());
        let data_reqs = data_completer.take_requests();
        assert_eq!(data_reqs[0].images.len(), 1);
        assert!(data_reqs[0].user.contains("<attached_images>"));

        let file_completer = CaptureAbCompleter::new();
        let file_chain = vec![ChainProfile {
            profile: Profile::from_preset("codex-upgrade", "codex"),
            key: None,
        }];
        let upgraded_file = rt.block_on(run_ab_slot_with_completer(
            &prepared_none,
            true,
            &file_chain,
            &file_completer,
            None,
            15,
            FallbackOn::default(),
            CancellationToken::new(),
            None,
        ));
        assert!(upgraded_file.result.is_ok());
        assert!(upgraded_file.dropped_attachments.is_empty());
        let file_reqs = file_completer.take_requests();
        assert_eq!(file_reqs[0].image_paths.len(), 1);
        assert!(file_reqs[0].user.contains("<attached_images>"));

        // 2. Downgrade from Data to None reports ModelUnsupportedImage and omits <attached_images>.
        let openai_a = Profile::from_preset("openai-a", "openai");
        let openai_b = Profile::from_preset("openai-b", "openai");
        let prepared_data = rt
            .block_on(prepare_ab_job(
                make_ab_job_with_image(backend, openai_a, openai_b, &png_path),
                CancellationToken::new(),
            ))
            .unwrap_or_else(|_| panic!("prepare_ab_job (data) should succeed"));
        let downgrade_completer = CaptureAbCompleter::new();
        let none_chain = vec![ChainProfile {
            profile: Profile::from_preset("cc-downgrade", "claude-code"),
            key: None,
        }];
        let downgraded = rt.block_on(run_ab_slot_with_completer(
            &prepared_data,
            false,
            &none_chain,
            &downgrade_completer,
            None,
            15,
            FallbackOn::default(),
            CancellationToken::new(),
            None,
        ));
        assert!(downgraded.result.is_ok());
        assert_eq!(downgraded.dropped_attachments.len(), 1);
        assert_eq!(
            downgraded.dropped_attachments[0].reason,
            DroppedAttachmentReason::ModelUnsupportedImage
        );
        let downgrade_reqs = downgrade_completer.take_requests();
        assert!(downgrade_reqs[0].images.is_empty());
        assert!(!downgrade_reqs[0].user.contains("<attached_images>"));

        // 3. Missing file during on-demand load records DroppedAttachmentReason::NotFound without panicking.
        std::fs::remove_file(&png_path).unwrap();
        let missing_completer = CaptureAbCompleter::new();
        let missing_outcome = rt.block_on(run_ab_slot_with_completer(
            &prepared_none,
            false,
            &data_chain,
            &missing_completer,
            None,
            15,
            FallbackOn::default(),
            CancellationToken::new(),
            None,
        ));
        assert!(missing_outcome.result.is_ok());
        assert_eq!(missing_outcome.dropped_attachments.len(), 1);
        assert_eq!(
            missing_outcome.dropped_attachments[0].reason,
            DroppedAttachmentReason::NotFound
        );
        let missing_reqs = missing_completer.take_requests();
        assert!(missing_reqs[0].images.is_empty());
        assert!(!missing_reqs[0].user.contains("<attached_images>"));

        // 4. Pre-cancelled token aborts on-demand retry with ErrorCode::Cancelled.
        let cancelled_token = CancellationToken::new();
        cancelled_token.cancel();
        let cancelled = rt.block_on(run_ab_slot_with_chain(
            &prepared_none,
            false,
            &data_chain,
            None,
            15,
            FallbackOn::default(),
            cancelled_token,
            None,
        ));
        assert_eq!(
            cancelled.result.unwrap_err().error.code,
            ErrorCode::Cancelled
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fidelity_context_uses_redacted_inputs_respects_budget_and_excludes_dropped_and_correction() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-fidelity-masked-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let secret = concat!("sk-proj-", "abcdef1234567890abcdef123456");
        let file_a = dir.join("creds.env");
        let content_a = format!("OPENAI_API_KEY={secret}\nsrc/real_handler.rs\n");
        std::fs::write(&file_a, &content_a).unwrap();

        let file_b = dir.join("large.log");
        let content_b = "x".repeat(256);
        std::fs::write(&file_b, &content_b).unwrap();

        let missing = dir.join("missing.txt");
        let attachments = vec![
            SavedAttachment {
                path: file_a,
                name: "creds.env".into(),
                bytes: content_a.len() as u64,
                kind: AttachmentKind::Text,
            },
            SavedAttachment {
                path: file_b,
                name: "large.log".into(),
                bytes: content_b.len() as u64,
                kind: AttachmentKind::Text,
            },
            SavedAttachment {
                path: missing,
                name: "missing.txt".into(),
                bytes: 10,
                kind: AttachmentKind::Text,
            },
        ];

        let correction_refinement = format!(
            "{} remova src/invented.rs",
            crate::i18n::tx(crate::i18n::Lang::PtBr, "ui.fidelity_fix_intro")
        );
        let budget = 64usize;
        let prepared = prepare_inputs_with_refinement_and_budget(
            OwnedTextInputs {
                prompt: format!("Check {secret}"),
                prior_result: None,
                refinement: Some(correction_refinement),
                rules: vec![format!("Rule with {secret}")],
                structure: Some(Structure {
                    id: "s1".into(),
                    label: format!("Struct {secret}"),
                    sections: vec!["Section A".into()],
                }),
                custom_instructions: format!("Custom {secret}"),
            },
            &attachments,
            true,
            budget,
        );

        assert!(prepared.fidelity_attachment_bytes <= budget);
        assert_eq!(prepared.dropped_attachments.len(), 1);
        assert_eq!(prepared.dropped_attachments[0].name, "missing.txt");
        // Full redacted text buffer on RedactedAttachment must be released immediately.
        assert!(
            prepared
                .redacted_files
                .iter()
                .all(|f| f.report.text.is_empty())
        );

        let images = vec![AttachedImage {
            path: "screen.png".into(),
            name: "screen.png".into(),
            bytes: 12,
        }];
        let ctx = build_fidelity_context(&ContextBlock::default(), &prepared, &images);
        assert!(
            !ctx.contains(secret),
            "raw secret must never enter fidelity context"
        );
        assert!(ctx.contains("[REDACTED_OPENAI_API_KEY]"));
        assert!(ctx.contains("creds.env"));
        assert!(ctx.contains("large.log"));
        assert!(ctx.contains("screen.png"));
        assert!(
            !ctx.contains("missing.txt"),
            "dropped attachment must be excluded"
        );
        assert!(
            !ctx.contains("src/invented.rs"),
            "correction refinement prompt must be excluded"
        );

        // Non-correction refinement prompt is included.
        let normal = prepare_inputs_with_refinement_and_budget(
            OwnedTextInputs {
                prompt: "Improve prompt".into(),
                prior_result: None,
                refinement: Some("Keep src/kept_refinement.rs".into()),
                rules: Vec::new(),
                structure: None,
                custom_instructions: String::new(),
            },
            &[],
            true,
            budget,
        );
        let normal_ctx = build_fidelity_context(&ContextBlock::default(), &normal, &[]);
        assert!(normal_ctx.contains("src/kept_refinement.rs"));

        let rt = promptlens_core::runtime::shared();
        rt.block_on(cleanup_redacted_files(prepared.redacted_files));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fidelity_context_unmasked_enforces_byte_budget_utf8_boundaries_and_excludes_dropped() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-engine-fidelity-unmasked-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let file_a = dir.join("utf8.txt");
        // Multi-byte UTF-8 characters spanning the 16-byte budget boundary.
        let content_a = "ação-é-útil-1234567890";
        std::fs::write(&file_a, content_a).unwrap();

        let file_b = dir.join("after_budget.txt");
        let content_b = "should_not_be_read_into_fidelity_text";
        std::fs::write(&file_b, content_b).unwrap();

        let missing = dir.join("gone.txt");
        let attachments = vec![
            SavedAttachment {
                path: file_a,
                name: "utf8.txt".into(),
                bytes: content_a.len() as u64,
                kind: AttachmentKind::Text,
            },
            SavedAttachment {
                path: missing,
                name: "gone.txt".into(),
                bytes: 5,
                kind: AttachmentKind::Text,
            },
            SavedAttachment {
                path: file_b,
                name: "after_budget.txt".into(),
                bytes: content_b.len() as u64,
                kind: AttachmentKind::Text,
            },
        ];

        let budget = 16usize;
        let prepared = prepare_inputs_with_refinement_and_budget(
            OwnedTextInputs {
                prompt: "Improve".into(),
                prior_result: None,
                refinement: None,
                rules: Vec::new(),
                structure: None,
                custom_instructions: String::new(),
            },
            &attachments,
            false,
            budget,
        );

        assert!(prepared.fidelity_attachment_bytes <= budget);
        assert_eq!(prepared.other_files.len(), 2);
        assert_eq!(prepared.dropped_attachments.len(), 1);
        assert_eq!(prepared.dropped_attachments[0].name, "gone.txt");

        let ctx = build_fidelity_context(&ContextBlock::default(), &prepared, &[]);
        assert!(ctx.contains("utf8.txt"));
        assert!(ctx.contains("after_budget.txt"));
        assert!(!ctx.contains("gone.txt"));
        assert!(!ctx.contains(content_b));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
