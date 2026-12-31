use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Floating,
    Workbench,
    /// Janela pequena, sempre por cima, encaixada num canto (recolhe numa aba com auto-ocultar).
    Mini,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Improve,
    Quick,
    Models,
    Rules,
    History,
    Settings,
    /// Conversas com agentes.
    Agent,
    Skills,
    Swarm,
    Projects,
    /// Contas, memória e ferramentas dos agentes. Sem item próprio na lateral.
    Tools,
}

impl Tab {
    /// Ordem dos atalhos: `Alt+1..9` e `Alt+0`. [`Tab::Tools`] não tem atalho.
    pub const ALL: [Tab; 11] = [
        Tab::Improve,
        Tab::Quick,
        Tab::Models,
        Tab::Rules,
        Tab::History,
        Tab::Settings,
        Tab::Agent,
        Tab::Skills,
        Tab::Swarm,
        Tab::Projects,
        Tab::Tools,
    ];

    /// Ordem na lateral.
    pub const NAV: [Tab; 10] = [
        Tab::Improve,
        Tab::Agent,
        Tab::Skills,
        Tab::Swarm,
        Tab::Projects,
        Tab::Models,
        Tab::Rules,
        Tab::Quick,
        Tab::History,
        Tab::Settings,
    ];

    /// Dígito do atalho `Alt+n`.
    pub fn digit(self) -> Option<usize> {
        let index = Tab::ALL.iter().position(|tab| *tab == self)?;
        (index < 10).then_some((index + 1) % 10)
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Tab::Improve => "✦",
            Tab::Quick => "✎",
            Tab::Models => "▥",
            Tab::Rules => "☰",
            Tab::History => "◷",
            Tab::Settings => "⛭",
            Tab::Agent | Tab::Tools => "◈",
            Tab::Skills => "⚡",
            Tab::Swarm => "❖",
            Tab::Projects => "▣",
        }
    }

    /// Áreas de agentes, em que `Ctrl+Enter` confirma a ação principal da tela.
    pub fn is_agent_area(self) -> bool {
        matches!(self, Tab::Agent | Tab::Skills | Tab::Swarm | Tab::Projects)
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Tab::Improve => "ui.nav_improve",
            Tab::Quick => "ui.nav_quick",
            Tab::Models => "ui.nav_models",
            Tab::Rules => "ui.nav_rules",
            Tab::History => "ui.nav_history",
            Tab::Settings => "ui.nav_settings",
            Tab::Agent => "ui.nav_agent",
            Tab::Skills => "ui.nav_skills",
            Tab::Swarm => "ui.nav_swarm",
            Tab::Projects => "ui.nav_projects",
            Tab::Tools => "ui.nav_tools",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulesTab {
    Rules,
    Structures,
}

/// Modo rápido escolhido nas pills (`Auto`, `Bug Fix`...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickSel {
    Auto,
    Style(Style),
    CustomStyle(String),
    Structure(String),
}

impl QuickSel {
    pub fn label_key(&self) -> &'static str {
        match self {
            QuickSel::Auto => "ui.mode_auto",
            QuickSel::Style(Style::Bugfix) => "ui.mode_bugfix",
            QuickSel::Style(Style::Refactor) => "ui.mode_refactor",
            QuickSel::Style(Style::Review) => "ui.mode_review",
            QuickSel::Structure(id) if id == "spec" => "ui.mode_sdd",
            _ => "ui.mode_auto",
        }
    }

    pub fn to_draft_str(&self) -> String {
        match self {
            QuickSel::Auto => "auto".to_string(),
            QuickSel::Style(style) => format!("style:{}", style.as_str()),
            QuickSel::CustomStyle(id) => format!("custom_style:{id}"),
            QuickSel::Structure(id) => format!("structure:{id}"),
        }
    }

    pub fn from_draft_str(raw: &str) -> Self {
        let trimmed = raw.trim();
        if let Some(style) = trimmed.strip_prefix("style:") {
            Style::parse(style).map_or(QuickSel::Auto, QuickSel::Style)
        } else if let Some(id) = trimmed.strip_prefix("custom_style:")
            && !id.is_empty()
        {
            QuickSel::CustomStyle(id.to_string())
        } else if let Some(id) = trimmed.strip_prefix("structure:")
            && !id.is_empty()
        {
            QuickSel::Structure(id.to_string())
        } else {
            QuickSel::Auto
        }
    }
}

/// As pills da barra flutuante, na ordem do Stitch.
pub fn quick_choices() -> Vec<QuickSel> {
    vec![
        QuickSel::Auto,
        QuickSel::Style(Style::Bugfix),
        QuickSel::Structure("spec".into()),
        QuickSel::Style(Style::Refactor),
        QuickSel::Style(Style::Review),
    ]
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Idle,
    Gathering,
    Calling,
    Done,
    Failed {
        message: String,
        primary_class: Option<ErrorClass>,
        failed_profile_id: Option<String>,
    },
    Cancelled,
}

impl Phase {
    pub fn failed(message: impl Into<String>) -> Self {
        Self::Failed {
            message: message.into(),
            primary_class: None,
            failed_profile_id: None,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self, Phase::Gathering | Phase::Calling)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Conn {
    Testing,
    Ok(u64),
    OnlineModelsDisabled,
    AuthRequired(String),
    Failed(String),
}

/// Um item do preview de contexto (com caixa de seleção).
#[derive(Debug, Clone, PartialEq)]
pub struct CtxEntry {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub note: Option<String>,
    pub content: String,
    pub chars: usize,
    pub tokens: usize,
    pub pinned: bool,
    pub masked: bool,
    pub secrets_masked: usize,
    pub masked_secrets: Vec<RedactionEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FallbackLine {
    pub profile_id: String,
    pub from: String,
    pub reason: String,
    pub next_target: String,
}

/// Cadência de agrupamento de deltas de streaming para limitar repaints no GPUI.
pub const STREAM_BATCH_CADENCE: Duration = Duration::from_millis(30);

/// Cadência grossa para atualizar o cronômetro decorrido quando o stream está ocioso.
pub const STREAM_IDLE_CLOCK_CADENCE: Duration = Duration::from_millis(200);

/// Estado efêmero da resposta em transmissão ao vivo.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamingState {
    pub profile_id: String,
    pub model: String,
    pub text: String,
    pub started_at: std::time::Instant,
    pub truncated: bool,
}

/// Agrupa deltas em rajadas de 30 ms, liberando imediatamente `Started`, `Reset` e `Truncated`.
#[derive(Debug, Default)]
pub struct StreamBatcher {
    events: Vec<StreamEvent>,
    pending_delta: String,
    last_flush: Option<std::time::Instant>,
}

impl StreamBatcher {
    pub fn push(&mut self, event: StreamEvent, now: std::time::Instant) -> bool {
        match event {
            StreamEvent::Delta(chunk) => {
                self.pending_delta.push_str(&chunk);
                self.last_flush
                    .is_none_or(|t| now.saturating_duration_since(t) >= STREAM_BATCH_CADENCE)
            }
            StreamEvent::Reset => {
                self.pending_delta.clear();
                self.events.push(StreamEvent::Reset);
                true
            }
            other @ (StreamEvent::Started { .. } | StreamEvent::Truncated) => {
                self.flush_pending_delta();
                self.events.push(other);
                true
            }
        }
    }

    pub(super) fn flush_pending_delta(&mut self) {
        if !self.pending_delta.is_empty() {
            let text = std::mem::take(&mut self.pending_delta);
            self.events.push(StreamEvent::Delta(text));
        }
    }

    pub fn has_pending(&self) -> bool {
        !self.events.is_empty() || !self.pending_delta.is_empty()
    }

    pub fn take_batch(&mut self, now: std::time::Instant) -> Vec<StreamEvent> {
        self.flush_pending_delta();
        if !self.events.is_empty() {
            self.last_flush = Some(now);
        }
        std::mem::take(&mut self.events)
    }
}

pub(super) enum Race2<A, B> {
    First(A),
    Second(B),
}

pub(super) async fn race2<A, B>(
    first: impl std::future::Future<Output = A>,
    second: impl std::future::Future<Output = B>,
) -> Race2<A, B> {
    let mut first = std::pin::pin!(first);
    let mut second = std::pin::pin!(second);
    std::future::poll_fn(|cx| {
        if let std::task::Poll::Ready(a) = first.as_mut().poll(cx) {
            return std::task::Poll::Ready(Race2::First(a));
        }
        if let std::task::Poll::Ready(b) = second.as_mut().poll(cx) {
            return std::task::Poll::Ready(Race2::Second(b));
        }
        std::task::Poll::Pending
    })
    .await
}

pub(super) enum StreamConsumerAction {
    Batch(Vec<StreamEvent>),
    IdleTick,
}

pub(super) async fn drive_stream_consumer<FTimer, TimerFut, FAction>(
    mut stream_rx: promptlens_core::stream::StreamReceiver,
    cancel: CancellationToken,
    mut make_timer: FTimer,
    mut on_action: FAction,
) where
    FTimer: FnMut(Duration) -> TimerFut,
    TimerFut: std::future::Future<Output = ()>,
    FAction: FnMut(StreamConsumerAction) -> bool,
{
    let mut batcher = StreamBatcher::default();
    loop {
        if cancel.is_cancelled() {
            break;
        }
        let timer_duration = if batcher.has_pending() {
            STREAM_BATCH_CADENCE
        } else {
            STREAM_IDLE_CLOCK_CADENCE
        };
        match race2(
            cancel.cancelled(),
            race2(stream_rx.recv(), make_timer(timer_duration)),
        )
        .await
        {
            Race2::First(()) => break,
            Race2::Second(Race2::First(None)) => {
                if batcher.has_pending() {
                    let batch = batcher.take_batch(std::time::Instant::now());
                    if !batch.is_empty() {
                        let _ = on_action(StreamConsumerAction::Batch(batch));
                    }
                }
                break;
            }
            Race2::Second(Race2::First(Some(first_ev))) => {
                let now = std::time::Instant::now();
                let mut flush_now = batcher.push(first_ev, now);
                let mut disconnected = false;
                loop {
                    match stream_rx.try_recv() {
                        Ok(ev) => {
                            if batcher.push(ev, now) {
                                flush_now = true;
                            }
                        }
                        Err(promptlens_core::stream::TryRecvError::Empty) => break,
                        Err(promptlens_core::stream::TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
                if flush_now || (disconnected && batcher.has_pending()) {
                    let batch = batcher.take_batch(now);
                    if !batch.is_empty() && !on_action(StreamConsumerAction::Batch(batch)) {
                        break;
                    }
                }
                if disconnected || cancel.is_cancelled() {
                    break;
                }
            }
            Race2::Second(Race2::Second(())) => {
                if cancel.is_cancelled() {
                    break;
                }
                if batcher.has_pending() {
                    let batch = batcher.take_batch(std::time::Instant::now());
                    if !batch.is_empty() && !on_action(StreamConsumerAction::Batch(batch)) {
                        break;
                    }
                } else if !on_action(StreamConsumerAction::IdleTick) {
                    break;
                }
            }
        }
    }
}

/// Erro estruturado ao salvar dados locais ou segredos do sistema.
#[derive(Debug)]
pub enum SaveError {
    Storage(StorageError),
    Secret(SecretError),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Storage(e) => write!(f, "{e}"),
            Self::Secret(e) => write!(f, "{e}"),
        }
    }
}

impl From<StorageError> for SaveError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl From<SecretError> for SaveError {
    fn from(error: SecretError) -> Self {
        Self::Secret(error)
    }
}

/// Resumo persistente em memória dos avisos da última importação de Quick Prompts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickImportWarningSummary {
    pub imported_count: usize,
    pub warnings: Vec<promptlens_core::quick::QuickImportWarning>,
    pub expanded: bool,
}

/// Motivo de falha pós-fechamento no fluxo de colar de volta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteFailureReason {
    RestoreFocus(PasteError),
    FocusTimeout,
    KeysStillPressed,
    PasteCommand(PasteError),
}

impl PasteFailureReason {
    pub fn message(&self, lang: Lang) -> String {
        match self {
            Self::RestoreFocus(error) => {
                crate::i18n::format_paste_recovery_restore_focus(lang, error)
            }
            Self::FocusTimeout => tx(lang, "ui.paste_recovery_focus_timeout").to_string(),
            Self::KeysStillPressed => tx(lang, "ui.paste_recovery_keys_held").to_string(),
            Self::PasteCommand(error) => {
                crate::i18n::format_paste_recovery_paste_failed(lang, error)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Enhanced {
    pub text: String,
    pub original: String,
    pub model: String,
    pub profile_id: Option<String>,
    pub ms: u64,
    pub bypassed: bool,
    /// `true` quando o provedor parou por limite de tokens e o texto parcial foi preservado.
    pub truncated: bool,
    pub quick: QuickSel,
    /// `Some` quando outro modelo da cadeia respondeu depois de falhas.
    pub fell_back: Option<(Vec<FallbackLine>, String)>,
    pub secrets: usize,
    pub masked_labels: Vec<String>,
    pub redactions: Vec<RedactionGroup>,
    pub notes: Vec<String>,
    pub redacted_files: Vec<Arc<RedactedFileGuard>>,
    pub dropped_attachments: Vec<DroppedAttachment>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UndoEntry {
    pub text: String,
    pub result: Option<Enhanced>,
}

impl Enhanced {
    /// Estimativa aproximada de memória (stack + heap) usada por este resultado.
    pub(crate) fn approx_bytes(&self) -> usize {
        let mut bytes = std::mem::size_of::<Self>()
            .saturating_add(self.text.len())
            .saturating_add(self.original.len())
            .saturating_add(self.model.len())
            .saturating_add(self.profile_id.as_ref().map_or(0, String::len));
        if let QuickSel::Structure(id) = &self.quick {
            bytes = bytes.saturating_add(id.len());
        }
        if let Some((lines, winner)) = &self.fell_back {
            bytes = bytes.saturating_add(winner.len());
            for line in lines {
                bytes = bytes
                    .saturating_add(std::mem::size_of::<FallbackLine>())
                    .saturating_add(line.profile_id.len())
                    .saturating_add(line.from.len())
                    .saturating_add(line.reason.len())
                    .saturating_add(line.next_target.len());
            }
        }
        for label in &self.masked_labels {
            bytes = bytes
                .saturating_add(std::mem::size_of::<String>())
                .saturating_add(label.len());
        }
        for group in &self.redactions {
            bytes = bytes
                .saturating_add(std::mem::size_of::<RedactionGroup>())
                .saturating_add(match &group.source {
                    RedactionSource::Attachment(s) | RedactionSource::Context(s) => s.len(),
                    _ => 0,
                })
                .saturating_add(
                    group
                        .entries
                        .len()
                        .saturating_mul(std::mem::size_of::<RedactionEntry>()),
                );
        }
        for note in &self.notes {
            bytes = bytes
                .saturating_add(std::mem::size_of::<String>())
                .saturating_add(note.len());
        }
        for dropped in &self.dropped_attachments {
            bytes = bytes
                .saturating_add(std::mem::size_of::<DroppedAttachment>())
                .saturating_add(dropped.name.len())
                .saturating_add(dropped.path.len())
                .saturating_add(match &dropped.reason {
                    DroppedAttachmentReason::Io(msg) => msg.len(),
                    _ => 0,
                });
        }
        bytes
    }
}

impl UndoEntry {
    /// Estimativa aproximada de memória (stack + heap) usada por esta entrada de desfazer.
    pub(crate) fn approx_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            .saturating_add(self.text.len())
            .saturating_add(self.result.as_ref().map_or(0, Enhanced::approx_bytes))
    }
}

pub(super) struct EnhanceRun {
    pub(super) backend: Arc<Backend>,
    pub(super) generation: u64,
    pub(super) cancel: CancellationToken,
    pub(super) prompt: String,
    /// Texto exibido/registrado como original (difere de `prompt` ao continuar uma resposta truncada).
    pub(super) original_prompt: String,
    pub(super) profile_override: Option<String>,
    pub(super) prior_result: Option<String>,
    pub(super) refinement: Option<String>,
    pub(super) continuation: bool,
}

/// Snapshot inicial dos campos do modal de provedor para detectar alterações não salvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderDraftSnapshot {
    pub preset: String,
    pub label: String,
    pub model: String,
    pub base_url: String,
    pub command: String,
    pub custom_args: String,
    pub max_tokens: String,
    pub effort: Option<String>,
}

/// Chave normalizada `(preset_id, base_url)` para cache em memória do catálogo de modelos.
pub fn model_catalog_cache_key(preset: &str, base_url: &str) -> (String, String) {
    let raw = if base_url.trim().is_empty() {
        preset_or_custom(preset).base_url
    } else {
        base_url.trim()
    };
    let trimmed = raw.trim().trim_end_matches('/');
    let normalized = if let Some((scheme, rest)) = trimmed.split_once("://") {
        if let Some((host, path)) = rest.split_once('/') {
            format!(
                "{}://{}/{}",
                scheme.to_ascii_lowercase(),
                host.to_ascii_lowercase(),
                path.trim_end_matches('/')
            )
        } else {
            format!(
                "{}://{}",
                scheme.to_ascii_lowercase(),
                rest.to_ascii_lowercase()
            )
        }
    } else {
        trimmed.to_string()
    };
    (preset.to_string(), normalized)
}

static NEXT_MODELS_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Gera um identificador monotônico de revisão para o catálogo de modelos de `ProviderDraft`.
pub fn next_models_revision() -> u64 {
    NEXT_MODELS_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

static NEXT_CONTEXT_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Gera um identificador monotônico de revisão para invalidar o cache de prévia do contexto empacotado.
pub fn next_context_revision() -> u64 {
    NEXT_CONTEXT_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Rascunho do modal "Adicionar Provedor de IA" (os campos de texto vivem nas views).
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderDraft {
    pub editing: Option<String>,
    pub original_preset: Option<String>,
    pub preset: String,
    pub effort: Option<String>,
    pub conn: Option<Conn>,
    pub models: Vec<ModelInfo>,
    pub models_revision: u64,
    pub model_highlight: usize,
    /// Chaves i18n da validação inline do modal (`None` = campo sem erro).
    pub url_error: Option<&'static str>,
    pub key_error: Option<&'static str>,
    pub model_error: Option<&'static str>,
    pub command_error: Option<&'static str>,
    pub args_error: Option<&'static str>,
    pub max_tokens_error: Option<&'static str>,
    pub initial: ProviderDraftSnapshot,
}

impl ProviderDraft {
    /// Substitui a lista de modelos do rascunho e incrementa `models_revision`.
    pub fn set_models(&mut self, models: Vec<ModelInfo>) {
        self.models = models;
        self.models_revision = next_models_revision();
    }

    /// Limpa a lista de modelos do rascunho e incrementa `models_revision`.
    pub fn clear_models(&mut self) {
        self.models.clear();
        self.models_revision = next_models_revision();
    }

    /// Indica se algum campo do modal foi alterado em relação ao estado inicial.
    #[expect(
        clippy::too_many_arguments,
        reason = "compares all provider modal input fields against the initial snapshot"
    )]
    pub fn is_dirty(
        &self,
        label: &str,
        model: &str,
        base_url: &str,
        api_key: &str,
        command: &str,
        custom_args: &str,
        max_tokens: &str,
    ) -> bool {
        !api_key.is_empty()
            || self.preset != self.initial.preset
            || self.effort != self.initial.effort
            || label != self.initial.label
            || model != self.initial.model
            || base_url != self.initial.base_url
            || command != self.initial.command
            || custom_args != self.initial.custom_args
            || max_tokens != self.initial.max_tokens
    }
}

impl ProviderDraft {
    /// Só reaproveita segredo/chave do perfil editado enquanto o preset não mudou.
    pub fn keeps_original_preset(&self) -> bool {
        self.editing.is_some() && self.original_preset.as_deref() == Some(self.preset.as_str())
    }
}
