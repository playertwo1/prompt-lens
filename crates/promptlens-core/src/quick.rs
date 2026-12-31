//! Quick Prompts: snippets reutilizáveis em pastas, com slots fixos `1–8` (P5, D13).
//!
//! Tudo aqui é puro e **local**: nenhuma chamada de rede ou de LLM. Disparar um Quick Prompt é
//! só expandir `{{branch}}`, `{{workspace}}` e `{{clipboard}}` e entregar o texto (inserir no
//! composer ou enviar), em poucos milissegundos.
//!
//! Slots fixos: `pin_slot` é gravado no próprio snippet e o vetor de slots é posicional
//! (`[Option<_>; 8]`). Desafixar o slot 4 apenas esvazia a posição 4; o slot 5 continua no 5.

use crate::variables::{
    TokenModifier, Variables, expand, extract_cursor, inline_snippets_seeded,
    parse_quoted_key_value_attrs, split_head_and_modifiers,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

pub const SLOT_COUNT: usize = 8;
pub const MAX_QUICK_PROMPTS: usize = 500;
pub const MAX_QUICK_FOLDERS: usize = 100;
pub const MAX_QUICK_TITLE_CHARS: usize = 80;
pub const MAX_QUICK_NAME_CHARS: usize = 60;
pub const MAX_QUICK_TEXT_CHARS: usize = 20_000;
pub const MAX_QUICK_TRIGGER_CHARS: usize = 32;
pub const MAX_QUICK_REGEX_TRIGGER_CHARS: usize = 128;
pub const REGEX_TRIGGER_SIZE_LIMIT: usize = 256 * 1024;
pub const REGEX_TRIGGER_DFA_SIZE_LIMIT: usize = 256 * 1024;
pub const MAX_INLINE_TRIGGER_MATCHES: usize = 6;
pub const MAX_PROJECT_PATH_CHARS: usize = 400;
pub const MAX_QUICK_REVISIONS: usize = 20;

/// Onde o item vale: em todo lugar ou só num projeto (caminho canônico, ver
/// `storage::canonical_project_key`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "path", rename_all = "camelCase")]
pub enum QuickScope {
    #[default]
    Global,
    Project(String),
}

impl QuickScope {
    pub fn project(key: &str) -> Self {
        QuickScope::Project(key.chars().take(MAX_PROJECT_PATH_CHARS).collect())
    }

    /// O item aparece/vale no projeto `project_key`? Itens globais valem em qualquer lugar.
    pub fn applies_to(&self, project_key: Option<&str>) -> bool {
        match self {
            QuickScope::Global => true,
            QuickScope::Project(p) => project_key == Some(p.as_str()),
        }
    }

    pub fn is_global(&self) -> bool {
        matches!(self, QuickScope::Global)
    }
}

/// O que fazer com o texto expandido.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeliveryMode {
    /// Coloca no composer, para o usuário revisar/melhorar.
    #[default]
    Insert,
    /// Entrega direto (paste-back) sem passar pelo composer.
    Send,
}

/// Filtro opcional de executáveis (nomes-base normalizados, ex.: `code.exe`,
/// `windowsterminal.exe`) para restringir ou excluir a expansão de gatilhos em apps específicos.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppFilter {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include_apps: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_apps: Vec<String>,
}

/// Extrai o nome-base normalizado (minúsculo) de um executável, removendo espaços, aspas e
/// diretórios opcionais (`\` ou `/`).
pub fn normalize_app_basename(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let basename = trimmed.rsplit(['\\', '/']).next()?.trim();
    (!basename.is_empty()).then(|| basename.to_ascii_lowercase())
}

/// Analisa uma lista digitada pelo usuário (separada por vírgula, ponto e vírgula ou quebra de
/// linha) em nomes-base normalizados, sem vazios nem duplicatas (case-insensitive).
pub fn parse_app_filter_list(raw: &str) -> Vec<String> {
    let mut apps: Vec<String> = Vec::new();
    for entry in raw.split([',', ';', '\n', '\r']) {
        let Some(name) = normalize_app_basename(entry) else {
            continue;
        };
        if !apps
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            apps.push(name);
        }
    }
    apps
}

/// Formata uma lista de executáveis normalizados para exibição em campos de texto.
pub fn format_app_filter_list(apps: &[String]) -> String {
    apps.iter()
        .filter_map(|raw| normalize_app_basename(raw))
        .collect::<Vec<_>>()
        .join(", ")
}

fn sanitize_app_list(apps: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in apps {
        let Some(name) = normalize_app_basename(raw) else {
            continue;
        };
        if !out
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(&name))
        {
            out.push(name);
        }
    }
    out
}

impl AppFilter {
    pub fn new(include_apps: Vec<String>, exclude_apps: Vec<String>) -> Self {
        Self {
            include_apps: sanitize_app_list(&include_apps),
            exclude_apps: sanitize_app_list(&exclude_apps),
        }
    }

    pub fn from_raw(include_raw: &str, exclude_raw: &str) -> Self {
        Self {
            include_apps: parse_app_filter_list(include_raw),
            exclude_apps: parse_app_filter_list(exclude_raw),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.include_apps.is_empty() && self.exclude_apps.is_empty()
    }

    pub fn has_allowlist(&self) -> bool {
        !self.include_apps.is_empty()
    }

    pub fn sanitized(&self) -> Self {
        Self {
            include_apps: sanitize_app_list(&self.include_apps),
            exclude_apps: sanitize_app_list(&self.exclude_apps),
        }
    }

    /// Avalia se o executável alvo satisfaz este filtro (comparação case-insensitive por
    /// nome-base). Exclusões sempre bloqueiam; quando `include_apps` não está vazio, o executável
    /// alvo precisa estar presente na lista.
    pub fn matches_exe(&self, target_exe: Option<&str>) -> bool {
        if self.is_empty() {
            return true;
        }
        let target = target_exe.and_then(normalize_app_basename);
        if !self.exclude_apps.is_empty()
            && let Some(ref exe) = target
            && self.exclude_apps.iter().any(|app| {
                normalize_app_basename(app).is_some_and(|norm| norm.eq_ignore_ascii_case(exe))
            })
        {
            return false;
        }
        if !self.include_apps.is_empty() {
            return target.is_some_and(|exe| {
                self.include_apps.iter().any(|app| {
                    normalize_app_basename(app).is_some_and(|norm| norm.eq_ignore_ascii_case(&exe))
                })
            });
        }
        true
    }
}

/// Calcula o filtro efetivo de aplicativos de um snippet combinando o filtro da pasta pai (se
/// houver) com o filtro do próprio snippet:
/// - Quando o filtro do snippet está vazio, herda integralmente o filtro da pasta.
/// - Quando o filtro do snippet define `include_apps`, ele restringe ou substitui a lista de
///   apps permitidos da pasta (e prevalece sobre exclusões da pasta para esses apps explícitos).
/// - Exclusões da pasta são mantidas e combinadas com eventuais `exclude_apps` do snippet.
pub fn effective_app_filter(
    folder_filter: Option<&AppFilter>,
    prompt_filter: &AppFilter,
) -> AppFilter {
    let prompt = prompt_filter.sanitized();
    let folder = folder_filter.map(AppFilter::sanitized).unwrap_or_default();
    if prompt.is_empty() {
        return folder;
    }
    if folder.is_empty() {
        return prompt;
    }
    let include_apps = if prompt.include_apps.is_empty() {
        folder.include_apps
    } else {
        prompt.include_apps.clone()
    };
    let mut exclude_apps: Vec<String> = folder
        .exclude_apps
        .into_iter()
        .filter(|app| {
            !prompt
                .include_apps
                .iter()
                .any(|inc| inc.eq_ignore_ascii_case(app))
        })
        .collect();
    for app in prompt.exclude_apps {
        if !exclude_apps
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&app))
        {
            exclude_apps.push(app);
        }
    }
    AppFilter {
        include_apps,
        exclude_apps,
    }
}

/// Resolve o filtro efetivo de aplicativos de um snippet a partir da lista de pastas da biblioteca.
pub fn effective_app_filter_for_prompt(
    folders: &[QuickFolder],
    folder_id: Option<&str>,
    prompt_filter: &AppFilter,
) -> AppFilter {
    let folder_filter =
        folder_id.and_then(|id| folders.iter().find(|f| f.id == id).map(|f| &f.app_filter));
    effective_app_filter(folder_filter, prompt_filter)
}

/// Indica se dois filtros efetivos de aplicativos conflitam para o mesmo gatilho no mesmo escopo.
///
/// Retorna `false` (sem conflito) quando:
/// - Um filtro tem allowlist (`include_apps`) e o outro é fallback (especificidade distinta); ou
/// - Ambos têm allowlist e seus conjuntos efetivos de aplicativos permitidos são disjuntos.
pub fn app_filters_conflict(a: &AppFilter, b: &AppFilter) -> bool {
    let a = a.sanitized();
    let b = b.sanitized();
    match (a.has_allowlist(), b.has_allowlist()) {
        (true, false) | (false, true) => false,
        (false, false) => true,
        (true, true) => {
            let effective_a: Vec<&str> = a
                .include_apps
                .iter()
                .map(String::as_str)
                .filter(|app| !a.exclude_apps.iter().any(|ex| ex.eq_ignore_ascii_case(app)))
                .collect();
            let effective_b: Vec<&str> = b
                .include_apps
                .iter()
                .map(String::as_str)
                .filter(|app| !b.exclude_apps.iter().any(|ex| ex.eq_ignore_ascii_case(app)))
                .collect();
            effective_a.iter().any(|app_a| {
                effective_b
                    .iter()
                    .any(|app_b| app_a.eq_ignore_ascii_case(app_b))
            })
        }
    }
}

/// Detecta conflitos de gatilhos em uma biblioteca candidata usando as mesmas regras de
/// `effective_app_filter_for_prompt`, `app_filters_conflict` e normalização de gatilhos
/// usadas por [`sanitize_library`]. Devolve a lista única de gatilhos conflitantes em ordem.
pub fn find_trigger_conflicts(lib: &QuickLibrary) -> Vec<String> {
    find_trigger_conflicts_involving(lib, |_| true)
}

/// Detecta conflitos de gatilhos que afetam snippets pertencentes à pasta `folder` quando
/// ela é salva (criada ou atualizada) na biblioteca.
pub fn folder_save_trigger_conflicts(lib: &QuickLibrary, folder: &QuickFolder) -> Vec<String> {
    let mut candidate = lib.clone();
    let mut sanitized_folder = folder.clone();
    sanitized_folder.app_filter = sanitized_folder.app_filter.sanitized();
    if let Some(pos) = candidate
        .folders
        .iter()
        .position(|f| f.id == sanitized_folder.id)
    {
        candidate.folders[pos] = sanitized_folder;
    } else {
        candidate.folders.push(sanitized_folder);
    }
    let target_id = folder.id.as_str();
    find_trigger_conflicts_involving(&candidate, |p| p.folder_id.as_deref() == Some(target_id))
}

/// Detecta conflitos de gatilhos criados quando a pasta `folder_id` é excluída e seus snippets
/// são movidos para a raiz (perdendo o `app_filter` herdado da pasta).
pub fn folder_delete_trigger_conflicts(lib: &QuickLibrary, folder_id: &str) -> Vec<String> {
    let member_ids: HashSet<&str> = lib
        .prompts
        .iter()
        .filter(|p| p.folder_id.as_deref() == Some(folder_id))
        .map(|p| p.id.as_str())
        .collect();
    if member_ids.is_empty() {
        return Vec::new();
    }
    let mut candidate = lib.clone();
    candidate.folders.retain(|f| f.id != folder_id);
    for p in &mut candidate.prompts {
        if p.folder_id.as_deref() == Some(folder_id) {
            p.folder_id = None;
        }
    }
    find_trigger_conflicts_involving(&candidate, |p| member_ids.contains(p.id.as_str()))
}

fn find_trigger_conflicts_involving(
    lib: &QuickLibrary,
    involves: impl Fn(&QuickPrompt) -> bool,
) -> Vec<String> {
    let mut seen: HashMap<(QuickScope, QuickTriggerMode, String), Vec<(AppFilter, bool)>> =
        HashMap::new();
    let mut conflicts: Vec<String> = Vec::new();
    let mut seen_conflict_keys: HashSet<String> = HashSet::new();

    for p in &lib.prompts {
        let Some(raw_trig) = p.trigger.as_deref() else {
            continue;
        };
        let normalized = match p.trigger_mode {
            QuickTriggerMode::Literal => sanitize_trigger(raw_trig),
            QuickTriggerMode::Regex => sanitize_regex_trigger(raw_trig),
        };
        let Some(valid) = normalized else {
            continue;
        };
        let key_str = match p.trigger_mode {
            QuickTriggerMode::Literal => valid.to_lowercase(),
            QuickTriggerMode::Regex => valid.clone(),
        };
        let scope = clean_scope(p.scope.clone());
        let effective_filter =
            effective_app_filter_for_prompt(&lib.folders, p.folder_id.as_deref(), &p.app_filter);
        let is_involved = involves(p);
        let entry = seen
            .entry((scope, p.trigger_mode, key_str.clone()))
            .or_default();
        let collides = entry.iter().any(|(existing_filter, existing_involved)| {
            (is_involved || *existing_involved)
                && app_filters_conflict(existing_filter, &effective_filter)
        });
        if collides && seen_conflict_keys.insert(key_str) {
            conflicts.push(valid);
        }
        entry.push((effective_filter, is_involved));
    }

    conflicts
}

/// Modo de correspondência do gatilho de um Quick Prompt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuickTriggerMode {
    #[default]
    Literal,
    Regex,
}

impl QuickTriggerMode {
    pub fn is_literal(&self) -> bool {
        matches!(self, Self::Literal)
    }

    pub fn is_regex(&self) -> bool {
        matches!(self, Self::Regex)
    }
}

/// Erros de validação ao compilar ou higienizar um gatilho em modo regex.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegexTriggerError {
    Empty,
    TooLong,
    Multiline,
    EmptyMatch,
    InvalidSyntax(String),
}

impl std::fmt::Display for RegexTriggerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("empty regex pattern"),
            Self::TooLong => write!(
                f,
                "regex exceeds maximum length of {MAX_QUICK_REGEX_TRIGGER_CHARS} characters"
            ),
            Self::Multiline => f.write_str("regex trigger cannot contain newlines"),
            Self::EmptyMatch => f.write_str("regex trigger must not match empty text"),
            Self::InvalidSyntax(err) => f.write_str(err),
        }
    }
}

/// Normaliza um gatilho regex (permite espaços internos, recusa quebras de linha e respeita o
/// limite [`MAX_QUICK_REGEX_TRIGGER_CHARS`]).
pub fn sanitize_regex_trigger(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains(['\r', '\n'])
        || trimmed.chars().count() > MAX_QUICK_REGEX_TRIGGER_CHARS
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Compila um padrão de gatilho regex ancorado no fim do buffer (`\z`) com limites rígidos de
/// memória NFA/DFA e rejeitando padrões que casem com string vazia.
pub fn compile_anchored_regex(raw: &str) -> Result<regex::Regex, RegexTriggerError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(RegexTriggerError::Empty);
    }
    if trimmed.contains(['\r', '\n']) {
        return Err(RegexTriggerError::Multiline);
    }
    if trimmed.chars().count() > MAX_QUICK_REGEX_TRIGGER_CHARS {
        return Err(RegexTriggerError::TooLong);
    }
    let anchored = format!("(?:{trimmed})\\z");
    let compiled = regex::RegexBuilder::new(&anchored)
        .size_limit(REGEX_TRIGGER_SIZE_LIMIT)
        .dfa_size_limit(REGEX_TRIGGER_DFA_SIZE_LIMIT)
        .build()
        .map_err(|err| RegexTriggerError::InvalidSyntax(err.to_string()))?;
    if compiled.is_match("") {
        return Err(RegexTriggerError::EmptyMatch);
    }
    Ok(compiled)
}

/// Valida um gatilho regex e devolve os nomes únicos dos grupos nomeados (`(?P<nome>...)` ou
/// `(?<nome>...)`) na ordem em que aparecem no padrão.
pub fn validate_regex_trigger(raw: &str) -> Result<Vec<String>, RegexTriggerError> {
    let compiled = compile_anchored_regex(raw)?;
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for name in compiled.capture_names().flatten() {
        if seen.insert(name) {
            names.push(name.to_string());
        }
    }
    Ok(names)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub scope: QuickScope,
    #[serde(default, skip_serializing_if = "AppFilter::is_empty")]
    pub app_filter: AppFilter,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickPromptRevision {
    #[serde(default)]
    pub saved_at: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickPrompt {
    pub id: String,
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub scope: QuickScope,
    #[serde(default, skip_serializing_if = "AppFilter::is_empty")]
    pub app_filter: AppFilter,
    /// Slot fixo `1..=8` (`Ctrl+1..8`), ou `None`.
    #[serde(default)]
    pub pin_slot: Option<u8>,
    /// Gatilho digitado no composer para expansão inline (ex.: `:review`), ou `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    /// Modo de correspondência do gatilho (`literal` por padrão; `regex` para padrões com capturas).
    #[serde(default, skip_serializing_if = "QuickTriggerMode::is_literal")]
    pub trigger_mode: QuickTriggerMode,
    /// Alto impacto: exige dois cliques (o 1º arma, o 2º dispara).
    #[serde(default)]
    pub confirm_2_clicks: bool,
    #[serde(default)]
    pub delivery_mode: DeliveryMode,
    #[serde(default)]
    pub updated_at: i64,
    /// Histórico limitado de revisões anteriores (mais antiga primeiro, mais nova no fim).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revisions: Vec<QuickPromptRevision>,
}

impl QuickPrompt {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        text: impl Into<String>,
        now: i64,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            text: text.into(),
            folder_id: None,
            icon: String::new(),
            color: String::new(),
            scope: QuickScope::Global,
            app_filter: AppFilter::default(),
            pin_slot: None,
            trigger: None,
            trigger_mode: QuickTriggerMode::Literal,
            confirm_2_clicks: false,
            delivery_mode: DeliveryMode::Insert,
            updated_at: now,
            revisions: Vec::new(),
        }
    }
}

impl QuickFolder {
    pub fn new(id: impl Into<String>, name: impl Into<String>, now: i64) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            icon: String::new(),
            color: String::new(),
            scope: QuickScope::Global,
            app_filter: AppFilter::default(),
            collapsed: false,
            updated_at: now,
        }
    }
}

/// Pastas + snippets, como ficam salvos em `quick.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickLibrary {
    #[serde(default)]
    pub folders: Vec<QuickFolder>,
    #[serde(default)]
    pub prompts: Vec<QuickPrompt>,
}

fn clip(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

fn resolve_snippet_title(title: &str, text: &str) -> String {
    let clipped = clip(title, MAX_QUICK_TITLE_CHARS);
    if clipped.is_empty() {
        clip(text.lines().next().unwrap_or_default(), 40)
    } else {
        clipped
    }
}

/// Motivo de um aviso estruturado gerado durante importação ou mesclagem de snippets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickImportWarningKind {
    /// Gatilho descartado por ser inválido (ex.: contém espaços).
    InvalidTrigger { trigger: String },
    /// Gatilho regex descartado por sintaxe inválida, limite excedido ou casamento vazio.
    InvalidRegexTrigger { trigger: String, reason: String },
    /// Gatilho descartado por estar duplicado no mesmo arquivo importado.
    DuplicateTriggerInFile { trigger: String },
    /// Gatilho descartado por colidir com um snippet já existente na biblioteca no mesmo escopo.
    CollidingTriggerInLibrary { trigger: String },
    /// Placeholders não suportados mantidos em texto bruto no snippet importado.
    UnsupportedPlaceholders { tokens: Vec<String> },
}

/// Aviso estruturado por snippet gerado durante importação ou mesclagem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickImportWarning {
    pub snippet_id: String,
    pub snippet_title: String,
    pub kind: QuickImportWarningKind,
}

fn clean_scope(scope: QuickScope) -> QuickScope {
    match scope {
        QuickScope::Project(p) if !p.trim().is_empty() => QuickScope::project(p.trim()),
        QuickScope::Project(_) => QuickScope::Global,
        global => global,
    }
}

fn sanitize_revisions(revisions: Vec<QuickPromptRevision>) -> Vec<QuickPromptRevision> {
    let mut cleaned: Vec<QuickPromptRevision> = revisions
        .into_iter()
        .filter_map(|rev| {
            let text: String = rev.text.chars().take(MAX_QUICK_TEXT_CHARS).collect();
            if text.trim().is_empty() {
                return None;
            }
            let title = resolve_snippet_title(&rev.title, &text);
            Some(QuickPromptRevision {
                saved_at: rev.saved_at,
                title,
                text,
            })
        })
        .collect();
    cleaned.sort_by_key(|rev| rev.saved_at);
    if cleaned.len() > MAX_QUICK_REVISIONS {
        let excess = cleaned.len() - MAX_QUICK_REVISIONS;
        cleaned.drain(0..excess);
    }
    cleaned
}

/// Atualiza um `QuickPrompt` existente preservando seu histórico de revisões e registrando a
/// versão anterior quando `title` ou `text` mudarem. Alterações só de metadados não criam revisão.
pub fn apply_quick_prompt_update(existing: &QuickPrompt, mut updated: QuickPrompt) -> QuickPrompt {
    let mut revisions = existing.revisions.clone();
    let prev_title = resolve_snippet_title(&existing.title, &existing.text);
    let next_title = resolve_snippet_title(&updated.title, &updated.text);
    if (prev_title != next_title || existing.text != updated.text)
        && !existing.text.trim().is_empty()
    {
        revisions.push(QuickPromptRevision {
            saved_at: existing.updated_at,
            title: existing.title.clone(),
            text: existing.text.clone(),
        });
    }
    updated.revisions = sanitize_revisions(revisions);
    updated
}

/// Restaura uma revisão anterior de forma não destrutiva: anexa o estado atual ao histórico antes
/// de aplicar o `title` e `text` da revisão selecionada.
pub fn restore_quick_revision(
    existing: &QuickPrompt,
    revision_index: usize,
    now: i64,
) -> Option<QuickPrompt> {
    let target = existing.revisions.get(revision_index)?.clone();
    let mut restored = existing.clone();
    if !existing.text.trim().is_empty() {
        restored.revisions.push(QuickPromptRevision {
            saved_at: existing.updated_at,
            title: existing.title.clone(),
            text: existing.text.clone(),
        });
    }
    restored.title = target.title;
    restored.text = target.text;
    restored.updated_at = now;
    restored.revisions = sanitize_revisions(restored.revisions);
    Some(restored)
}

/// Normaliza um gatilho de Quick Prompt: remove espaços nas pontas, recusa espaços internos
/// e limita o tamanho a [`MAX_QUICK_TRIGGER_CHARS`]. Devolve `None` se ficar vazio ou inválido.
pub fn sanitize_trigger(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let clipped: String = trimmed.chars().take(MAX_QUICK_TRIGGER_CHARS).collect();
    (!clipped.is_empty()).then_some(clipped)
}

/// Limpa a biblioteca antes de gravar: limites de tamanho, ids únicos, pasta existente, slots
/// válidos, gatilhos válidos e **no máximo um snippet por slot ou gatilho dentro de cada escopo**
/// (o primeiro da lista fica).
pub fn sanitize_library(lib: QuickLibrary) -> QuickLibrary {
    sanitize_library_with_trigger_warnings(lib).0
}

fn sanitize_library_with_trigger_warnings(
    lib: QuickLibrary,
) -> (QuickLibrary, usize, Vec<QuickImportWarning>) {
    let mut seen = HashSet::new();
    let mut folders = Vec::new();
    for mut f in lib.folders {
        f.id = f.id.trim().to_string();
        f.name = clip(&f.name, MAX_QUICK_NAME_CHARS);
        if f.id.is_empty() || f.name.is_empty() || !seen.insert(f.id.clone()) {
            continue;
        }
        f.icon = clip(&f.icon, 8);
        f.color = clip(&f.color, 16);
        f.scope = clean_scope(f.scope);
        f.app_filter = f.app_filter.sanitized();
        folders.push(f);
        if folders.len() >= MAX_QUICK_FOLDERS {
            break;
        }
    }
    let folder_ids: HashSet<&str> = folders.iter().map(|f| f.id.as_str()).collect();
    let folder_filters: HashMap<&str, &AppFilter> = folders
        .iter()
        .map(|f| (f.id.as_str(), &f.app_filter))
        .collect();

    let mut seen = HashSet::new();
    let mut taken: HashSet<(QuickScope, u8)> = HashSet::new();
    let mut taken_triggers: HashMap<(QuickScope, QuickTriggerMode, String), Vec<AppFilter>> =
        HashMap::new();
    let mut prompts = Vec::new();
    let mut dropped_triggers = 0usize;
    let mut warnings = Vec::new();
    for mut p in lib.prompts {
        p.id = p.id.trim().to_string();
        p.text = p.text.chars().take(MAX_QUICK_TEXT_CHARS).collect();
        if p.id.is_empty() || p.text.trim().is_empty() || !seen.insert(p.id.clone()) {
            continue;
        }
        p.title = resolve_snippet_title(&p.title, &p.text);
        p.icon = clip(&p.icon, 8);
        p.color = clip(&p.color, 16);
        p.scope = clean_scope(p.scope);
        p.app_filter = p.app_filter.sanitized();
        p.folder_id = p.folder_id.filter(|id| folder_ids.contains(id.as_str()));
        p.pin_slot = p.pin_slot.filter(|s| (1..=SLOT_COUNT as u8).contains(s));
        if let Some(slot) = p.pin_slot
            && !taken.insert((p.scope.clone(), slot))
        {
            p.pin_slot = None;
        }
        let effective_filter = effective_app_filter(
            p.folder_id
                .as_deref()
                .and_then(|id| folder_filters.get(id).copied()),
            &p.app_filter,
        );
        let raw_trigger = p.trigger.take();
        if let Some(raw_trig) = raw_trigger {
            let trimmed = raw_trig.trim();
            if !trimmed.is_empty() {
                match p.trigger_mode {
                    QuickTriggerMode::Literal => match sanitize_trigger(trimmed) {
                        Some(valid) => {
                            let key = (
                                p.scope.clone(),
                                QuickTriggerMode::Literal,
                                valid.to_lowercase(),
                            );
                            let existing_filters = taken_triggers.entry(key).or_default();
                            if existing_filters
                                .iter()
                                .any(|existing| app_filters_conflict(existing, &effective_filter))
                            {
                                dropped_triggers += 1;
                                warnings.push(QuickImportWarning {
                                    snippet_id: p.id.clone(),
                                    snippet_title: p.title.clone(),
                                    kind: QuickImportWarningKind::DuplicateTriggerInFile {
                                        trigger: valid,
                                    },
                                });
                            } else {
                                existing_filters.push(effective_filter);
                                p.trigger = Some(valid);
                            }
                        }
                        None => {
                            dropped_triggers += 1;
                            warnings.push(QuickImportWarning {
                                snippet_id: p.id.clone(),
                                snippet_title: p.title.clone(),
                                kind: QuickImportWarningKind::InvalidTrigger {
                                    trigger: trimmed.to_string(),
                                },
                            });
                        }
                    },
                    QuickTriggerMode::Regex => match validate_regex_trigger(trimmed) {
                        Ok(_) => {
                            let valid = trimmed.to_string();
                            let key = (p.scope.clone(), QuickTriggerMode::Regex, valid.clone());
                            let existing_filters = taken_triggers.entry(key).or_default();
                            if existing_filters
                                .iter()
                                .any(|existing| app_filters_conflict(existing, &effective_filter))
                            {
                                dropped_triggers += 1;
                                warnings.push(QuickImportWarning {
                                    snippet_id: p.id.clone(),
                                    snippet_title: p.title.clone(),
                                    kind: QuickImportWarningKind::DuplicateTriggerInFile {
                                        trigger: valid,
                                    },
                                });
                            } else {
                                existing_filters.push(effective_filter);
                                p.trigger = Some(valid);
                            }
                        }
                        Err(err) => {
                            dropped_triggers += 1;
                            p.trigger_mode = QuickTriggerMode::Literal;
                            warnings.push(QuickImportWarning {
                                snippet_id: p.id.clone(),
                                snippet_title: p.title.clone(),
                                kind: QuickImportWarningKind::InvalidRegexTrigger {
                                    trigger: trimmed.to_string(),
                                    reason: err.to_string(),
                                },
                            });
                        }
                    },
                }
            }
        }
        p.revisions = sanitize_revisions(p.revisions);
        prompts.push(p);
        if prompts.len() >= MAX_QUICK_PROMPTS {
            break;
        }
    }
    (
        QuickLibrary { folders, prompts },
        dropped_triggers,
        warnings,
    )
}

/// Snippets visíveis no projeto atual: os globais e os do projeto.
pub fn visible_prompts<'a>(
    prompts: &'a [QuickPrompt],
    project_key: Option<&str>,
) -> Vec<&'a QuickPrompt> {
    prompts
        .iter()
        .filter(|p| p.scope.applies_to(project_key))
        .collect()
}

/// Pastas visíveis no projeto atual.
pub fn visible_folders<'a>(
    folders: &'a [QuickFolder],
    project_key: Option<&str>,
) -> Vec<&'a QuickFolder> {
    folders
        .iter()
        .filter(|f| f.scope.applies_to(project_key))
        .collect()
}

/// Resolve os 8 slots fixos de forma **determinística e posicional**.
///
/// - A posição `i` (slot `i+1`) só depende de quem tem `pin_slot == i+1`; nada é compactado.
/// - Num mesmo slot, o snippet do projeto vence o global.
/// - Se houver empate dentro do mesmo escopo (dados não sanitizados), vence o mais novo e,
///   persistindo o empate, o de menor `id`.
pub fn resolve_slots<'a>(
    prompts: &'a [QuickPrompt],
    project_key: Option<&str>,
) -> [Option<&'a QuickPrompt>; SLOT_COUNT] {
    let mut slots: [Option<&QuickPrompt>; SLOT_COUNT] = [None; SLOT_COUNT];
    for (i, slot) in slots.iter_mut().enumerate() {
        let n = (i + 1) as u8;
        let best = |project_scope: bool| {
            prompts
                .iter()
                .filter(|p| {
                    p.pin_slot == Some(n)
                        && p.scope.applies_to(project_key)
                        && !p.scope.is_global() == project_scope
                })
                .max_by(|a, b| {
                    a.updated_at
                        .cmp(&b.updated_at)
                        .then_with(|| b.id.cmp(&a.id))
                })
        };
        *slot = best(true).or_else(|| best(false));
    }
    slots
}

/// Fixa `id` no slot `slot` (ou desafixa com `None`). Quem já ocupava o slot **no mesmo escopo**
/// é desafixado; nenhum outro slot é tocado. Devolve `false` se o `id` não existe ou o slot é
/// inválido.
pub fn assign_slot(prompts: &mut [QuickPrompt], id: &str, slot: Option<u8>, now: i64) -> bool {
    if slot.is_some_and(|s| !(1..=SLOT_COUNT as u8).contains(&s)) {
        return false;
    }
    let Some(scope) = prompts.iter().find(|p| p.id == id).map(|p| p.scope.clone()) else {
        return false;
    };
    for p in prompts.iter_mut() {
        if slot.is_some() && p.id != id && p.scope == scope && p.pin_slot == slot {
            p.pin_slot = None;
            p.updated_at = now;
        }
        if p.id == id && p.pin_slot != slot {
            p.pin_slot = slot;
            p.updated_at = now;
        }
    }
    true
}

/// Texto pronto para entregar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickRun {
    pub text: String,
    pub mode: DeliveryMode,
}

/// Expande as variáveis vivas e devolve o que entregar. Sem I/O: o custo é só o do texto.
pub fn run_quick(prompt: &QuickPrompt, vars: &Variables) -> QuickRun {
    QuickRun {
        text: expand(&prompt.text, vars),
        mode: prompt.delivery_mode,
    }
}

/// Busca um snippet na lista por `title`, `trigger` ou `id` (case-insensitive).
pub fn lookup_snippet_in_prompts<'a>(prompts: &'a [QuickPrompt], target: &str) -> Option<&'a str> {
    let wanted = target.trim();
    prompts
        .iter()
        .find(|p| {
            p.title.eq_ignore_ascii_case(wanted)
                || p.trigger
                    .as_deref()
                    .is_some_and(|t| t.eq_ignore_ascii_case(wanted))
                || p.id.eq_ignore_ascii_case(wanted)
        })
        .map(|p| p.text.as_str())
}

/// Expande apenas referências de snippets aninhados (`{{snippet:...}}`) de `prompt` usando
/// `prompts`, preservando variáveis vivas e campos de formulário para inspeção ou preview.
pub fn inline_prompt_snippets(prompt: &QuickPrompt, prompts: &[QuickPrompt]) -> String {
    let lookup = |target: &str| lookup_snippet_in_prompts(prompts, target);
    let mut seeds = vec![prompt.id.as_str(), prompt.title.as_str()];
    if let Some(t) = prompt.trigger.as_deref() {
        seeds.push(t);
    }
    inline_snippets_seeded(&prompt.text, &seeds, &lookup)
}

/// Expande variáveis vivas e referências de snippets aninhados (`{{snippet:...}}`) usando a
/// biblioteca atual, com limite de profundidade 4 e proteção contra ciclos.
pub fn run_quick_with_library(
    prompt: &QuickPrompt,
    library: &QuickLibrary,
    vars: &Variables,
) -> QuickRun {
    let lookup = |target: &str| lookup_snippet_in_prompts(&library.prompts, target);
    let mut seeds = vec![prompt.id.as_str(), prompt.title.as_str()];
    if let Some(t) = prompt.trigger.as_deref() {
        seeds.push(t);
    }
    QuickRun {
        text: crate::variables::expand_with_snippets_seeded(&prompt.text, vars, &seeds, &lookup),
        mode: prompt.delivery_mode,
    }
}

/// Filtro de escopo para busca de Quick Prompts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum QuickScopeFilter {
    #[default]
    All,
    Project,
    Global,
}

impl QuickScopeFilter {
    fn matches(self, scope: &QuickScope) -> bool {
        match self {
            QuickScopeFilter::All => true,
            QuickScopeFilter::Project => !scope.is_global(),
            QuickScopeFilter::Global => scope.is_global(),
        }
    }
}

/// Resultado ranqueado de [`search_quick_prompts`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickPromptMatch<'a> {
    pub prompt: &'a QuickPrompt,
    pub folder_name: Option<&'a str>,
    pub score: i32,
}

/// Normaliza texto para busca local: minúsculas e remoção de acentos/diacríticos comuns.
fn fold_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars().flat_map(char::to_lowercase) {
        if ('\u{0300}'..='\u{036F}').contains(&ch) {
            continue;
        }
        let folded = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ý' | 'ÿ' => 'y',
            other => other,
        };
        out.push(folded);
    }
    out
}

/// Índice pré-normalizado de pastas e snippets para evitar recomputar [`fold_text`]
/// a cada frame ou tecla digitada na busca de Quick Prompts.
#[derive(Debug, Clone, Default)]
pub struct QuickSearchIndex {
    folders: Vec<IndexedFolder>,
    prompts: Vec<IndexedPrompt>,
}

#[derive(Debug, Clone)]
struct IndexedFolder {
    id: String,
    name_folded: String,
}

#[derive(Debug, Clone)]
struct IndexedPrompt {
    id: String,
    title_folded: String,
    trigger_folded: String,
    text_folded: String,
}

impl QuickSearchIndex {
    /// Constrói o índice pré-normalizado a partir da biblioteca atual.
    pub fn new(lib: &QuickLibrary) -> Self {
        let folders = lib
            .folders
            .iter()
            .map(|f| IndexedFolder {
                id: f.id.clone(),
                name_folded: fold_text(&f.name),
            })
            .collect();
        let prompts = lib
            .prompts
            .iter()
            .map(|p| IndexedPrompt {
                id: p.id.clone(),
                title_folded: fold_text(&p.title),
                trigger_folded: p.trigger.as_deref().map(fold_text).unwrap_or_default(),
                text_folded: fold_text(&p.text),
            })
            .collect();
        Self { folders, prompts }
    }

    fn matches_library(&self, lib: &QuickLibrary) -> bool {
        self.prompts.len() == lib.prompts.len()
            && self.folders.len() == lib.folders.len()
            && self
                .prompts
                .iter()
                .zip(&lib.prompts)
                .all(|(indexed, prompt)| indexed.id == prompt.id)
            && self
                .folders
                .iter()
                .zip(&lib.folders)
                .all(|(indexed, folder)| indexed.id == folder.id)
    }

    /// Executa a busca de Quick Prompts usando textos pré-normalizados, com a mesma
    /// semântica de ranqueamento e desempate de [`search_quick_prompts`].
    ///
    /// Se o índice estiver dessincronizado com `lib` (por exemplo, mutação direta em testes),
    /// recua automaticamente para [`search_quick_prompts`].
    pub fn search<'a>(
        &self,
        lib: &'a QuickLibrary,
        project_key: Option<&str>,
        scope: QuickScopeFilter,
        query: &str,
    ) -> Vec<QuickPromptMatch<'a>> {
        search_quick_prompts_impl(
            lib,
            self.matches_library(lib).then_some(self),
            project_key,
            scope,
            query,
        )
    }
}

fn project_boost(prompt: &QuickPrompt) -> i32 {
    if !prompt.scope.is_global() { 45 } else { 0 }
}

fn slot_boost(prompt: &QuickPrompt) -> i32 {
    prompt
        .pin_slot
        .map_or(0, |s| 30 + (SLOT_COUNT as i32 + 1 - i32::from(s)))
}

fn score_term_in_trigger(trigger_folded: &str, term: &str) -> i32 {
    if trigger_folded.is_empty() {
        0
    } else if trigger_folded == term {
        160
    } else if trigger_folded.starts_with(term) {
        130
    } else if trigger_folded.contains(term) {
        90
    } else {
        0
    }
}

fn score_term_in_title(title_folded: &str, term: &str) -> i32 {
    if title_folded.starts_with(term) {
        120
    } else if title_folded.split_whitespace().any(|w| w.starts_with(term)) {
        100
    } else if title_folded.contains(term) {
        80
    } else {
        0
    }
}

fn score_term_in_folder(folder_folded: &str, term: &str) -> i32 {
    if folder_folded.is_empty() {
        0
    } else if folder_folded.starts_with(term) {
        60
    } else if folder_folded.contains(term) {
        40
    } else {
        0
    }
}

fn title_phrase_bonus(title_folded: &str, normalized_query: &str) -> i32 {
    if title_folded == normalized_query {
        500
    } else if title_folded.starts_with(normalized_query) {
        350
    } else if title_folded
        .split_whitespace()
        .any(|w| w.starts_with(normalized_query))
    {
        220
    } else {
        0
    }
}

fn sort_matches(matches: &mut [QuickPromptMatch<'_>]) {
    matches.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| {
                a.prompt
                    .pin_slot
                    .unwrap_or(u8::MAX)
                    .cmp(&b.prompt.pin_slot.unwrap_or(u8::MAX))
            })
            .then_with(|| b.prompt.updated_at.cmp(&a.prompt.updated_at))
            .then_with(|| a.prompt.id.cmp(&b.prompt.id))
    });
}

fn search_empty_query<'a>(
    lib: &'a QuickLibrary,
    project_key: Option<&str>,
    scope: QuickScopeFilter,
) -> Vec<QuickPromptMatch<'a>> {
    let folder_names: HashMap<&str, &str> = lib
        .folders
        .iter()
        .filter(|f| f.scope.applies_to(project_key))
        .map(|f| (f.id.as_str(), f.name.as_str()))
        .collect();

    let mut matches: Vec<QuickPromptMatch<'a>> = lib
        .prompts
        .iter()
        .filter(|p| p.scope.applies_to(project_key) && scope.matches(&p.scope))
        .map(|prompt| {
            let folder_name = prompt
                .folder_id
                .as_deref()
                .and_then(|id| folder_names.get(id).copied());
            let empty_score = if prompt.pin_slot.is_some() { 200 } else { 0 }
                + slot_boost(prompt)
                + if !prompt.scope.is_global() { 100 } else { 0 };
            QuickPromptMatch {
                prompt,
                folder_name,
                score: empty_score,
            }
        })
        .collect();

    sort_matches(&mut matches);
    matches
}

fn search_quick_prompts_impl<'a>(
    lib: &'a QuickLibrary,
    index: Option<&QuickSearchIndex>,
    project_key: Option<&str>,
    scope: QuickScopeFilter,
    query: &str,
) -> Vec<QuickPromptMatch<'a>> {
    let query_folded = fold_text(query);
    let terms: Vec<&str> = query_folded.split_whitespace().collect();
    if terms.is_empty() {
        return search_empty_query(lib, project_key, scope);
    }

    let folder_map: HashMap<&'a str, (&'a str, Cow<'_, str>)> = lib
        .folders
        .iter()
        .enumerate()
        .filter(|(_, f)| f.scope.applies_to(project_key))
        .map(|(i, f)| {
            let name_folded = match index {
                Some(idx) => Cow::Borrowed(idx.folders[i].name_folded.as_str()),
                None => Cow::Owned(fold_text(&f.name)),
            };
            (f.id.as_str(), (f.name.as_str(), name_folded))
        })
        .collect();

    let normalized_query = terms.join(" ");

    let mut matches: Vec<QuickPromptMatch<'a>> = lib
        .prompts
        .iter()
        .enumerate()
        .filter(|(_, p)| p.scope.applies_to(project_key) && scope.matches(&p.scope))
        .filter_map(|(i, prompt)| {
            let folder_info = prompt
                .folder_id
                .as_deref()
                .and_then(|id| folder_map.get(id));
            let folder_name = folder_info.map(|(name, _)| *name);
            let folder_folded = folder_info.map_or("", |(_, folded)| folded.as_ref());

            let indexed = index.map(|idx| &idx.prompts[i]);
            let title_folded: Cow<'_, str> = match indexed {
                Some(ip) => Cow::Borrowed(ip.title_folded.as_str()),
                None => Cow::Owned(fold_text(&prompt.title)),
            };
            let trigger_folded: Cow<'_, str> = match indexed {
                Some(ip) => Cow::Borrowed(ip.trigger_folded.as_str()),
                None => match prompt.trigger.as_deref() {
                    Some(t) => Cow::Owned(fold_text(t)),
                    None => Cow::Borrowed(""),
                },
            };
            let mut text_folded: Option<String> = None;

            let mut score = 0i32;
            for term in &terms {
                let mut term_score = score_term_in_trigger(&trigger_folded, term);
                if term_score == 0 {
                    term_score = score_term_in_title(&title_folded, term);
                }
                if term_score == 0 {
                    term_score = score_term_in_folder(folder_folded, term);
                }
                if term_score == 0 {
                    let body: &str = match indexed {
                        Some(ip) => ip.text_folded.as_str(),
                        None => text_folded
                            .get_or_insert_with(|| fold_text(&prompt.text))
                            .as_str(),
                    };
                    if body.contains(term) {
                        term_score = 20;
                    }
                }

                if term_score == 0 {
                    return None;
                }
                score += term_score;
            }

            score += title_phrase_bonus(&title_folded, &normalized_query)
                + project_boost(prompt)
                + slot_boost(prompt);

            Some(QuickPromptMatch {
                prompt,
                folder_name,
                score,
            })
        })
        .collect();

    sort_matches(&mut matches);
    matches
}

/// Busca pura e local sobre Quick Prompts visíveis no projeto atual.
///
/// Filtra por `scope` (`All`, `Project`, `Global`), casa termos de forma insensível a maiúsculas
/// e acentos em título, pasta e corpo, e ranqueia priorizando prefixo no título, prompts do
/// projeto ativo e slots fixos `1–8`.
pub fn search_quick_prompts<'a>(
    lib: &'a QuickLibrary,
    project_key: Option<&str>,
    scope: QuickScopeFilter,
    query: &str,
) -> Vec<QuickPromptMatch<'a>> {
    search_quick_prompts_impl(lib, None, project_key, scope, query)
}

/// Correspondência individual de gatilho inline no composer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineTriggerMatch<'a> {
    pub prompt: &'a QuickPrompt,
    pub trigger: &'a str,
    pub exact: bool,
}

/// Resultado da busca de gatilhos inline para o token final do rascunho.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineTriggerLookup<'a> {
    pub token: &'a str,
    pub range: Range<usize>,
    pub matches: Vec<InlineTriggerMatch<'a>>,
}

/// Extrai o token de gatilho terminado em `cursor_byte` quando ele começa no início do texto ou
/// logo após espaço em branco e `cursor_byte` está no fim de `draft` ou logo antes de espaço em
/// branco, retornando `(token, faixa_em_bytes)`.
///
/// Offsets fora de fronteira UTF-8 ou além de `draft.len()` são ajustados com segurança para baixo
/// até uma fronteira válida. Retorna `None` quando o cursor está no início do texto, logo após
/// espaço em branco ou no meio de uma palavra.
pub fn extract_trigger_token_at_cursor(
    draft: &str,
    cursor_byte: usize,
) -> Option<(&str, Range<usize>)> {
    let mut end = cursor_byte.min(draft.len());
    while end > 0 && !draft.is_char_boundary(end) {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let suffix = &draft[end..];
    if !suffix.is_empty() && !suffix.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let prefix = &draft[..end];
    if prefix.chars().last().is_some_and(char::is_whitespace) {
        return None;
    }
    let start = prefix.rfind(char::is_whitespace).map_or(0, |idx| {
        idx + prefix[idx..].chars().next().map_or(1, char::len_utf8)
    });
    let token = &prefix[start..];
    (!token.is_empty()).then_some((token, start..end))
}

/// Extrai o token final do rascunho quando ele começa no início do texto ou logo após espaço em
/// branco, retornando `(token, faixa_em_bytes)`. Retorna `None` se o rascunho estiver vazio ou
/// terminar com espaço em branco.
pub fn extract_trailing_trigger_token(draft: &str) -> Option<(&str, Range<usize>)> {
    extract_trigger_token_at_cursor(draft, draft.len())
}

/// Busca pura e local de gatilhos inline a partir do token final de `draft`.
///
/// Delega para [`match_inline_triggers_at`] com `cursor_byte = draft.len()`.
pub fn match_inline_triggers<'a>(
    prompts: &'a [QuickPrompt],
    project_key: Option<&str>,
    draft: &'a str,
) -> Option<InlineTriggerLookup<'a>> {
    match_inline_triggers_at(prompts, project_key, draft, draft.len())
}

/// Busca pura e local de gatilhos inline a partir do token terminado em `cursor_byte`.
///
/// - Só considera prompts aplicáveis a `project_key` que tenham `trigger`.
/// - Gatilhos do projeto ativo têm prioridade sobre gatilhos globais e sobrepõem gatilhos globais
///   com o mesmo texto (insensível a maiúsculas).
/// - Tokens iniciados por símbolo (como `:f` ou `/rev`) casam desde o 1º caractere; tokens
///   alfanuméricos exigem ao menos 2 caracteres (ou correspondência exata) para evitar ruído.
/// - Exige que `cursor_byte` esteja no fim de `draft` ou imediatamente antes de espaço em branco
///   para evitar disparos falsos durante edições no meio de uma palavra.
pub fn match_inline_triggers_at<'a>(
    prompts: &'a [QuickPrompt],
    project_key: Option<&str>,
    draft: &'a str,
    cursor_byte: usize,
) -> Option<InlineTriggerLookup<'a>> {
    let (token, range) = extract_trigger_token_at_cursor(draft, cursor_byte)?;
    let token_lower = token.to_lowercase();
    let token_chars = token.chars().count();
    let starts_with_symbol = token.chars().next().is_some_and(|c| !c.is_alphanumeric());

    let mut by_trigger: HashMap<String, InlineTriggerMatch<'a>> = HashMap::new();
    for prompt in prompts {
        if !prompt.scope.applies_to(project_key) {
            continue;
        }
        let Some(trigger) = prompt.trigger.as_deref() else {
            continue;
        };
        let trigger_lower = trigger.to_lowercase();
        if !trigger_lower.starts_with(&token_lower) {
            continue;
        }
        let exact = trigger_lower == token_lower;
        if !starts_with_symbol && token_chars < 2 && !exact {
            continue;
        }
        let candidate = InlineTriggerMatch {
            prompt,
            trigger,
            exact,
        };
        match by_trigger.get(&trigger_lower) {
            Some(existing) => {
                let candidate_is_project = !candidate.prompt.scope.is_global();
                let existing_is_project = !existing.prompt.scope.is_global();
                let better = (
                    candidate_is_project,
                    candidate.prompt.updated_at,
                    std::cmp::Reverse(candidate.prompt.id.as_str()),
                ) > (
                    existing_is_project,
                    existing.prompt.updated_at,
                    std::cmp::Reverse(existing.prompt.id.as_str()),
                );
                if better {
                    by_trigger.insert(trigger_lower, candidate);
                }
            }
            None => {
                by_trigger.insert(trigger_lower, candidate);
            }
        }
    }

    if by_trigger.is_empty() {
        return None;
    }

    let mut matches: Vec<InlineTriggerMatch<'a>> = by_trigger.into_values().collect();
    matches.sort_by(|a, b| {
        b.exact
            .cmp(&a.exact)
            .then_with(|| (!b.prompt.scope.is_global()).cmp(&(!a.prompt.scope.is_global())))
            .then_with(|| a.trigger.len().cmp(&b.trigger.len()))
            .then_with(|| a.trigger.to_lowercase().cmp(&b.trigger.to_lowercase()))
            .then_with(|| b.prompt.updated_at.cmp(&a.prompt.updated_at))
            .then_with(|| a.prompt.id.cmp(&b.prompt.id))
    });
    matches.truncate(MAX_INLINE_TRIGGER_MATCHES);

    Some(InlineTriggerLookup {
        token,
        range,
        matches,
    })
}

/// Substitui apenas `range` em `draft` por `replacement`, preservando o texto ao redor e
/// respeitando `{{cursor}}` via [`extract_cursor`]. Retorna `(texto_final, offset_do_cursor_em_bytes)`.
pub fn replace_trigger_token(
    draft: &str,
    range: Range<usize>,
    replacement: &str,
) -> (String, Option<usize>) {
    let (clean_replacement, rel_cursor) = extract_cursor(replacement);
    let mut start = range.start.min(draft.len());
    while start > 0 && !draft.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = range.end.min(draft.len()).max(start);
    while end < draft.len() && !draft.is_char_boundary(end) {
        end += 1;
    }
    let mut out = String::with_capacity(draft.len() - (end - start) + clean_replacement.len());
    out.push_str(&draft[..start]);
    out.push_str(&clean_replacement);
    let cursor = rel_cursor
        .map(|off| start + off)
        .or(Some(start + clean_replacement.len()));
    out.push_str(&draft[end..]);
    (out, cursor)
}

/// Modo Append: anexa `snippet` ao rascunho sem apagá-lo (linha em branco entre os dois).
pub fn append_to_draft(draft: &str, snippet: &str) -> String {
    if draft.trim().is_empty() {
        return snippet.to_string();
    }
    if snippet.is_empty() {
        return draft.to_string();
    }
    format!("{}\n\n{}", draft.trim_end(), snippet)
}

/// Deterministic ID for the built-in Starter Pack folder.
pub const STARTER_FOLDER_ID: &str = "starter-pack";

/// Built-in localized starter quick prompt library with deterministic IDs and slots 1–4 pinned.
///
/// 100% local (zero network calls); all templates use supported live variables
/// (`{{branch}}`, `{{workspace}}`, `{{clipboard}}`).
pub fn starter_pack(lang: crate::i18n::Lang, now: i64) -> QuickLibrary {
    use crate::i18n::Lang;

    let (folder_name, items): (&str, [(&str, &str, &str, u8); 4]) = match lang {
        Lang::PtBr => (
            "Pacote Inicial",
            [
                (
                    "starter-fix-bug",
                    "Corrigir Bug",
                    "Analise o problema na branch {{branch}} em {{workspace}} e proponha uma correção mínima com testes para:\n\n{{clipboard}}",
                    1,
                ),
                (
                    "starter-review-diff",
                    "Revisar Diff",
                    "Revise as alterações na branch {{branch}} em {{workspace}} buscando bugs, casos de borda e regressões:\n\n{{clipboard}}",
                    2,
                ),
                (
                    "starter-explain-code",
                    "Explicar Código",
                    "Explique o fluxo de controle, responsabilidades e efeitos colaterais deste código em {{workspace}}:\n\n{{clipboard}}",
                    3,
                ),
                (
                    "starter-refactor",
                    "Refatorar",
                    "Refatore o trecho abaixo em {{workspace}} para melhorar clareza e manutenção mantendo o comportamento:\n\n{{clipboard}}",
                    4,
                ),
            ],
        ),
        Lang::En => (
            "Starter Pack",
            [
                (
                    "starter-fix-bug",
                    "Fix Bug",
                    "Analyze the issue on branch {{branch}} in {{workspace}} and propose a minimal fix with tests for:\n\n{{clipboard}}",
                    1,
                ),
                (
                    "starter-review-diff",
                    "Review Diff",
                    "Review the changes on branch {{branch}} in {{workspace}} for bugs, edge cases, and regressions:\n\n{{clipboard}}",
                    2,
                ),
                (
                    "starter-explain-code",
                    "Explain Code",
                    "Explain the control flow, responsibilities, and side effects of this code from {{workspace}}:\n\n{{clipboard}}",
                    3,
                ),
                (
                    "starter-refactor",
                    "Refactor",
                    "Refactor the snippet below from {{workspace}} for clarity and maintainability while preserving behavior:\n\n{{clipboard}}",
                    4,
                ),
            ],
        ),
    };

    let folder = QuickFolder::new(STARTER_FOLDER_ID, folder_name, now);
    let mut prompts: Vec<QuickPrompt> = items
        .into_iter()
        .map(|(id, title, text, slot)| QuickPrompt {
            folder_id: Some(STARTER_FOLDER_ID.to_string()),
            pin_slot: Some(slot),
            ..QuickPrompt::new(id, title, text, now)
        })
        .collect();

    let context_folder = crate::quick_context::context_quality_folder(lang, now);
    prompts.extend(crate::quick_context::context_quality_prompts(lang, now));

    sanitize_library(QuickLibrary {
        folders: vec![folder, context_folder],
        prompts,
    })
}

/// Versão monotônica do pacote inicial embutido (incrementar ao adicionar novos starters).
pub const STARTER_PACK_VERSION: u32 = 1;

/// Subconjunto do pacote inicial com apenas a pasta `context-quality` e seus 25 starters,
/// usado na migração aditiva de usuários existentes sem re-adicionar starters originais apagados.
pub fn context_quality_starter_pack(lang: crate::i18n::Lang, now: i64) -> QuickLibrary {
    let context_folder = crate::quick_context::context_quality_folder(lang, now);
    let prompts = crate::quick_context::context_quality_prompts(lang, now);
    sanitize_library(QuickLibrary {
        folders: vec![context_folder],
        prompts,
    })
}

/// Retorna `true` se algum ID do `starter_pack` embutido estiver ausente em `library`.
pub fn has_missing_starters(library: &QuickLibrary) -> bool {
    let existing_ids: HashSet<&str> = library.prompts.iter().map(|p| p.id.as_str()).collect();
    starter_pack(crate::i18n::Lang::En, 0)
        .prompts
        .iter()
        .any(|p| !existing_ids.contains(p.id.as_str()))
}

/// Restores missing starter prompts/folder into `existing` without duplicating IDs or
/// overwriting existing user prompts or pinned slots.
pub fn merge_starter_pack(
    existing: QuickLibrary,
    lang: crate::i18n::Lang,
    now: i64,
) -> QuickLibrary {
    let (merged, _) = merge_imported_library(existing, starter_pack(lang, now));
    merged
}

/// Merges `imported` folders and prompts into `existing`, skipping duplicate IDs and
/// preserving existing pinned slots. Returns `(merged_library, added_prompt_count)`.
pub fn merge_imported_library(
    mut existing: QuickLibrary,
    imported: QuickLibrary,
) -> (QuickLibrary, usize) {
    let existing_folder_ids: HashSet<String> =
        existing.folders.iter().map(|f| f.id.clone()).collect();
    for folder in imported.folders {
        if !existing_folder_ids.contains(&folder.id) {
            existing.folders.push(folder);
        }
    }

    let existing_prompt_ids: HashSet<String> =
        existing.prompts.iter().map(|p| p.id.clone()).collect();
    let taken_slots: HashSet<(QuickScope, u8)> = existing
        .prompts
        .iter()
        .filter_map(|p| p.pin_slot.map(|slot| (p.scope.clone(), slot)))
        .collect();

    let mut added = 0usize;
    for mut prompt in imported.prompts {
        if existing_prompt_ids.contains(&prompt.id) {
            continue;
        }
        if let Some(slot) = prompt.pin_slot
            && taken_slots.contains(&(prompt.scope.clone(), slot))
        {
            prompt.pin_slot = None;
        }
        existing.prompts.push(prompt);
        added += 1;
    }

    let sanitized = sanitize_library(existing);
    (sanitized, added)
}

/// Resultado de mesclar uma biblioteca importada na biblioteca existente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickMergeReport {
    pub library: QuickLibrary,
    pub added: usize,
    pub dropped_triggers: usize,
    pub warnings: Vec<QuickImportWarning>,
}

/// Mescla `imported` em `existing` e informa quantos gatilhos importados foram descartados
/// por colisão de escopo durante a sanitização, junto dos avisos estruturados por snippet.
pub fn merge_imported_library_with_report(
    existing: QuickLibrary,
    imported: QuickLibrary,
) -> QuickMergeReport {
    let existing_prompt_ids: HashSet<String> =
        existing.prompts.iter().map(|p| p.id.clone()).collect();
    let imported_triggers: std::collections::HashMap<String, String> = imported
        .prompts
        .iter()
        .filter(|p| !existing_prompt_ids.contains(&p.id))
        .filter_map(|p| p.trigger.as_ref().map(|t| (p.id.clone(), t.clone())))
        .collect();

    let (library, added) = merge_imported_library(existing, imported);
    let warnings: Vec<QuickImportWarning> = library
        .prompts
        .iter()
        .filter_map(|p| {
            if p.trigger.is_some() {
                return None;
            }
            let trigger = imported_triggers.get(&p.id)?;
            Some(QuickImportWarning {
                snippet_id: p.id.clone(),
                snippet_title: p.title.clone(),
                kind: QuickImportWarningKind::CollidingTriggerInLibrary {
                    trigger: trigger.clone(),
                },
            })
        })
        .collect();
    let dropped_triggers = warnings.len();

    QuickMergeReport {
        library,
        added,
        dropped_triggers,
        warnings,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SimpleSnippetItem {
    #[serde(default)]
    id: Option<String>,
    #[serde(default, alias = "name")]
    title: String,
    #[serde(default, alias = "replace", alias = "content")]
    text: String,
    #[serde(default, alias = "keyword")]
    trigger: Option<String>,
}

/// Resultado da exportação de snippets (JSON ou Espanso YAML).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetExport {
    pub content: String,
    pub exported: usize,
    pub skipped_secrets: usize,
}

fn contains_secret_json<T: Serialize>(value: &T) -> bool {
    serde_json::to_string(value)
        .map(|s| crate::context::secrets::contains_secret(&s))
        .unwrap_or(false)
}

/// Serializa a biblioteca de Quick Prompts como `QuickLibrary` JSON, omitindo itens que
/// contenham segredos detectados por `contains_secret`.
pub fn export_quick_library_json(lib: &QuickLibrary) -> SnippetExport {
    let mut skipped_secrets = 0usize;
    let mut folders = Vec::with_capacity(lib.folders.len());
    for folder in &lib.folders {
        if contains_secret_json(folder) {
            skipped_secrets += 1;
            continue;
        }
        folders.push(folder.clone());
    }

    let mut prompts = Vec::with_capacity(lib.prompts.len());
    for prompt in &lib.prompts {
        if contains_secret_json(prompt) {
            skipped_secrets += 1;
            continue;
        }
        prompts.push(prompt.clone());
    }

    let clean = sanitize_library(QuickLibrary { folders, prompts });
    let exported = clean.prompts.len();
    if exported == 0 {
        return SnippetExport {
            content: String::new(),
            exported: 0,
            skipped_secrets,
        };
    }

    let content = serde_json::to_string_pretty(&clean).unwrap_or_default();
    SnippetExport {
        content,
        exported,
        skipped_secrets,
    }
}

fn yaml_double_quoted(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct EspansoFormField {
    field_type: Option<String>,
    multiline: bool,
    default: Option<String>,
    values: Vec<String>,
}

impl EspansoFormField {
    fn is_choice(&self) -> bool {
        self.field_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("choice") || t.eq_ignore_ascii_case("list"))
            || !self.values.is_empty()
    }

    fn is_unknown_type(&self) -> bool {
        self.field_type.as_deref().is_some_and(|t| {
            !t.is_empty()
                && !t.eq_ignore_ascii_case("text")
                && !t.eq_ignore_ascii_case("choice")
                && !t.eq_ignore_ascii_case("list")
        })
    }

    fn needs_yaml_entry(&self) -> bool {
        self.multiline || self.default.is_some() || (self.is_choice() && !self.values.is_empty())
    }
}

struct EspansoTranslatedBody {
    text: String,
    is_form: bool,
    fields: Vec<(String, EspansoFormField)>,
}

/// Retorna `true` se o template contiver pelo menos um campo interativo de formulário
/// (`{{input:...}}`, `{{input?:...}}`, `{{textarea:...}}`, `{{textarea?:...}}` ou `{{select:...}}`).
pub fn has_form_fields(template: &str) -> bool {
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find("}}") else { break };
        let token = rest[..end].trim();
        if parse_promptlens_input_token(token).is_some()
            || parse_promptlens_select_token(token).is_some()
        {
            return true;
        }
        rest = &rest[end + 2..];
    }
    false
}

/// Como [`has_form_fields`], mas também inspeciona snippets aninhados (`{{snippet:...}}`) até
/// profundidade 4 com proteção contra ciclos.
pub fn has_form_fields_with_prompts(prompt: &QuickPrompt, prompts: &[QuickPrompt]) -> bool {
    if has_form_fields(&prompt.text) {
        return true;
    }
    let inlined = inline_prompt_snippets(prompt, prompts);
    has_form_fields(&inlined)
}

fn parse_promptlens_input_token(token: &str) -> Option<(&str, Option<&str>, bool)> {
    let (multiline, body) = if let Some(rest) = token.strip_prefix("input:") {
        (false, rest)
    } else if let Some(rest) = token.strip_prefix("input?:") {
        (false, rest)
    } else if let Some(rest) = token.strip_prefix("textarea:") {
        (true, rest)
    } else {
        let rest = token.strip_prefix("textarea?:")?;
        (true, rest)
    };

    let (raw_name, raw_default) = match body.split_once('=') {
        Some((name, default)) => (name, Some(default)),
        None => (body, None),
    };
    let name = raw_name.trim();
    if name.is_empty() {
        return None;
    }
    let default = raw_default.map(str::trim).filter(|d| !d.is_empty());
    Some((name, default, multiline))
}

fn parse_promptlens_select_token(token: &str) -> Option<(Option<&str>, Vec<String>)> {
    let raw = token.strip_prefix("select:")?;
    let (label, options_raw) = match raw.split_once('=') {
        Some((lhs, rhs)) if !lhs.contains(',') && !lhs.trim().is_empty() => (Some(lhs.trim()), rhs),
        _ => (None, raw),
    };
    let options: Vec<String> = options_raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if options.is_empty() {
        return None;
    }
    Some((label, options))
}

fn sanitize_espanso_field_key(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = false;
    for ch in raw.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        fallback.to_string()
    } else {
        out
    }
}

fn register_espanso_field(
    fields: &mut Vec<(String, EspansoFormField)>,
    base_key: String,
    def: EspansoFormField,
) -> String {
    if let Some((existing_key, existing_def)) = fields.iter().find(|(k, _)| k == &base_key)
        && existing_def == &def
    {
        return existing_key.clone();
    }
    if !fields.iter().any(|(k, _)| k == &base_key) {
        fields.push((base_key.clone(), def));
        return base_key;
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base_key}_{suffix}");
        if let Some((existing_key, existing_def)) = fields.iter().find(|(k, _)| k == &candidate) {
            if existing_def == &def {
                return existing_key.clone();
            }
            suffix += 1;
            continue;
        }
        fields.push((candidate.clone(), def));
        return candidate;
    }
}

fn translate_prompt_to_espanso(text: &str) -> EspansoTranslatedBody {
    let mut out = String::with_capacity(text.len());
    let mut fields: Vec<(String, EspansoFormField)> = Vec::new();
    let mut is_form = false;
    let mut rest = text;

    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let token = after[..end].trim();
        if token.eq_ignore_ascii_case("cursor") {
            out.push_str("$|$");
        } else if let Some((name, default, multiline)) = parse_promptlens_input_token(token) {
            is_form = true;
            let base_key = sanitize_espanso_field_key(name, "field");
            let def = EspansoFormField {
                field_type: None,
                multiline,
                default: default.map(str::to_string),
                values: Vec::new(),
            };
            let key = register_espanso_field(&mut fields, base_key, def);
            out.push_str("[[");
            out.push_str(&key);
            out.push_str("]]");
        } else if let Some((label, options)) = parse_promptlens_select_token(token) {
            is_form = true;
            let base_key = label.map_or_else(
                || "choice".to_string(),
                |l| sanitize_espanso_field_key(l, "choice"),
            );
            let def = EspansoFormField {
                field_type: Some("choice".to_string()),
                multiline: false,
                default: None,
                values: options,
            };
            let key = register_espanso_field(&mut fields, base_key, def);
            out.push_str("[[");
            out.push_str(&key);
            out.push_str("]]");
        } else {
            out.push_str(&rest[start..start + 2 + end + 2]);
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);

    EspansoTranslatedBody {
        text: out,
        is_form,
        fields,
    }
}

fn espanso_trigger_slug(prompt: &QuickPrompt, used: &mut HashSet<String>) -> String {
    let base_trigger = prompt
        .trigger
        .as_deref()
        .and_then(sanitize_trigger)
        .unwrap_or_else(|| {
            let source = if prompt.title.trim().is_empty() {
                prompt.id.as_str()
            } else {
                prompt.title.as_str()
            };
            let mut base = String::new();
            let mut prev_dash = false;
            for ch in source.chars() {
                if ch.is_ascii_alphanumeric() {
                    base.push(ch.to_ascii_lowercase());
                    prev_dash = false;
                } else if !prev_dash && !base.is_empty() {
                    base.push('-');
                    prev_dash = true;
                }
                if base.len() >= 32 {
                    break;
                }
            }
            while base.ends_with('-') {
                base.pop();
            }
            if base.is_empty() {
                base.push_str("snippet");
            }
            format!(":{base}")
        });

    if used.insert(base_trigger.to_lowercase()) {
        return base_trigger;
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base_trigger}-{suffix}");
        if used.insert(candidate.to_lowercase()) {
            return candidate;
        }
        suffix += 1;
    }
}

fn can_use_yaml_block_scalar(text: &str) -> bool {
    text.contains('\n')
        && !text.contains('\r')
        && !text.ends_with('\n')
        && !text.starts_with([' ', '\t', '\n'])
}

fn write_yaml_text_field(out: &mut String, key: &str, text: &str) {
    if can_use_yaml_block_scalar(text) {
        out.push_str("    ");
        out.push_str(key);
        out.push_str(": |-\n");
        for line in text.split('\n') {
            if line.is_empty() {
                out.push('\n');
            } else {
                out.push_str("      ");
                out.push_str(line);
                out.push('\n');
            }
        }
    } else {
        out.push_str("    ");
        out.push_str(key);
        out.push_str(": ");
        out.push_str(&yaml_double_quoted(text));
        out.push('\n');
    }
}

/// Serializa a biblioteca de Quick Prompts no formato Espanso (`matches:`), compatível com
/// `parse_espanso_yaml` e Espanso Forms, omitindo snippets vazios ou com segredos.
pub fn export_espanso_yaml(lib: &QuickLibrary) -> SnippetExport {
    let mut skipped_secrets = 0usize;
    let mut exported = 0usize;
    let mut used_triggers = HashSet::new();
    let mut out = String::from("# Exported by PromptLens (Espanso matches format)\nmatches:\n");

    for prompt in &lib.prompts {
        if prompt.text.trim().is_empty() {
            continue;
        }
        if crate::context::secrets::contains_secret(&prompt.title)
            || crate::context::secrets::contains_secret(&prompt.text)
            || prompt
                .trigger
                .as_deref()
                .is_some_and(crate::context::secrets::contains_secret)
        {
            skipped_secrets += 1;
            continue;
        }

        if prompt.trigger_mode.is_regex()
            && let Some(pattern) = prompt
                .trigger
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            out.push_str("  - regex: ");
            out.push_str(&yaml_double_quoted(pattern));
            out.push('\n');
        } else {
            let trigger = espanso_trigger_slug(prompt, &mut used_triggers);
            out.push_str("  - trigger: ");
            out.push_str(&yaml_double_quoted(&trigger));
            out.push('\n');
        }

        let title = prompt.title.trim();
        if !title.is_empty() {
            out.push_str("    label: ");
            out.push_str(&yaml_double_quoted(title));
            out.push('\n');
        }

        let translated = translate_prompt_to_espanso(&prompt.text);
        if translated.is_form {
            write_yaml_text_field(&mut out, "form", &translated.text);
            if translated.fields.iter().any(|(_, f)| f.needs_yaml_entry()) {
                out.push_str("    form_fields:\n");
                for (key, field) in &translated.fields {
                    if !field.needs_yaml_entry() {
                        continue;
                    }
                    out.push_str("      ");
                    out.push_str(key);
                    out.push_str(":\n");
                    if field.is_choice() && !field.values.is_empty() {
                        out.push_str("        type: choice\n");
                        out.push_str("        values:\n");
                        for val in &field.values {
                            out.push_str("          - ");
                            out.push_str(&yaml_double_quoted(val));
                            out.push('\n');
                        }
                    } else {
                        if field.multiline {
                            out.push_str("        multiline: true\n");
                        }
                        if let Some(default) = &field.default {
                            out.push_str("        default: ");
                            out.push_str(&yaml_double_quoted(default));
                            out.push('\n');
                        }
                    }
                }
            }
        } else {
            write_yaml_text_field(&mut out, "replace", &translated.text);
        }

        exported += 1;
    }

    if exported == 0 {
        return SnippetExport {
            content: String::new(),
            exported: 0,
            skipped_secrets,
        };
    }

    SnippetExport {
        content: out,
        exported,
        skipped_secrets,
    }
}

/// Resultado da importação de snippets com contadores e avisos estruturados de conversão.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuickImportReport {
    pub library: QuickLibrary,
    pub dropped_triggers: usize,
    pub unsupported_placeholders: usize,
    pub warnings: Vec<QuickImportWarning>,
}

impl QuickImportReport {
    pub fn warning_count(&self) -> usize {
        self.dropped_triggers + self.unsupported_placeholders
    }
}

/// Parses imported snippets from:
/// - PromptLens Sync JSON (`SyncFile` with `quickFolders` / `quickPrompts`)
/// - PromptLens `QuickLibrary` JSON (`{ "folders": [...], "prompts": [...] }`)
/// - Simple JSON snippet array (`[{ "title" | "name", "text", "trigger" | "keyword" }]`)
/// - Espanso YAML match files (`matches:` with `trigger`/`triggers`, optional `label`, `replace`)
pub fn parse_imported_snippets(
    raw: &str,
    filename_hint: Option<&str>,
    now: i64,
) -> std::result::Result<QuickLibrary, String> {
    parse_imported_snippets_with_report(raw, filename_hint, now).map(|report| report.library)
}

/// Parses imported snippets and returns conversion warnings (dropped triggers and
/// unsupported Raycast placeholders).
pub fn parse_imported_snippets_with_report(
    raw: &str,
    filename_hint: Option<&str>,
    now: i64,
) -> std::result::Result<QuickImportReport, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty snippet file".into());
    }

    let is_yaml_hint = filename_hint.is_some_and(|name| {
        let lower = name.to_ascii_lowercase();
        lower.ends_with(".yml") || lower.ends_with(".yaml")
    });

    if !is_yaml_hint && (trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return parse_json_snippets_with_report(trimmed, now);
    }

    if is_yaml_hint || trimmed.contains("matches:") {
        let report = parse_espanso_yaml_with_report(trimmed, now)?;
        if !report.library.prompts.is_empty() {
            return Ok(report);
        }
        return Err("no valid Espanso matches found".into());
    }

    // Fallback: attempt JSON even if leading BOM/whitespace differed, then Espanso YAML.
    parse_json_snippets_with_report(trimmed, now)
        .or_else(|_| parse_espanso_yaml_with_report(trimmed, now))
}

fn parse_json_snippets_with_report(
    raw: &str,
    now: i64,
) -> std::result::Result<QuickImportReport, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("invalid JSON: {e}"))?;

    if value.get("quickPrompts").is_some() || value.get("quickFolders").is_some() {
        let sync: crate::storage::sync::SyncFile = serde_json::from_value(value)
            .map_err(|e| format!("invalid PromptLens sync JSON: {e}"))?;
        let folders = sync
            .quick_folders
            .into_iter()
            .filter(|e| !e.deleted)
            .filter_map(|e| e.value)
            .collect();
        let prompts = sync
            .quick_prompts
            .into_iter()
            .filter(|e| !e.deleted)
            .filter_map(|e| e.value)
            .collect();
        let (library, dropped_triggers, warnings) =
            sanitize_library_with_trigger_warnings(QuickLibrary { folders, prompts });
        return Ok(QuickImportReport {
            library,
            dropped_triggers,
            unsupported_placeholders: 0,
            warnings,
        });
    }

    if value.get("prompts").is_some() || value.get("folders").is_some() {
        let lib: QuickLibrary =
            serde_json::from_value(value).map_err(|e| format!("invalid QuickLibrary JSON: {e}"))?;
        let (library, dropped_triggers, warnings) = sanitize_library_with_trigger_warnings(lib);
        return Ok(QuickImportReport {
            library,
            dropped_triggers,
            unsupported_placeholders: 0,
            warnings,
        });
    }

    if value.is_array() {
        let items: Vec<SimpleSnippetItem> = serde_json::from_value(value)
            .map_err(|e| format!("invalid snippet array JSON: {e}"))?;
        let mut prompts = Vec::new();
        let mut placeholder_warnings = Vec::new();
        for (idx, item) in items.into_iter().enumerate() {
            if item.text.trim().is_empty() {
                continue;
            }
            let (translated_text, unsupported_tokens) = translate_raycast_placeholders(&item.text);
            let id = item
                .id
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    format!(
                        "imported-json-{}-{idx}",
                        short_hash(&item.title, &translated_text)
                    )
                });
            let resolved_title = resolve_snippet_title(&item.title, &translated_text);
            if !unsupported_tokens.is_empty() {
                placeholder_warnings.push(QuickImportWarning {
                    snippet_id: id.clone(),
                    snippet_title: resolved_title,
                    kind: QuickImportWarningKind::UnsupportedPlaceholders {
                        tokens: unsupported_tokens,
                    },
                });
            }
            let mut prompt = QuickPrompt::new(id, item.title, translated_text, now);
            prompt.trigger = item.trigger;
            prompts.push(prompt);
        }
        let (library, dropped_triggers, mut warnings) =
            sanitize_library_with_trigger_warnings(QuickLibrary {
                folders: Vec::new(),
                prompts,
            });
        let surviving_ids: HashSet<&str> = library.prompts.iter().map(|p| p.id.as_str()).collect();
        let mut unsupported_placeholders = 0usize;
        for w in placeholder_warnings {
            if surviving_ids.contains(w.snippet_id.as_str()) {
                if let QuickImportWarningKind::UnsupportedPlaceholders { ref tokens } = w.kind {
                    unsupported_placeholders += tokens.len();
                }
                warnings.push(w);
            }
        }
        return Ok(QuickImportReport {
            library,
            dropped_triggers,
            unsupported_placeholders,
            warnings,
        });
    }

    Err("unrecognized JSON snippet format".into())
}

fn is_recognized_raycast_placeholder(name: &str) -> bool {
    matches!(
        name,
        "clipboard"
            | "cursor"
            | "date"
            | "time"
            | "datetime"
            | "selection"
            | "argument"
            | "uuid"
            | "snippet"
            | "day"
    )
}

fn find_raycast_placeholder_end(rest_after_open: &str) -> Option<usize> {
    let bytes = rest_after_open.as_bytes();
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            } else if matches!(b, b'\n' | b'\r') {
                return None;
            }
        } else {
            match b {
                b'}' => return Some(i),
                b'"' | b'\'' => quote = Some(b),
                b'{' | b'\n' | b'\r' => return None,
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn parse_raycast_argument_token(attrs: &str) -> Option<String> {
    let mut name: Option<String> = None;
    let mut default: Option<String> = None;
    let mut options: Option<String> = None;

    for (key, value) in parse_quoted_key_value_attrs(attrs)? {
        match key {
            "name" => name = Some(value),
            "default" => default = Some(value),
            "options" => options = Some(value),
            _ => return None,
        }
    }

    if let Some(raw_options) = options {
        let parsed_options: Vec<String> = raw_options
            .split(',')
            .map(sanitize_imported_form_part)
            .filter(|opt| !opt.is_empty())
            .collect();
        if !parsed_options.is_empty() {
            let clean_name = name
                .as_deref()
                .map(sanitize_imported_form_part)
                .filter(|s| !s.is_empty());
            return Some(match clean_name {
                Some(label) => format!("{{{{select:{label}={}}}}}", parsed_options.join(",")),
                None => format!("{{{{select:{}}}}}", parsed_options.join(",")),
            });
        }
    }

    let clean_name = name
        .as_deref()
        .map(sanitize_imported_form_part)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "argument".to_string());
    let clean_default = default
        .as_deref()
        .map(sanitize_imported_default)
        .filter(|d| !d.is_empty());
    Some(match clean_default {
        Some(def) => format!("{{{{input:{clean_name}={def}}}}}"),
        None => format!("{{{{input:{clean_name}}}}}"),
    })
}

fn validate_raycast_modifiers(mods: &[&str]) -> Option<String> {
    if mods.is_empty() {
        return Some(String::new());
    }
    let mut normalized = Vec::with_capacity(mods.len());
    for m in mods {
        let modifier = TokenModifier::parse(m)?;
        normalized.push(modifier.as_str());
    }
    Some(format!(" | {}", normalized.join(" | ")))
}

fn translate_raycast_date_like(name: &str, tail: &str) -> Option<String> {
    let (attr_part, mods) = split_head_and_modifiers(tail);
    let mod_suffix = validate_raycast_modifiers(&mods)?;
    let attrs = parse_quoted_key_value_attrs(attr_part)?;
    let mut parts = vec![name.to_string()];
    for (k, v) in attrs {
        if k.eq_ignore_ascii_case("offset") {
            if v.trim().is_empty() {
                return None;
            }
            parts.push(format!("offset=\"{}\"", v.replace('"', "\\\"")));
        } else if k.eq_ignore_ascii_case("format") && name != "day" {
            if v.trim().is_empty() {
                return None;
            }
            parts.push(format!("format=\"{}\"", v.replace('"', "\\\"")));
        } else {
            return None;
        }
    }
    Some(format!("{{{{{}{}}}}}", parts.join(" "), mod_suffix))
}

fn translate_raycast_snippet(tail: &str) -> Option<String> {
    let (attr_part, mods) = split_head_and_modifiers(tail);
    let mod_suffix = validate_raycast_modifiers(&mods)?;
    let attrs = parse_quoted_key_value_attrs(attr_part)?;
    let mut name: Option<String> = None;
    for (k, v) in attrs {
        if k.eq_ignore_ascii_case("name") {
            name = Some(v);
        } else {
            return None;
        }
    }
    let clean = name?.trim().to_string();
    if clean.is_empty() {
        return None;
    }
    Some(format!("{{{{snippet:{clean}{mod_suffix}}}}}"))
}

fn translate_raycast_placeholders(text: &str) -> (String, Vec<String>) {
    let mut out = String::with_capacity(text.len());
    let mut unsupported = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let Some(rel_brace) = text[i..].find('{') else {
            out.push_str(&text[i..]);
            break;
        };
        let brace = i + rel_brace;
        out.push_str(&text[i..brace]);

        // Preserve existing PromptLens double-brace tokens verbatim.
        if bytes.get(brace + 1) == Some(&b'{') {
            if let Some(rel_close) = text[brace + 2..].find("}}") {
                let end = brace + 2 + rel_close + 2;
                out.push_str(&text[brace..end]);
                i = end;
            } else {
                out.push_str("{{");
                i = brace + 2;
            }
            continue;
        }

        let after_open = &text[brace + 1..];
        let name_len = after_open
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        let name = &after_open[..name_len];
        let next_byte = after_open.as_bytes().get(name_len).copied();
        let valid_boundary = matches!(next_byte, Some(b'}' | b'|'))
            || next_byte.is_some_and(|b| b.is_ascii_whitespace());

        if !valid_boundary || !is_recognized_raycast_placeholder(name) {
            out.push('{');
            i = brace + 1;
            continue;
        }

        let Some(rel_end) = find_raycast_placeholder_end(after_open) else {
            out.push('{');
            i = brace + 1;
            continue;
        };

        let raw_token = &text[brace..brace + 1 + rel_end + 1];
        let tail = after_open[name_len..rel_end].trim();

        match name {
            "cursor" => {
                if tail.is_empty() {
                    out.push_str("{{cursor}}");
                } else {
                    out.push_str(raw_token);
                    unsupported.push(raw_token.to_string());
                }
            }
            "clipboard" | "selection" | "uuid" => {
                let (attr_part, mods) = split_head_and_modifiers(tail);
                if attr_part.is_empty()
                    && let Some(mod_suffix) = validate_raycast_modifiers(&mods)
                {
                    out.push_str(&format!("{{{{{name}{mod_suffix}}}}}"));
                } else {
                    out.push_str(raw_token);
                    unsupported.push(raw_token.to_string());
                }
            }
            "date" | "time" | "datetime" | "day" => {
                if let Some(translated) = translate_raycast_date_like(name, tail) {
                    out.push_str(&translated);
                } else {
                    out.push_str(raw_token);
                    unsupported.push(raw_token.to_string());
                }
            }
            "snippet" => {
                if let Some(translated) = translate_raycast_snippet(tail) {
                    out.push_str(&translated);
                } else {
                    out.push_str(raw_token);
                    unsupported.push(raw_token.to_string());
                }
            }
            "argument" => {
                if let Some(translated) = parse_raycast_argument_token(tail) {
                    out.push_str(&translated);
                } else {
                    out.push_str(raw_token);
                    unsupported.push(raw_token.to_string());
                }
            }
            _ => {
                out.push_str(raw_token);
                unsupported.push(raw_token.to_string());
            }
        }

        i = brace + 1 + rel_end + 1;
    }

    (out, unsupported)
}

fn short_hash(a: &str, b: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in a.as_bytes().iter().chain(b"\0").chain(b.as_bytes()) {
        h ^= u64::from(*byte);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:012x}")
}

fn unquote_yaml_scalar(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        let inner = &s[1..s.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        return out;
    }
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return s[1..s.len() - 1].replace("''", "'");
    }
    // Strip trailing inline comment for unquoted scalars (`value # comment`).
    if let Some(idx) = s.find(" #") {
        s[..idx].trim_end().to_string()
    } else {
        s.to_string()
    }
}

fn parse_inline_yaml_list(raw: &str) -> Option<Vec<String>> {
    let s = raw.trim();
    let inner = s.strip_prefix('[')?.strip_suffix(']')?;
    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    for ch in inner.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if in_double && ch == '\\' {
            current.push(ch);
            escaped = true;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            current.push(ch);
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            current.push(ch);
            continue;
        }
        if ch == ',' && !in_single && !in_double {
            let val = unquote_yaml_scalar(&current);
            if !val.is_empty() {
                items.push(val);
            }
            current.clear();
            continue;
        }
        current.push(ch);
    }
    let val = unquote_yaml_scalar(&current);
    if !val.is_empty() {
        items.push(val);
    }
    Some(items)
}

fn parse_inline_yaml_list_first(raw: &str) -> Option<String> {
    parse_inline_yaml_list(raw)?.into_iter().next()
}

fn is_yaml_block_indicator(val: &str) -> Option<&str> {
    let clean = val
        .split_once(" #")
        .map_or(val.trim(), |(head, _)| head.trim());
    matches!(clean, "|" | "|-" | "|+" | ">" | ">-" | ">+").then_some(clean)
}

fn parse_yaml_block_scalar(
    lines: &[&str],
    i: &mut usize,
    indicator: &str,
    field_indent: usize,
) -> Option<String> {
    let folded = indicator.starts_with('>');
    let mut block_lines: Vec<String> = Vec::new();
    let mut block_indent: Option<usize> = None;
    *i += 1;
    while *i < lines.len() {
        let bline = lines[*i];
        if bline.trim().is_empty() {
            block_lines.push(String::new());
            *i += 1;
            continue;
        }
        let bindent = bline.len() - bline.trim_start_matches(' ').len();
        if bindent <= field_indent {
            break;
        }
        let base = *block_indent.get_or_insert(bindent);
        // Nunca corta além do recuo real da linha: um recuo menor que o da
        // primeira linha cairia no meio de um caractere UTF-8.
        let cut = base.min(bindent);
        block_lines.push(bline[cut..].to_string());
        *i += 1;
    }
    while block_lines.last().is_some_and(|l| l.is_empty()) {
        block_lines.pop();
    }
    let joined = if folded {
        block_lines.join(" ")
    } else {
        block_lines.join("\n")
    };
    (!joined.trim().is_empty()).then_some(joined)
}

fn parse_yaml_scalar_or_block(
    lines: &[&str],
    i: &mut usize,
    val: &str,
    field_indent: usize,
) -> (Option<String>, bool) {
    if let Some(indicator) = is_yaml_block_indicator(val) {
        (
            parse_yaml_block_scalar(lines, i, indicator, field_indent),
            true,
        )
    } else {
        let v = unquote_yaml_scalar(val);
        ((!v.is_empty()).then_some(v), false)
    }
}

fn skip_yaml_nested_block(lines: &[&str], i: &mut usize, key_indent: usize, item_indent: usize) {
    *i += 1;
    while *i < lines.len() {
        let line = lines[*i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            *i += 1;
            continue;
        }
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        if indent > key_indent
            || (indent == key_indent && indent > item_indent && trimmed.starts_with('-'))
        {
            *i += 1;
        } else {
            break;
        }
    }
}

fn parse_yaml_multiline_list(
    lines: &[&str],
    i: &mut usize,
    key_indent: usize,
    item_indent: usize,
) -> Vec<String> {
    let mut values = Vec::new();
    *i += 1;
    while *i < lines.len() {
        let line = lines[*i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            *i += 1;
            continue;
        }
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        if indent > key_indent
            || (indent == key_indent && indent > item_indent && trimmed.starts_with('-'))
        {
            if let Some(rest) = trimmed.strip_prefix("- ") {
                let v = unquote_yaml_scalar(rest);
                if !v.is_empty() {
                    values.push(v);
                }
            }
            *i += 1;
        } else {
            break;
        }
    }
    values
}

fn parse_espanso_form_fields_block(
    lines: &[&str],
    i: &mut usize,
    form_fields_indent: usize,
) -> HashMap<String, EspansoFormField> {
    let mut fields: HashMap<String, EspansoFormField> = HashMap::new();
    let mut field_entry_indent: Option<usize> = None;
    let mut current_field_name: Option<String> = None;

    *i += 1;
    while *i < lines.len() {
        let line = lines[*i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            *i += 1;
            continue;
        }
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        if indent <= form_fields_indent {
            break;
        }
        let entry_indent = *field_entry_indent.get_or_insert(indent);
        if indent == entry_indent {
            if let Some((raw_name, _)) = trimmed.split_once(':') {
                let name = unquote_yaml_scalar(raw_name);
                if !name.is_empty() {
                    fields.entry(name.clone()).or_default();
                    current_field_name = Some(name);
                } else {
                    current_field_name = None;
                }
            }
            *i += 1;
            continue;
        }

        if let Some(field_name) = current_field_name.as_ref()
            && let Some((prop_key, prop_rest)) = trimmed.split_once(':')
        {
            let prop_key = prop_key.trim();
            let prop_val = prop_rest.trim();
            let prop_indent = indent;
            if let Some(field) = fields.get_mut(field_name) {
                match prop_key {
                    "type" => {
                        let v = unquote_yaml_scalar(prop_val);
                        if !v.is_empty() {
                            field.field_type = Some(v);
                        }
                    }
                    "multiline" => {
                        let v = unquote_yaml_scalar(prop_val);
                        field.multiline = v.eq_ignore_ascii_case("true");
                    }
                    "default" => {
                        let (parsed, consumed_block) =
                            parse_yaml_scalar_or_block(lines, i, prop_val, prop_indent);
                        if let Some(v) = parsed {
                            field.default = Some(v);
                        }
                        if consumed_block {
                            continue;
                        }
                    }
                    "values" => {
                        if let Some(list) = parse_inline_yaml_list(prop_val) {
                            field.values = list;
                        } else if let Some(indicator) = is_yaml_block_indicator(prop_val) {
                            if let Some(block) =
                                parse_yaml_block_scalar(lines, i, indicator, prop_indent)
                            {
                                field.values = block
                                    .lines()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_string)
                                    .collect();
                            }
                            continue;
                        } else if prop_val.is_empty() {
                            field.values =
                                parse_yaml_multiline_list(lines, i, prop_indent, entry_indent);
                            continue;
                        } else {
                            let v = unquote_yaml_scalar(prop_val);
                            field.values = v
                                .lines()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect();
                        }
                    }
                    _ => {
                        if prop_val.is_empty() {
                            skip_yaml_nested_block(lines, i, prop_indent, entry_indent);
                            continue;
                        }
                    }
                }
            }
        }
        *i += 1;
    }

    fields
}

fn sanitize_imported_form_part(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = false;
    for ch in raw.chars() {
        let replace_with_space = matches!(ch, ',' | '=' | '{' | '}' | '\r' | '\n');
        if replace_with_space || ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn sanitize_imported_default(raw: &str) -> String {
    raw.replace(['{', '}', '\r', '\n'], " ").trim().to_string()
}

fn translate_espanso_cursor(text: &str) -> String {
    text.replace("$|$", "{{cursor}}")
}

fn translate_espanso_form_to_promptlens(
    form: &str,
    fields: &HashMap<String, EspansoFormField>,
) -> String {
    let mut out = String::with_capacity(form.len());
    let mut rest = form;

    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let raw_token = &rest[start..start + 2 + end + 2];
        let raw_name = after[..end].trim();

        let valid_placeholder =
            !raw_name.is_empty() && !raw_name.contains(['[', ']', '{', '}', '\r', '\n']);
        if !valid_placeholder {
            out.push_str(raw_token);
            rest = &after[end + 2..];
            continue;
        }

        let field_def = fields.get(raw_name);
        if field_def.is_some_and(EspansoFormField::is_unknown_type) {
            out.push_str(raw_token);
            rest = &after[end + 2..];
            continue;
        }

        let clean_name = sanitize_imported_form_part(raw_name);
        if clean_name.is_empty() {
            out.push_str(raw_token);
            rest = &after[end + 2..];
            continue;
        }

        match field_def {
            Some(def) if def.is_choice() => {
                let options: Vec<String> = def
                    .values
                    .iter()
                    .map(|v| sanitize_imported_form_part(v))
                    .filter(|v| !v.is_empty())
                    .collect();
                if options.is_empty() {
                    out.push_str(&format!("{{{{input:{clean_name}}}}}"));
                } else {
                    out.push_str(&format!(
                        "{{{{select:{clean_name}={}}}}}",
                        options.join(",")
                    ));
                }
            }
            Some(def) => {
                let kind = if def.multiline { "textarea" } else { "input" };
                let clean_default = def
                    .default
                    .as_deref()
                    .map(sanitize_imported_default)
                    .filter(|d| !d.is_empty());
                if let Some(default) = clean_default {
                    out.push_str(&format!("{{{{{kind}:{clean_name}={default}}}}}"));
                } else {
                    out.push_str(&format!("{{{{{kind}:{clean_name}}}}}"));
                }
            }
            None => {
                out.push_str(&format!("{{{{input:{clean_name}}}}}"));
            }
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    translate_espanso_cursor(&out)
}

#[derive(Default)]
struct EspansoVar {
    name: String,
    kind: String,
    format: Option<String>,
    offset: Option<String>,
    echo: Option<String>,
    choices: Vec<String>,
}

#[derive(Default)]
struct EspansoMatch {
    trigger: Option<String>,
    regex: Option<String>,
    label: Option<String>,
    replace: Option<String>,
    form: Option<String>,
    form_fields: HashMap<String, EspansoFormField>,
    vars: Vec<EspansoVar>,
}

fn parse_espanso_vars_block(
    lines: &[&str],
    i: &mut usize,
    vars_key_indent: usize,
) -> Vec<EspansoVar> {
    let mut vars: Vec<EspansoVar> = Vec::new();
    let mut current: Option<EspansoVar> = None;
    let mut var_item_indent: Option<usize> = None;
    let mut in_choices = false;
    let mut choices_indent = 0usize;

    *i += 1;
    while *i < lines.len() {
        let line = lines[*i];
        let trimmed = line.trim();
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            *i += 1;
            continue;
        }
        if indent <= vars_key_indent {
            break;
        }
        if in_choices && indent > choices_indent && trimmed.starts_with("- ") {
            if let Some(entry) = current.as_mut() {
                let v = unquote_yaml_scalar(trimmed.trim_start_matches("- ").trim());
                if !v.is_empty() {
                    entry.choices.push(v);
                }
            }
            *i += 1;
            continue;
        }
        in_choices = false;

        let is_list_item = trimmed.starts_with("- ") || trimmed == "-";
        let item_indent = if is_list_item {
            *var_item_indent.get_or_insert(indent)
        } else {
            var_item_indent.unwrap_or(vars_key_indent + 2)
        };

        let field_line = if is_list_item && indent == item_indent {
            if let Some(prev) = current.take() {
                vars.push(prev);
            }
            current = Some(EspansoVar::default());
            trimmed.strip_prefix("- ").unwrap_or("").trim()
        } else {
            trimmed
        };

        if let Some(entry) = current.as_mut()
            && let Some((k, rest)) = field_line.split_once(':')
        {
            let k = k.trim();
            let val = rest.trim();
            match k {
                "name" => entry.name = unquote_yaml_scalar(val),
                "type" => entry.kind = unquote_yaml_scalar(val).to_ascii_lowercase(),
                "format" => {
                    let v = unquote_yaml_scalar(val);
                    if !v.is_empty() {
                        entry.format = Some(v);
                    }
                }
                "offset" => {
                    let v = unquote_yaml_scalar(val);
                    if !v.is_empty() {
                        entry.offset = Some(v);
                    }
                }
                "echo" => {
                    let v = unquote_yaml_scalar(val);
                    entry.echo = Some(v);
                }
                "choices" | "values" => {
                    if val.starts_with('[') && val.ends_with(']') {
                        for item in val[1..val.len() - 1].split(',') {
                            let v = unquote_yaml_scalar(item.trim());
                            if !v.is_empty() {
                                entry.choices.push(v);
                            }
                        }
                    } else if val.is_empty() {
                        in_choices = true;
                        choices_indent = indent;
                    }
                }
                _ => {}
            }
        }
        *i += 1;
    }

    if let Some(last) = current.take() {
        vars.push(last);
    }
    vars
}

fn normalize_espanso_date_offset(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(secs) = trimmed.parse::<i64>() {
        if secs % 86_400 == 0 {
            let days = secs / 86_400;
            return if days >= 0 {
                format!("+{days}d")
            } else {
                format!("{days}d")
            };
        }
        return if secs >= 0 {
            format!("+{secs}s")
        } else {
            format!("{secs}s")
        };
    }
    trimmed.to_string()
}

fn inline_espanso_vars(text: &str, vars: &[EspansoVar]) -> (String, Vec<String>) {
    if vars.is_empty() {
        return (text.to_string(), Vec::new());
    }
    let mut out = text.to_string();
    let mut unsupported = Vec::new();
    for var in vars {
        if var.name.trim().is_empty() {
            continue;
        }
        let needle = format!("{{{{{}}}}}", var.name.trim());
        match var.kind.as_str() {
            "date" => {
                let mut parts = vec!["date".to_string()];
                if let Some(off) = var.offset.as_deref() {
                    let norm = normalize_espanso_date_offset(off);
                    parts.push(format!("offset=\"{}\"", norm.replace('"', "\\\"")));
                }
                if let Some(fmt) = var.format.as_deref() {
                    parts.push(format!("format=\"{}\"", fmt.replace('"', "\\\"")));
                }
                let replacement = format!("{{{{{}}}}}", parts.join(" "));
                out = out.replace(&needle, &replacement);
            }
            "clipboard" => {
                out = out.replace(&needle, "{{clipboard}}");
            }
            "echo" => {
                let replacement = var.echo.as_deref().unwrap_or("");
                out = out.replace(&needle, replacement);
            }
            "random" => {
                if !var.choices.is_empty() {
                    let clean_name = sanitize_imported_form_part(&var.name);
                    let clean_opts: Vec<String> = var
                        .choices
                        .iter()
                        .map(|c| sanitize_imported_form_part(c))
                        .filter(|c| !c.is_empty())
                        .collect();
                    if !clean_opts.is_empty() {
                        let replacement = if clean_name.is_empty() {
                            format!("{{{{select:{}}}}}", clean_opts.join(","))
                        } else {
                            format!("{{{{select:{clean_name}={}}}}}", clean_opts.join(","))
                        };
                        out = out.replace(&needle, &replacement);
                    }
                }
            }
            other => {
                let label = if other.is_empty() {
                    needle.clone()
                } else {
                    format!("{needle} (espanso:{other})")
                };
                unsupported.push(label);
            }
        }
    }
    (out, unsupported)
}

fn parse_espanso_yaml_with_report(
    raw: &str,
    now: i64,
) -> std::result::Result<QuickImportReport, String> {
    let lines: Vec<&str> = raw.lines().collect();
    let mut in_matches = false;
    let mut matches_indent = 0usize;
    let mut match_item_indent: Option<usize> = None;
    let mut items: Vec<EspansoMatch> = Vec::new();
    let mut current: Option<EspansoMatch> = None;

    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();

        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }

        if !in_matches {
            if trimmed == "matches:" || trimmed.starts_with("matches:") {
                in_matches = true;
                matches_indent = indent;
            }
            i += 1;
            continue;
        }

        // Another top-level YAML key ends the `matches:` block.
        if indent <= matches_indent && !trimmed.starts_with('-') && trimmed.contains(':') {
            break;
        }

        let is_list_item = trimmed.starts_with("- ") || trimmed == "-";
        let item_indent = if is_list_item {
            *match_item_indent.get_or_insert(indent)
        } else {
            match_item_indent.unwrap_or(matches_indent)
        };

        let (field_line, key_indent) = if is_list_item && indent == item_indent {
            if let Some(prev) = current.take() {
                items.push(prev);
            }
            current = Some(EspansoMatch::default());
            if let Some(rest) = trimmed.strip_prefix("- ") {
                let extra = rest.len() - rest.trim_start_matches([' ', '\t']).len();
                (rest.trim_start(), indent + 2 + extra)
            } else {
                i += 1;
                continue;
            }
        } else {
            (trimmed, indent)
        };

        let Some(entry) = current.as_mut() else {
            i += 1;
            continue;
        };

        if let Some((key, rest)) = field_line.split_once(':') {
            let key = key.trim();
            let val = rest.trim();
            match key {
                "trigger" => {
                    let v = unquote_yaml_scalar(val);
                    if !v.is_empty() {
                        entry.trigger = Some(v);
                    }
                }
                "regex" => {
                    let v = unquote_yaml_scalar(val);
                    if !v.is_empty() {
                        entry.regex = Some(v);
                    }
                }
                "triggers" => {
                    if let Some(v) = parse_inline_yaml_list_first(val) {
                        entry.trigger = Some(v);
                    } else if val.is_empty() {
                        let list =
                            parse_yaml_multiline_list(&lines, &mut i, key_indent, item_indent);
                        if entry.trigger.is_none()
                            && let Some(first) = list.into_iter().next()
                        {
                            entry.trigger = Some(first);
                        }
                        continue;
                    }
                }
                "label" => {
                    let v = unquote_yaml_scalar(val);
                    if !v.is_empty() {
                        entry.label = Some(v);
                    }
                }
                "replace" => {
                    let (parsed, consumed_block) =
                        parse_yaml_scalar_or_block(&lines, &mut i, val, key_indent);
                    if let Some(v) = parsed {
                        entry.replace = Some(v);
                    }
                    if consumed_block {
                        continue;
                    }
                }
                "form" => {
                    let (parsed, consumed_block) =
                        parse_yaml_scalar_or_block(&lines, &mut i, val, key_indent);
                    if let Some(v) = parsed {
                        entry.form = Some(v);
                    }
                    if consumed_block {
                        continue;
                    }
                }
                "form_fields" => {
                    if val.is_empty() {
                        let parsed = parse_espanso_form_fields_block(&lines, &mut i, key_indent);
                        entry.form_fields.extend(parsed);
                        continue;
                    }
                }
                "vars" => {
                    if val.is_empty() {
                        let parsed = parse_espanso_vars_block(&lines, &mut i, key_indent);
                        entry.vars.extend(parsed);
                        continue;
                    }
                }
                _ => {
                    if val.is_empty() {
                        skip_yaml_nested_block(&lines, &mut i, key_indent, item_indent);
                        continue;
                    }
                }
            }
        }
        i += 1;
    }

    if let Some(last) = current.take() {
        items.push(last);
    }

    let mut placeholder_warnings: Vec<QuickImportWarning> = Vec::new();
    let mut unsupported_placeholders = 0usize;

    let prompts: Vec<QuickPrompt> = items
        .into_iter()
        .enumerate()
        .filter_map(|(idx, m)| {
            let raw_text = if let Some(form) = m.form {
                translate_espanso_form_to_promptlens(&form, &m.form_fields)
            } else {
                let replace = m.replace?;
                translate_espanso_cursor(&replace)
            };
            let (text, unsupported) = inline_espanso_vars(&raw_text, &m.vars);
            if text.trim().is_empty() {
                return None;
            }
            let (trigger, trigger_mode) = if let Some(trig) = m.trigger {
                (Some(trig), QuickTriggerMode::Literal)
            } else if let Some(regex) = m.regex {
                (Some(regex), QuickTriggerMode::Regex)
            } else {
                (None, QuickTriggerMode::Literal)
            };
            let title = m
                .label
                .or_else(|| trigger.clone())
                .unwrap_or_else(|| clip(text.lines().next().unwrap_or_default(), 40));
            let id = format!("imported-espanso-{}-{idx}", short_hash(&title, &text));
            if !unsupported.is_empty() {
                unsupported_placeholders += unsupported.len();
                placeholder_warnings.push(QuickImportWarning {
                    snippet_id: id.clone(),
                    snippet_title: title.clone(),
                    kind: QuickImportWarningKind::UnsupportedPlaceholders {
                        tokens: unsupported,
                    },
                });
            }
            let mut prompt = QuickPrompt::new(id, title, text, now);
            prompt.trigger = trigger;
            prompt.trigger_mode = trigger_mode;
            Some(prompt)
        })
        .collect();

    let (library, dropped_triggers, mut warnings) =
        sanitize_library_with_trigger_warnings(QuickLibrary {
            folders: Vec::new(),
            prompts,
        });
    warnings.extend(placeholder_warnings);
    Ok(QuickImportReport {
        library,
        dropped_triggers,
        unsupported_placeholders,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use std::time::Instant;

    fn pinned(id: &str, slot: u8) -> QuickPrompt {
        QuickPrompt {
            pin_slot: Some(slot),
            ..QuickPrompt::new(id, id, format!("texto {id}"), 1)
        }
    }

    fn ids(slots: &[Option<&QuickPrompt>; SLOT_COUNT]) -> Vec<String> {
        slots
            .iter()
            .map(|s| s.map_or("-".to_string(), |p| p.id.clone()))
            .collect()
    }

    #[test]
    fn unpinning_slot_4_never_shifts_slot_5() {
        let mut list = vec![
            pinned("a", 1),
            pinned("d", 4),
            pinned("e", 5),
            pinned("h", 8),
        ];
        assert_eq!(
            ids(&resolve_slots(&list, None)),
            ["a", "-", "-", "d", "e", "-", "-", "h"]
        );

        assert!(assign_slot(&mut list, "d", None, 10));
        let after = resolve_slots(&list, None);
        assert_eq!(
            ids(&after),
            ["a", "-", "-", "-", "e", "-", "-", "h"],
            "slot 5 continua no 5"
        );
        assert_eq!(after[4].unwrap().pin_slot, Some(5));
    }

    #[test]
    fn assigning_a_taken_slot_only_evicts_the_previous_owner() {
        let mut list = vec![
            pinned("a", 2),
            pinned("b", 3),
            QuickPrompt::new("c", "c", "x", 1),
        ];
        assert!(assign_slot(&mut list, "c", Some(2), 5));
        assert_eq!(
            ids(&resolve_slots(&list, None)),
            ["-", "c", "b", "-", "-", "-", "-", "-"]
        );
        assert!(
            !assign_slot(&mut list, "c", Some(9), 6),
            "slot fora de 1..=8 é recusado"
        );
        assert!(!assign_slot(&mut list, "nope", Some(1), 6));
    }

    #[test]
    fn project_slot_overrides_global_and_other_projects_are_ignored() {
        let global = pinned("g", 1);
        let mine = QuickPrompt {
            scope: QuickScope::project("c:/app"),
            ..pinned("m", 1)
        };
        let other = QuickPrompt {
            scope: QuickScope::project("c:/other"),
            ..pinned("o", 2)
        };
        let list = vec![global, mine, other];
        assert_eq!(
            ids(&resolve_slots(&list, Some("c:/app")))[..3],
            ["m", "-", "-"]
        );
        assert_eq!(
            ids(&resolve_slots(&list, Some("c:/other")))[..3],
            ["g", "o", "-"]
        );
        assert_eq!(ids(&resolve_slots(&list, None))[..3], ["g", "-", "-"]);
    }

    #[test]
    fn resolution_is_deterministic_regardless_of_list_order() {
        let a = QuickPrompt {
            updated_at: 5,
            ..pinned("a", 3)
        };
        let b = QuickPrompt {
            updated_at: 9,
            ..pinned("b", 3)
        };
        let fwd = vec![a.clone(), b.clone()];
        let rev = vec![b, a];
        assert_eq!(
            ids(&resolve_slots(&fwd, None)),
            ids(&resolve_slots(&rev, None))
        );
        assert_eq!(resolve_slots(&fwd, None)[2].unwrap().id, "b");
    }

    #[test]
    fn sanitize_fixes_slots_folders_and_limits() {
        let lib = QuickLibrary {
            folders: vec![
                QuickFolder::new("f1", "  Git  ", 1),
                QuickFolder::new("f1", "dup", 1),
                QuickFolder::new("", "x", 1),
            ],
            prompts: vec![
                QuickPrompt {
                    folder_id: Some("f1".into()),
                    ..pinned("a", 4)
                },
                pinned("b", 4),
                pinned("c", 0),
                pinned("d", 9),
                QuickPrompt {
                    folder_id: Some("gone".into()),
                    ..QuickPrompt::new("e", "  ", "primeira linha\nsegunda", 1)
                },
                QuickPrompt::new("f", "vazio", "   ", 1),
                QuickPrompt::new("a", "dup", "dup", 1),
            ],
        };
        let out = sanitize_library(lib);
        assert_eq!(out.folders.len(), 1);
        assert_eq!(out.folders[0].name, "Git");
        let by = |id: &str| out.prompts.iter().find(|p| p.id == id).unwrap().clone();
        assert_eq!(by("a").pin_slot, Some(4));
        assert_eq!(by("b").pin_slot, None, "slot repetido no mesmo escopo");
        assert_eq!((by("c").pin_slot, by("d").pin_slot), (None, None));
        assert_eq!(by("e").folder_id, None);
        assert_eq!(by("e").title, "primeira linha");
        assert_eq!(out.prompts.len(), 5, "vazio e id repetido saem");
    }

    #[test]
    fn same_slot_in_different_scopes_is_kept() {
        let global = pinned("g", 1);
        let proj = QuickPrompt {
            scope: QuickScope::project("c:/app"),
            ..pinned("p", 1)
        };
        let out = sanitize_library(QuickLibrary {
            folders: vec![],
            prompts: vec![global, proj],
        });
        assert!(out.prompts.iter().all(|p| p.pin_slot == Some(1)));
    }

    #[test]
    fn run_expands_live_variables_in_under_20ms_without_io() {
        let mut p = QuickPrompt::new(
            "q",
            "Review",
            "Revise {{branch}} em {{workspace}}:\n{{clipboard}}",
            1,
        );
        p.confirm_2_clicks = true;
        p.delivery_mode = DeliveryMode::Send;
        let vars = Variables {
            branch: Some("feat/x".into()),
            workspace: Some("prompt-lens".into()),
            clipboard: Some("diff".into()),
            ..Default::default()
        };
        let started = Instant::now();
        let run = run_quick(&p, &vars);
        assert!(
            started.elapsed().as_millis() < 20,
            "levou {:?}",
            started.elapsed()
        );
        assert_eq!(run.text, "Revise feat/x em prompt-lens:\ndiff");
        assert_eq!(run.mode, DeliveryMode::Send);
    }

    #[test]
    fn append_keeps_the_existing_draft() {
        assert_eq!(append_to_draft("", "snip"), "snip");
        assert_eq!(append_to_draft("   \n", "snip"), "snip");
        assert_eq!(append_to_draft("rascunho  \n", "snip"), "rascunho\n\nsnip");
        assert_eq!(append_to_draft("rascunho", ""), "rascunho");
    }

    #[test]
    fn json_shape_is_stable_and_defaults_fill_missing_fields() {
        let p: QuickPrompt = serde_json::from_str(r#"{"id":"1","title":"t","text":"x"}"#).unwrap();
        assert_eq!(
            (
                p.scope.clone(),
                p.pin_slot,
                p.confirm_2_clicks,
                p.delivery_mode
            ),
            (QuickScope::Global, None, false, DeliveryMode::Insert)
        );
        let scoped = QuickPrompt {
            scope: QuickScope::project("c:/app"),
            delivery_mode: DeliveryMode::Send,
            ..p
        };
        let json = serde_json::to_string(&scoped).unwrap();
        assert!(
            json.contains(r#""scope":{"kind":"project","path":"c:/app"}"#),
            "{json}"
        );
        assert!(
            json.contains(r#""deliveryMode":"send""#) && json.contains(r#""confirm2Clicks":false"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<QuickPrompt>(&json).unwrap(), scoped);
    }

    #[test]
    fn search_ranks_title_prefix_project_and_pinned_above_folder_and_body() {
        let mut folder = QuickFolder::new("f-review", "Code Review", 1);
        folder.scope = QuickScope::Global;

        let body_only = QuickPrompt::new(
            "body",
            "Inspect staged changes",
            "Run a quick review of edge cases",
            10,
        );
        let folder_match = QuickPrompt {
            folder_id: Some("f-review".into()),
            ..QuickPrompt::new("folder", "Checklist", "Check auth and validation", 10)
        };
        let title_prefix_global = QuickPrompt::new(
            "prefix-global",
            "Review SQL migrations",
            "Verify backwards compatibility",
            10,
        );
        let title_prefix_project = QuickPrompt {
            scope: QuickScope::project("c:/app"),
            ..QuickPrompt::new(
                "prefix-project",
                "Review diff for regressions",
                "Inspect staged git diff",
                10,
            )
        };
        let title_prefix_project_pinned = QuickPrompt {
            scope: QuickScope::project("c:/app"),
            pin_slot: Some(1),
            ..QuickPrompt::new(
                "prefix-project-pinned",
                "Review PR checklist",
                "Summarize risk areas",
                10,
            )
        };

        let lib = QuickLibrary {
            folders: vec![folder],
            prompts: vec![
                body_only,
                folder_match,
                title_prefix_global,
                title_prefix_project,
                title_prefix_project_pinned,
            ],
        };

        let results = search_quick_prompts(&lib, Some("c:/app"), QuickScopeFilter::All, "review");
        let got: Vec<&str> = results.iter().map(|m| m.prompt.id.as_str()).collect();
        assert_eq!(
            got,
            vec![
                "prefix-project-pinned",
                "prefix-project",
                "prefix-global",
                "folder",
                "body",
            ]
        );
        assert_eq!(results[3].folder_name, Some("Code Review"));
    }

    #[test]
    fn search_filters_by_scope_and_hides_other_projects() {
        let global = QuickPrompt::new("g", "Deploy global", "Run deploy", 1);
        let mine = QuickPrompt {
            scope: QuickScope::project("c:/app"),
            ..QuickPrompt::new("m", "Deploy app", "Run app deploy", 2)
        };
        let other = QuickPrompt {
            scope: QuickScope::project("c:/other"),
            ..QuickPrompt::new("o", "Deploy other", "Run other deploy", 3)
        };
        let lib = QuickLibrary {
            folders: vec![],
            prompts: vec![global, mine, other],
        };

        let all: Vec<&str> =
            search_quick_prompts(&lib, Some("c:/app"), QuickScopeFilter::All, "deploy")
                .into_iter()
                .map(|m| m.prompt.id.as_str())
                .collect();
        assert_eq!(all, vec!["m", "g"]);

        let proj: Vec<&str> =
            search_quick_prompts(&lib, Some("c:/app"), QuickScopeFilter::Project, "deploy")
                .into_iter()
                .map(|m| m.prompt.id.as_str())
                .collect();
        assert_eq!(proj, vec!["m"]);

        let glob: Vec<&str> =
            search_quick_prompts(&lib, Some("c:/app"), QuickScopeFilter::Global, "deploy")
                .into_iter()
                .map(|m| m.prompt.id.as_str())
                .collect();
        assert_eq!(glob, vec!["g"]);

        let no_proj: Vec<&str> =
            search_quick_prompts(&lib, None, QuickScopeFilter::Project, "deploy")
                .into_iter()
                .map(|m| m.prompt.id.as_str())
                .collect();
        assert!(no_proj.is_empty());
    }

    #[test]
    fn search_empty_query_prioritizes_pinned_slots_and_active_project() {
        let g_unpinned = QuickPrompt::new("g-unpinned", "Alpha", "text", 50);
        let p_unpinned = QuickPrompt {
            scope: QuickScope::project("c:/app"),
            ..QuickPrompt::new("p-unpinned", "Beta", "text", 10)
        };
        let g_slot2 = pinned("g-slot2", 2);
        let p_slot1 = QuickPrompt {
            scope: QuickScope::project("c:/app"),
            ..pinned("p-slot1", 1)
        };
        let lib = QuickLibrary {
            folders: vec![],
            prompts: vec![g_unpinned, p_unpinned, g_slot2, p_slot1],
        };

        let results: Vec<&str> =
            search_quick_prompts(&lib, Some("c:/app"), QuickScopeFilter::All, "   ")
                .into_iter()
                .map(|m| m.prompt.id.as_str())
                .collect();
        assert_eq!(
            results,
            vec!["p-slot1", "g-slot2", "p-unpinned", "g-unpinned"]
        );
    }

    #[test]
    fn search_is_case_and_diacritic_insensitive() {
        let folder = QuickFolder::new("f1", "Revisão de Código", 1);
        let p1 = QuickPrompt {
            folder_id: Some("f1".into()),
            ..QuickPrompt::new("p1", "Ação rápida", "Verificar exceções e migrações", 1)
        };
        let p2 = QuickPrompt::new("p2", "Revisa\u{0303}o NFD", "Texto simples", 1);
        let lib = QuickLibrary {
            folders: vec![folder],
            prompts: vec![p1, p2],
        };

        let by_title: Vec<&str> =
            search_quick_prompts(&lib, None, QuickScopeFilter::All, "ACAO rapida")
                .into_iter()
                .map(|m| m.prompt.id.as_str())
                .collect();
        assert_eq!(by_title, vec!["p1"]);

        let by_folder_and_body: Vec<&str> =
            search_quick_prompts(&lib, None, QuickScopeFilter::All, "codigo migracoes")
                .into_iter()
                .map(|m| m.prompt.id.as_str())
                .collect();
        assert_eq!(by_folder_and_body, vec!["p1"]);

        let by_nfd: Vec<&str> = search_quick_prompts(&lib, None, QuickScopeFilter::All, "revisao")
            .into_iter()
            .map(|m| m.prompt.id.as_str())
            .collect();
        assert_eq!(by_nfd, vec!["p2", "p1"]);
    }

    #[test]
    fn search_over_500_prompts_runs_locally_and_fast() {
        let folders: Vec<QuickFolder> = (0..20)
            .map(|i| QuickFolder::new(format!("f{i}"), format!("Folder {i}"), i as i64))
            .collect();
        let prompts: Vec<QuickPrompt> = (0..MAX_QUICK_PROMPTS)
            .map(|i| QuickPrompt {
                folder_id: Some(format!("f{}", i % 20)),
                scope: if i % 3 == 0 {
                    QuickScope::project("c:/app")
                } else {
                    QuickScope::Global
                },
                pin_slot: (i < SLOT_COUNT).then_some((i + 1) as u8),
                ..QuickPrompt::new(
                    format!("p{i}"),
                    format!("Prompt {i} review checklist"),
                    format!("Detailed prompt body for item {i} with git diff inspection"),
                    i as i64,
                )
            })
            .collect();
        let lib = QuickLibrary { folders, prompts };

        let started = Instant::now();
        let hits = search_quick_prompts(&lib, Some("c:/app"), QuickScopeFilter::All, "review");
        let elapsed = started.elapsed();
        assert_eq!(hits.len(), MAX_QUICK_PROMPTS);
        // Debug builds can be ~10x slower than release; verify well within budget.
        assert!(
            elapsed.as_millis() < 50,
            "search over 500 prompts took {:?}",
            elapsed
        );
    }

    #[test]
    fn quick_search_index_matches_stateless_search_exactly() {
        let mut f_global = QuickFolder::new("f-global", "Revisão de Código", 10);
        f_global.scope = QuickScope::Global;
        let mut f_proj = QuickFolder::new("f-proj", "Migrações SQL", 12);
        f_proj.scope = QuickScope::project("c:/app");
        let mut f_other = QuickFolder::new("f-other", "Outro Projeto", 14);
        f_other.scope = QuickScope::project("c:/other");

        let prompts = vec![
            QuickPrompt {
                folder_id: Some("f-global".into()),
                pin_slot: Some(1),
                ..QuickPrompt::new(
                    "p1",
                    "Ação rápida",
                    "Verificar exceções e migrações críticas",
                    100,
                )
            },
            QuickPrompt {
                folder_id: Some("f-proj".into()),
                scope: QuickScope::project("c:/app"),
                pin_slot: Some(2),
                ..QuickPrompt::new(
                    "p2",
                    "Review SQL",
                    "Revisar índices e plano de execução",
                    200,
                )
            },
            QuickPrompt {
                folder_id: Some("f-global".into()),
                ..QuickPrompt::new(
                    "p3",
                    "Revisa\u{0303}o NFD",
                    "Checar regressões de desempenho",
                    150,
                )
            },
            QuickPrompt {
                folder_id: Some("f-proj".into()),
                scope: QuickScope::project("c:/app"),
                ..QuickPrompt::new("p4", "Checklist", "Confirmar cobertura de testes", 150)
            },
            QuickPrompt {
                folder_id: Some("f-other".into()),
                scope: QuickScope::project("c:/other"),
                ..QuickPrompt::new("p5", "Ação outro", "Não deve aparecer em c:/app", 300)
            },
            QuickPrompt::new("p6", "Sem pasta", "Corpo com acento: coração e ação", 150),
            QuickPrompt {
                folder_id: Some("f-proj".into()),
                scope: QuickScope::project("c:/app"),
                trigger: Some(":revisão-sql".into()),
                ..QuickPrompt::new(
                    "p7",
                    "Auditoria de Índices",
                    "Verificar chaves estrangeiras e planos lentos",
                    180,
                )
            },
        ];

        let lib = QuickLibrary {
            folders: vec![f_global, f_proj, f_other],
            prompts,
        };
        let index = QuickSearchIndex::new(&lib);

        let project_keys = [None, Some("c:/app"), Some("c:/other")];
        let scopes = [
            QuickScopeFilter::All,
            QuickScopeFilter::Project,
            QuickScopeFilter::Global,
        ];
        let queries = [
            "",
            "   ",
            "review",
            "review sql",
            "ACAO rapida",
            "aca\u{0303}o",
            "revisao",
            "codigo migracoes",
            "coracao",
            "migracoes checklist",
            ":revisao-sql",
            ":rev",
            "zzz-no-match",
        ];

        for project_key in project_keys {
            for scope in scopes {
                for query in queries {
                    let expected: Vec<(&str, i32, Option<&str>)> =
                        search_quick_prompts(&lib, project_key, scope, query)
                            .into_iter()
                            .map(|m| (m.prompt.id.as_str(), m.score, m.folder_name))
                            .collect();
                    let actual: Vec<(&str, i32, Option<&str>)> = index
                        .search(&lib, project_key, scope, query)
                        .into_iter()
                        .map(|m| (m.prompt.id.as_str(), m.score, m.folder_name))
                        .collect();
                    assert_eq!(
                        actual, expected,
                        "mismatch for project_key={project_key:?}, scope={scope:?}, query={query:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn quick_search_index_falls_back_when_library_mutated_directly() {
        let mut lib = QuickLibrary {
            folders: vec![QuickFolder::new("f1", "Code Review", 1)],
            prompts: vec![QuickPrompt {
                folder_id: Some("f1".into()),
                ..QuickPrompt::new("p1", "Original", "body one", 1)
            }],
        };
        let index = QuickSearchIndex::new(&lib);

        // Push a new prompt directly without rebuilding the index (length mismatch).
        lib.prompts
            .push(QuickPrompt::new("p2", "Fresh Prompt", "needle_added", 2));
        let hits = index.search(&lib, None, QuickScopeFilter::All, "needle_added");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].prompt.id, "p2");

        // Replace prompt with same length but different ID (ID mismatch).
        let index_two = QuickSearchIndex::new(&lib);
        lib.prompts[1] = QuickPrompt::new("p3", "Replaced Prompt", "needle_replaced", 3);
        let hits = index_two.search(&lib, None, QuickScopeFilter::All, "needle_replaced");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].prompt.id, "p3");

        // Replace folder ID without rebuilding the index (folder ID mismatch).
        let index_three = QuickSearchIndex::new(&lib);
        lib.folders[0] = QuickFolder::new("f2", "Security Audit", 4);
        lib.prompts[0].folder_id = Some("f2".into());
        let hits = index_three.search(&lib, None, QuickScopeFilter::All, "security");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].prompt.id, "p1");
        assert_eq!(hits[0].folder_name, Some("Security Audit"));
    }

    #[test]
    fn quick_search_index_over_500_max_length_prompts_stays_fast() {
        let folders: Vec<QuickFolder> = (0..20)
            .map(|i| QuickFolder::new(format!("f{i}"), format!("Pasta {i}"), i as i64))
            .collect();
        let filler = "Texto de revisão com acentuação e código Rust. ".repeat(425);
        assert!(filler.chars().count() >= MAX_QUICK_TEXT_CHARS - 100);
        let body: String = filler.chars().take(MAX_QUICK_TEXT_CHARS).collect();
        let prompts: Vec<QuickPrompt> = (0..MAX_QUICK_PROMPTS)
            .map(|i| QuickPrompt {
                folder_id: Some(format!("f{}", i % 20)),
                scope: if i % 3 == 0 {
                    QuickScope::project("c:/app")
                } else {
                    QuickScope::Global
                },
                pin_slot: (i < SLOT_COUNT).then_some((i + 1) as u8),
                ..QuickPrompt::new(
                    format!("p{i}"),
                    format!("Snippet {i} revisão"),
                    if i == MAX_QUICK_PROMPTS - 1 {
                        format!("{body} zzz_tail_needle")
                    } else {
                        body.clone()
                    },
                    i as i64,
                )
            })
            .collect();
        let lib = QuickLibrary { folders, prompts };
        let index = QuickSearchIndex::new(&lib);

        // Worst-case miss scan across all 500 x 20,000-char bodies must not re-fold text.
        // Without pre-folding, debug builds take >1,000ms and release builds take ~135ms.
        let started = Instant::now();
        let hits = index.search(
            &lib,
            Some("c:/app"),
            QuickScopeFilter::All,
            "zzz_tail_needle",
        );
        let elapsed = started.elapsed();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].prompt.id, format!("p{}", MAX_QUICK_PROMPTS - 1));
        let budget_ms = if cfg!(debug_assertions) { 100 } else { 15 };
        assert!(
            elapsed.as_millis() < budget_ms,
            "indexed search over {}x{} prompts took {:?} (budget {}ms)",
            MAX_QUICK_PROMPTS,
            MAX_QUICK_TEXT_CHARS,
            elapsed,
            budget_ms
        );
    }

    #[test]
    fn starter_pack_is_localized_deterministic_pinned_and_fast() {
        let en = starter_pack(Lang::En, 100);
        let pt = starter_pack(Lang::PtBr, 100);
        assert_eq!(en.folders.len(), 2);
        assert_eq!(en.folders[0].id, STARTER_FOLDER_ID);
        assert_eq!(en.folders[0].name, "Starter Pack");
        assert_eq!(
            en.folders[1].id,
            crate::quick_context::CONTEXT_QUALITY_FOLDER_ID
        );
        assert_eq!(en.folders[1].name, "Context and quality");
        assert_eq!(pt.folders.len(), 2);
        assert_eq!(pt.folders[0].name, "Pacote Inicial");
        assert_eq!(pt.folders[1].name, "Contexto e qualidade");
        assert_eq!(en.prompts.len(), 29);
        assert_eq!(pt.prompts.len(), 29);

        let expected_ids = [
            "starter-fix-bug",
            "starter-review-diff",
            "starter-explain-code",
            "starter-refactor",
            "ctx-questionar-ideia",
            "ctx-vale-implementar",
            "ctx-comparar-alternativas",
            "ctx-esquecendo",
            "ctx-alternativa-contraria",
            "ctx-minimo-util",
            "ctx-reprovar",
            "ctx-comparar-prompts",
            "ctx-mapear-projeto",
            "ctx-explicar-arquitetura",
            "ctx-descobrir-existente",
            "ctx-fonte-verdade",
            "ctx-impacto",
            "ctx-reduzir-contexto",
            "ctx-organizar-contexto",
            "ctx-continuar-sessao",
            "ctx-preparar-sessao",
            "ctx-auditar-docs",
            "ctx-revisar-arquitetura",
            "ctx-pre-mortem",
            "ctx-jornada-usuario",
            "ctx-prontidao",
            "ctx-reversao",
            "ctx-rotina",
            "ctx-retrospectiva",
        ];
        assert_eq!(
            en.prompts.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            expected_ids
        );
        assert_eq!(
            pt.prompts.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            expected_ids
        );
        assert!(
            en.prompts[4..]
                .iter()
                .all(|p| p.pin_slot.is_none() && p.trigger.is_none())
        );

        let slots = resolve_slots(&en.prompts, None);
        assert_eq!(
            ids(&slots)[..4],
            [
                "starter-fix-bug",
                "starter-review-diff",
                "starter-explain-code",
                "starter-refactor"
            ]
        );
        assert!(slots[4..].iter().all(Option::is_none));

        let vars = Variables {
            branch: Some("main".into()),
            workspace: Some("prompt-lens".into()),
            clipboard: Some("panic at line 12".into()),
            ..Default::default()
        };
        let started = Instant::now();
        for prompt in &en.prompts {
            let expanded = run_quick(prompt, &vars);
            assert!(expanded.text.contains("panic at line 12"));
            if prompt.folder_id.as_deref() == Some(STARTER_FOLDER_ID) {
                assert!(expanded.text.contains("prompt-lens"));
            }
        }
        assert!(
            started.elapsed().as_millis() < 20,
            "starter expansion took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn context_quality_starters_match_atalhos_json_and_preserve_user_edits() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/qa/contexto/atalhos.json");
        let raw = std::fs::read_to_string(&path).expect("read atalhos.json");
        let doc: serde_json::Value = serde_json::from_str(&raw).expect("parse atalhos.json");
        let included_slices = [
            "S19", "S20", "S21", "S22", "S23", "S24", "S25", "S26", "S27", "S28", "S29", "S30",
            "S31", "S32",
        ];
        let all_atalhos = doc["atalhos"].as_array().expect("atalhos array");
        let expected: Vec<&serde_json::Value> = all_atalhos
            .iter()
            .filter(|item| {
                item["fatia"]
                    .as_str()
                    .is_some_and(|s| included_slices.contains(&s))
            })
            .collect();
        assert_eq!(expected.len(), 25);
        assert_eq!(expected.len(), all_atalhos.len());

        let pt = starter_pack(Lang::PtBr, 100);
        let en = starter_pack(Lang::En, 100);
        assert_eq!(pt.folders[1].id, "context-quality");
        assert_eq!(en.folders[1].id, "context-quality");
        for item in &expected {
            let id = item["id"].as_str().unwrap();
            let p_pt = pt
                .prompts
                .iter()
                .find(|p| p.id == id)
                .unwrap_or_else(|| panic!("missing PT shortcut {id}"));
            let p_en = en
                .prompts
                .iter()
                .find(|p| p.id == id)
                .unwrap_or_else(|| panic!("missing EN shortcut {id}"));
            assert_eq!(p_pt.folder_id.as_deref(), Some("context-quality"));
            assert_eq!(p_en.folder_id.as_deref(), Some("context-quality"));
            assert_eq!(p_pt.pin_slot, None);
            assert_eq!(p_en.pin_slot, None);
            assert_eq!(p_pt.trigger, None);
            assert_eq!(p_en.trigger, None);
            assert_eq!(p_pt.title, item["titulo_pt"].as_str().unwrap());
            assert_eq!(p_en.title, item["titulo_en"].as_str().unwrap());
            assert_eq!(p_pt.text, item["texto_pt"].as_str().unwrap());
            assert_eq!(p_en.text, item["texto_en"].as_str().unwrap());
        }

        // Restoring into an existing library preserves edited items and favorites/slots,
        // adds no new slots, and does not duplicate on repeated restore.
        let mut existing = QuickLibrary {
            folders: vec![QuickFolder::new("starter-pack", "Pacote Inicial", 10)],
            prompts: vec![
                QuickPrompt {
                    folder_id: Some("starter-pack".into()),
                    pin_slot: Some(1),
                    ..QuickPrompt::new("starter-fix-bug", "Meu Fix", "texto custom", 10)
                },
                QuickPrompt {
                    folder_id: Some("context-quality".into()),
                    pin_slot: Some(5),
                    ..QuickPrompt::new("ctx-minimo-util", "Editado", "meu texto {{clipboard}}", 10)
                },
            ],
        };
        existing = sanitize_library(existing);

        let merged_once = merge_starter_pack(existing, Lang::PtBr, 20);
        assert_eq!(merged_once.folders.len(), 2);
        assert_eq!(merged_once.prompts.len(), 29);

        let edited_starter = merged_once
            .prompts
            .iter()
            .find(|p| p.id == "starter-fix-bug")
            .unwrap();
        assert_eq!(edited_starter.title, "Meu Fix");
        assert_eq!(edited_starter.text, "texto custom");
        assert_eq!(edited_starter.pin_slot, Some(1));

        let edited_ctx = merged_once
            .prompts
            .iter()
            .find(|p| p.id == "ctx-minimo-util")
            .unwrap();
        assert_eq!(edited_ctx.title, "Editado");
        assert_eq!(edited_ctx.text, "meu texto {{clipboard}}");
        assert_eq!(edited_ctx.pin_slot, Some(5));

        let slots = resolve_slots(&merged_once.prompts, None);
        assert_eq!(slots[0].unwrap().id, "starter-fix-bug");
        assert_eq!(slots[4].unwrap().id, "ctx-minimo-util");
        assert!(slots[5..].iter().all(Option::is_none));

        let merged_twice = merge_starter_pack(merged_once.clone(), Lang::PtBr, 30);
        assert_eq!(merged_twice.folders.len(), 2);
        assert_eq!(merged_twice.prompts.len(), 29);
    }

    #[test]
    fn merge_starter_pack_is_idempotent_and_preserves_user_slots() {
        let user = QuickLibrary {
            folders: Vec::new(),
            prompts: vec![pinned("custom-1", 1)],
        };
        let merged = merge_starter_pack(user, Lang::En, 50);
        assert_eq!(merged.folders.len(), 2);
        assert_eq!(merged.prompts.len(), 30);
        let slots = resolve_slots(&merged.prompts, None);
        assert_eq!(slots[0].unwrap().id, "custom-1");
        assert_eq!(slots[1].unwrap().id, "starter-review-diff");
        assert_eq!(slots[2].unwrap().id, "starter-explain-code");
        assert_eq!(slots[3].unwrap().id, "starter-refactor");
        assert!(slots[4..].iter().all(Option::is_none));

        // Second merge does not duplicate starter IDs or folders.
        let again = merge_starter_pack(merged.clone(), Lang::En, 60);
        assert_eq!(again.folders.len(), 2);
        assert_eq!(again.prompts.len(), 30);
    }

    #[test]
    fn parse_imported_snippets_supports_promptlens_sync_json() {
        let raw = r#"{
            "version": 1,
            "exportedAt": 10,
            "quickFolders": [
                { "id": "f1", "updatedAt": 10, "deleted": false, "value": { "id": "f1", "name": "Work" } }
            ],
            "quickPrompts": [
                { "id": "p1", "updatedAt": 10, "deleted": false, "value": { "id": "p1", "title": "PR Review", "text": "Review {{branch}}", "folderId": "f1" } },
                { "id": "p2", "updatedAt": 10, "deleted": true, "value": { "id": "p2", "title": "Gone", "text": "skip" } }
            ]
        }"#;
        let lib = parse_imported_snippets(raw, Some("sync.json"), 20).unwrap();
        assert_eq!(lib.folders.len(), 1);
        assert_eq!(lib.folders[0].name, "Work");
        assert_eq!(lib.prompts.len(), 1);
        assert_eq!(lib.prompts[0].id, "p1");
        assert_eq!(lib.prompts[0].folder_id.as_deref(), Some("f1"));
    }

    #[test]
    fn espanso_block_with_shorter_indent_and_utf8_does_not_panic() {
        let yaml = "matches:\n  - trigger: \":acao\"\n    replace: |\n        primeira\n       \u{e7}\u{e3}o\n";
        let lib = parse_imported_snippets(yaml, Some("base.yml"), 42).unwrap();
        assert_eq!(lib.prompts.len(), 1);
        assert_eq!(lib.prompts[0].text, "primeira\n\u{e7}\u{e3}o");
    }

    #[test]
    fn parse_imported_snippets_supports_espanso_yaml_matches() {
        let yaml = r#"
# Espanso starter matches
matches:
  - trigger: ":espanso"
    replace: "Hi there!\nLine 2"
  - trigger: ":bug"
    label: "Bug Report"
    replace: |
      Analyze {{branch}}
      and fix {{clipboard}}
  - triggers: [":hello", ":hi"]
    replace: 'It''s working'
"#;
        let lib = parse_imported_snippets(yaml, Some("base.yml"), 42).unwrap();
        assert_eq!(lib.prompts.len(), 3);
        assert_eq!(lib.prompts[0].title, ":espanso");
        assert_eq!(lib.prompts[0].trigger.as_deref(), Some(":espanso"));
        assert_eq!(lib.prompts[0].text, "Hi there!\nLine 2");
        assert_eq!(lib.prompts[1].title, "Bug Report");
        assert_eq!(lib.prompts[1].trigger.as_deref(), Some(":bug"));
        assert_eq!(
            lib.prompts[1].text,
            "Analyze {{branch}}\nand fix {{clipboard}}"
        );
        assert_eq!(lib.prompts[2].title, ":hello");
        assert_eq!(lib.prompts[2].trigger.as_deref(), Some(":hello"));
        assert_eq!(lib.prompts[2].text, "It's working");
    }

    #[test]
    fn parse_imported_snippets_rejects_empty_or_invalid() {
        assert!(parse_imported_snippets("   ", Some("empty.json"), 1).is_err());
        assert!(parse_imported_snippets("matches:\n  - trigger: :x\n", Some("a.yml"), 1).is_err());
    }

    #[test]
    fn export_quick_library_json_round_trips_and_skips_secrets() {
        let secret = concat!("sk", "-proj-", "abcdefghijklmnopqrstuvwxyz0123456789ABCD");
        let mut p1 = QuickPrompt::new("p1", "PR Review", "Review {{branch}} carefully", 10);
        p1.folder_id = Some("f1".into());
        p1.pin_slot = Some(1);
        p1.delivery_mode = DeliveryMode::Send;
        let p_secret = QuickPrompt::new("p2", "Secret", format!("token={secret}"), 10);

        let lib = QuickLibrary {
            folders: vec![
                QuickFolder::new("f1", "Code Review", 10),
                QuickFolder::new("f-secret", format!("Key {secret}"), 10),
            ],
            prompts: vec![p1.clone(), p_secret],
        };

        let exported = export_quick_library_json(&lib);
        assert_eq!(exported.exported, 1);
        assert_eq!(exported.skipped_secrets, 2);
        assert!(!exported.content.contains("sk-proj"));

        let parsed = parse_imported_snippets(&exported.content, Some("snippets.json"), 20).unwrap();
        assert_eq!(parsed.folders.len(), 1);
        assert_eq!(parsed.folders[0].id, "f1");
        assert_eq!(parsed.prompts.len(), 1);
        assert_eq!(parsed.prompts[0].id, "p1");
        assert_eq!(parsed.prompts[0].title, "PR Review");
        assert_eq!(parsed.prompts[0].text, "Review {{branch}} carefully");
        assert_eq!(parsed.prompts[0].pin_slot, Some(1));
        assert_eq!(parsed.prompts[0].delivery_mode, DeliveryMode::Send);
    }

    #[test]
    fn export_espanso_yaml_round_trips_quotes_colons_and_multiline_blocks() {
        let p_single = QuickPrompt::new(
            "p1",
            "Review: \"PR\" #1",
            "Check: \"quotes\", 'single', #hash, and {{branch}}",
            10,
        );
        let p_multi = QuickPrompt::new(
            "p2",
            "Bug Template",
            "Steps:\n  1. Reproduce in {{workspace}}\n\nExpected:\n  No crash",
            10,
        );
        let p_leading_space = QuickPrompt::new("p3", "Indented", "  line 1\nline 2", 10);

        let lib = QuickLibrary {
            folders: vec![],
            prompts: vec![p_single.clone(), p_multi.clone(), p_leading_space.clone()],
        };

        let exported = export_espanso_yaml(&lib);
        assert_eq!(exported.exported, 3);
        assert_eq!(exported.skipped_secrets, 0);
        assert!(exported.content.contains("matches:\n"));
        assert!(exported.content.contains("replace: |-\n"));

        let parsed = parse_imported_snippets(&exported.content, Some("espanso.yaml"), 20).unwrap();
        assert_eq!(parsed.prompts.len(), 3);
        assert_eq!(parsed.prompts[0].title, p_single.title);
        assert_eq!(parsed.prompts[0].text, p_single.text);
        assert_eq!(parsed.prompts[1].title, p_multi.title);
        assert_eq!(parsed.prompts[1].text, p_multi.text);
        assert_eq!(parsed.prompts[2].title, p_leading_space.title);
        assert_eq!(parsed.prompts[2].text, p_leading_space.text);
    }

    #[test]
    fn export_espanso_yaml_preserves_saved_triggers_deduplicates_and_skips_secret_triggers() {
        let secret = concat!("sk", "-proj-", "abcdefghijklmnopqrstuvwxyz0123456789ABCD");
        let mut p_custom = QuickPrompt::new("p1", "Code Review", "Review diff", 10);
        p_custom.trigger = Some(":Rev".into());

        let mut p_dup = QuickPrompt::new("p2", "Another Review", "Review tests", 10);
        p_dup.trigger = Some(":rev".into());

        let mut p_dup2 = QuickPrompt::new("p3", "Third Review", "Review docs", 10);
        p_dup2.trigger = Some(":Rev".into());

        let p_fallback = QuickPrompt::new("p4", "Bug Triage", "Check logs", 10);

        let mut p_secret_trig = QuickPrompt::new("p5", "Safe Title", "Safe body", 10);
        p_secret_trig.trigger = Some(secret.into());

        let lib = QuickLibrary {
            folders: vec![],
            prompts: vec![p_custom, p_dup, p_dup2, p_fallback, p_secret_trig],
        };

        let exported = export_espanso_yaml(&lib);
        assert_eq!(exported.exported, 4);
        assert_eq!(exported.skipped_secrets, 1);
        assert!(!exported.content.contains("sk-proj"));
        assert!(exported.content.contains("trigger: \":Rev\""));
        assert!(exported.content.contains("trigger: \":rev-2\""));
        assert!(exported.content.contains("trigger: \":Rev-3\""));
        assert!(exported.content.contains("trigger: \":bug-triage\""));

        let parsed = parse_imported_snippets(&exported.content, Some("triggers.yml"), 20).unwrap();
        assert_eq!(parsed.prompts.len(), 4);
        assert_eq!(parsed.prompts[0].trigger.as_deref(), Some(":Rev"));
        assert_eq!(parsed.prompts[1].trigger.as_deref(), Some(":rev-2"));
        assert_eq!(parsed.prompts[2].trigger.as_deref(), Some(":Rev-3"));
        assert_eq!(parsed.prompts[3].trigger.as_deref(), Some(":bug-triage"));
    }

    #[test]
    fn export_espanso_yaml_round_trips_cursor_and_forms() {
        let mut p_cursor_plain =
            QuickPrompt::new("p1", "Quick Reply", "Hello {{cursor}} on {{branch}}", 10);
        p_cursor_plain.trigger = Some(":reply".into());

        let mut p_form = QuickPrompt::new(
            "p2",
            "PR Template",
            "Branch: {{branch}}\nAuthor: {{input:author}}\nTarget: {{input?:target=main}}\nPriority: {{select:priority=Low,Medium,High}}\nCategory: {{select:Bug,Feat}}\nNotes:\n{{textarea:notes}}\nExtra:\n{{textarea?:extra=None}}\n{{cursor}}",
            10,
        );
        p_form.trigger = Some(":pr".into());

        let lib = QuickLibrary {
            folders: vec![],
            prompts: vec![p_cursor_plain, p_form],
        };

        let exported = export_espanso_yaml(&lib);
        assert_eq!(exported.exported, 2);
        assert_eq!(exported.skipped_secrets, 0);

        // Plain prompt with {{cursor}} stays on replace: and emits $|$.
        assert!(
            exported
                .content
                .contains("replace: \"Hello $|$ on {{branch}}\"")
        );
        // Form prompt emits form:, form_fields:, $|$, multiline: true, default, and type: choice.
        assert!(exported.content.contains("form: |-\n"));
        assert!(exported.content.contains("form_fields:\n"));
        assert!(exported.content.contains("Author: [[author]]"));
        assert!(exported.content.contains("Target: [[target]]"));
        assert!(exported.content.contains("Priority: [[priority]]"));
        assert!(exported.content.contains("Category: [[choice]]"));
        assert!(exported.content.contains("multiline: true"));
        assert!(exported.content.contains("default: \"main\""));
        assert!(exported.content.contains("default: \"None\""));
        assert!(exported.content.contains("type: choice"));

        let parsed = parse_imported_snippets(&exported.content, Some("forms.yaml"), 20).unwrap();
        assert_eq!(parsed.prompts.len(), 2);
        assert_eq!(parsed.prompts[0].trigger.as_deref(), Some(":reply"));
        assert_eq!(parsed.prompts[0].text, "Hello {{cursor}} on {{branch}}");

        assert_eq!(parsed.prompts[1].trigger.as_deref(), Some(":pr"));
        assert_eq!(
            parsed.prompts[1].text,
            "Branch: {{branch}}\nAuthor: {{input:author}}\nTarget: {{input:target=main}}\nPriority: {{select:priority=Low,Medium,High}}\nCategory: {{select:choice=Bug,Feat}}\nNotes:\n{{textarea:notes}}\nExtra:\n{{textarea:extra=None}}\n{{cursor}}"
        );
    }

    #[test]
    fn parse_espanso_yaml_handles_nested_lists_vars_and_form_edge_cases() {
        let yaml = r#"
matches:
  - triggers:
      - ":daily"
      - ":standup"
    label: "Daily Standup"
    vars:
      - name: today
        type: date
        params:
          format: "%Y-%m-%d"
    replace: "Date: {{today}} — [[keep_literal]] $|$"
  - trigger: ":triage"
    label: "Triage Form"
    form: |
      Owner: [[owner=lead,ops]]
      Env: [[env]]
      Empty: [[]]
      Custom: [[custom_widget]]
      Cursor: $|$
    form_fields:
      "owner=lead,ops":
        default: "alice"
      env:
        type: list
        values: ["prod, us-east", "stage=1", "dev"]
      custom_widget:
        type: date
  - trigger: ":after"
    replace: "Still parsed cleanly"
"#;
        let lib = parse_imported_snippets(yaml, Some("complex.yml"), 42).unwrap();
        assert_eq!(lib.prompts.len(), 3);

        // Multi-line triggers and vars block do not split the match; [[...]] in replace stays literal.
        assert_eq!(lib.prompts[0].trigger.as_deref(), Some(":daily"));
        assert_eq!(lib.prompts[0].title, "Daily Standup");
        assert_eq!(
            lib.prompts[0].text,
            "Date: {{date format=\"%Y-%m-%d\"}} — [[keep_literal]] {{cursor}}"
        );

        // Form fields sanitize `,` and `=` in names/values and preserve unknown [[...]] tokens.
        assert_eq!(lib.prompts[1].trigger.as_deref(), Some(":triage"));
        assert_eq!(lib.prompts[1].title, "Triage Form");
        assert_eq!(
            lib.prompts[1].text,
            "Owner: {{input:owner lead ops=alice}}\nEnv: {{select:env=prod us-east,stage 1,dev}}\nEmpty: [[]]\nCustom: [[custom_widget]]\nCursor: {{cursor}}"
        );

        // Subsequent match is still parsed after nested form_fields.
        assert_eq!(lib.prompts[2].trigger.as_deref(), Some(":after"));
        assert_eq!(lib.prompts[2].text, "Still parsed cleanly");
    }

    #[test]
    fn export_snippets_handles_empty_and_all_secret_libraries() {
        let empty = QuickLibrary::default();
        let json_empty = export_quick_library_json(&empty);
        assert_eq!(json_empty.exported, 0);
        assert_eq!(json_empty.skipped_secrets, 0);
        assert!(json_empty.content.is_empty());

        let yaml_empty = export_espanso_yaml(&empty);
        assert_eq!(yaml_empty.exported, 0);
        assert_eq!(yaml_empty.skipped_secrets, 0);
        assert!(yaml_empty.content.is_empty());

        let secret = concat!("sk", "-proj-", "abcdefghijklmnopqrstuvwxyz0123456789ABCD");
        let only_secret = QuickLibrary {
            folders: vec![],
            prompts: vec![QuickPrompt::new("s1", "API Key", secret, 10)],
        };
        let yaml_secret = export_espanso_yaml(&only_secret);
        assert_eq!(yaml_secret.exported, 0);
        assert_eq!(yaml_secret.skipped_secrets, 1);
        assert!(yaml_secret.content.is_empty());
    }

    #[test]
    fn quick_prompt_deserializes_legacy_json_without_trigger() {
        let legacy =
            r#"{"folders":[],"prompts":[{"id":"p1","title":"Review","text":"Check diff"}]}"#;
        let lib: QuickLibrary = serde_json::from_str(legacy).unwrap();
        assert_eq!(lib.prompts.len(), 1);
        assert_eq!(lib.prompts[0].trigger, None);
    }

    #[test]
    fn sanitize_library_validates_caps_and_deduplicates_triggers_per_scope() {
        let mut p1 = QuickPrompt::new("p1", "First", "body 1", 1);
        p1.trigger = Some("  :fix  ".into());
        let mut p2 = QuickPrompt::new("p2", "Dup Global", "body 2", 2);
        p2.trigger = Some(":FIX".into());
        let mut p3 = QuickPrompt::new("p3", "Project Same", "body 3", 3);
        p3.scope = QuickScope::project("c:/repo");
        p3.trigger = Some(":fix".into());
        let mut p4 = QuickPrompt::new("p4", "Has Space", "body 4", 4);
        p4.trigger = Some(":bad trigger".into());
        let mut p5 = QuickPrompt::new("p5", "Too Long", "body 5", 5);
        p5.trigger = Some(format!(":{}", "a".repeat(MAX_QUICK_TRIGGER_CHARS + 10)));

        let cleaned = sanitize_library(QuickLibrary {
            folders: Vec::new(),
            prompts: vec![p1, p2, p3, p4, p5],
        });
        assert_eq!(cleaned.prompts[0].trigger.as_deref(), Some(":fix"));
        assert_eq!(
            cleaned.prompts[1].trigger, None,
            "duplicate trigger in same scope should be cleared"
        );
        assert_eq!(
            cleaned.prompts[2].trigger.as_deref(),
            Some(":fix"),
            "same trigger in a different scope is allowed"
        );
        assert_eq!(
            cleaned.prompts[3].trigger, None,
            "trigger with internal whitespace should be rejected"
        );
        assert_eq!(
            cleaned.prompts[4]
                .trigger
                .as_deref()
                .map(|t| t.chars().count()),
            Some(MAX_QUICK_TRIGGER_CHARS)
        );
    }

    #[test]
    fn inline_trigger_lookup_respects_boundaries_scope_and_priority() {
        let mut global_rev = QuickPrompt::new("g-rev", "Global Review", "global body", 10);
        global_rev.trigger = Some(":review".into());
        let mut proj_rev = QuickPrompt::new("p-rev", "Project Review", "proj body", 5);
        proj_rev.scope = QuickScope::project("c:/repo");
        proj_rev.trigger = Some(":review".into());
        let mut proj_sec = QuickPrompt::new("p-sec", "Security Review", "sec body", 5);
        proj_sec.scope = QuickScope::project("c:/repo");
        proj_sec.trigger = Some(":review-sec".into());
        let mut other_proj = QuickPrompt::new("o-rev", "Other Project", "other body", 20);
        other_proj.scope = QuickScope::project("c:/other");
        other_proj.trigger = Some(":review-other".into());
        let mut port_like = QuickPrompt::new("port", "Port", "port body", 1);
        port_like.trigger = Some(":8080".into());

        let prompts = vec![global_rev, proj_rev, proj_sec, other_proj, port_like];

        // Start of text and after whitespace match.
        let lookup = match_inline_triggers(&prompts, Some("c:/repo"), "Check diff :rev").unwrap();
        assert_eq!(lookup.token, ":rev");
        assert_eq!(lookup.range, 11..15);
        let ids: Vec<&str> = lookup
            .matches
            .iter()
            .map(|m| m.prompt.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec!["p-rev", "p-sec"],
            "project :review shadows global :review and other project is excluded"
        );

        // Trailing whitespace closes lookup.
        assert!(match_inline_triggers(&prompts, Some("c:/repo"), "Check diff :rev ").is_none());

        // Mid-word colon (e.g., localhost:8080) must NOT match :8080.
        assert!(
            match_inline_triggers(&prompts, Some("c:/repo"), "http://localhost:8080").is_none()
        );

        // Non-matching slash path returns None.
        assert!(match_inline_triggers(&prompts, Some("c:/repo"), "GET /api/v1").is_none());

        // Exact match ranks first even when project has longer prefix.
        let exact = match_inline_triggers(&prompts, None, ":review").unwrap();
        assert_eq!(exact.matches.len(), 1);
        assert_eq!(exact.matches[0].prompt.id, "g-rev");
        assert!(exact.matches[0].exact);
    }

    #[test]
    fn replace_trigger_token_preserves_surrounding_text_and_cursor() {
        let draft = "Analise o parser e :rev";
        let (out, cursor) = replace_trigger_token(draft, 19..23, "Revise {{cursor}} agora");
        assert_eq!(out, "Analise o parser e Revise  agora");
        assert_eq!(cursor, Some(19 + "Revise ".len()));

        let (out2, cursor2) = replace_trigger_token("prefix :f suffix", 7..9, "FIXED");
        assert_eq!(out2, "prefix FIXED suffix");
        assert_eq!(cursor2, Some(7 + "FIXED".len()));

        // Mid-draft replacement with {{cursor}} preserves trailing text and places cursor inside replacement.
        let mid_draft = "Check :rev before merge";
        let (out3, cursor3) =
            replace_trigger_token(mid_draft, 6..10, "review {{cursor}} carefully");
        assert_eq!(out3, "Check review  carefully before merge");
        assert_eq!(cursor3, Some(6 + "review ".len()));
    }

    #[test]
    fn extract_and_match_inline_triggers_at_mid_draft_cursor() {
        let mut rev = QuickPrompt::new("rev", "Review Diff", "Review changes", 10);
        rev.trigger = Some(":review".into());
        let mut rev_sec = QuickPrompt::new("rev-sec", "Security Review", "Audit auth", 5);
        rev_sec.trigger = Some(":rev-sec".into());
        let prompts = vec![rev, rev_sec];

        let draft = "Check :rev before merge";
        let caret = "Check :rev".len();

        assert_eq!(
            extract_trigger_token_at_cursor(draft, caret),
            Some((":rev", 6..10))
        );
        let lookup = match_inline_triggers_at(&prompts, None, draft, caret).unwrap();
        assert_eq!(lookup.token, ":rev");
        assert_eq!(lookup.range, 6..10);
        let ids: Vec<&str> = lookup
            .matches
            .iter()
            .map(|m| m.prompt.id.as_str())
            .collect();
        assert_eq!(ids, vec!["rev", "rev-sec"]);

        // Caret right before a newline also counts as a whitespace boundary.
        let multiline = "Check :rev\nbefore merge";
        let lookup_nl =
            match_inline_triggers_at(&prompts, None, multiline, "Check :rev".len()).unwrap();
        assert_eq!(lookup_nl.token, ":rev");
        assert_eq!(lookup_nl.range, 6..10);

        // Mid-word caret (followed by non-whitespace) must NOT match.
        assert!(extract_trigger_token_at_cursor("Check :review before", 10).is_none());
        assert!(match_inline_triggers_at(&prompts, None, "Check :review before", 10).is_none());
        assert!(extract_trigger_token_at_cursor("Check :rev before", 8).is_none());

        // Caret right after whitespace or at index 0 must NOT match.
        assert!(extract_trigger_token_at_cursor(draft, 0).is_none());
        assert!(extract_trigger_token_at_cursor(draft, 6).is_none());
        assert!(extract_trigger_token_at_cursor(draft, 11).is_none());
    }

    #[test]
    fn extract_trigger_token_at_cursor_clamps_utf8_boundaries() {
        // Multi-byte UTF-8 characters before and after the trigger token.
        let draft = "ação :rev\u{00A0}fim";
        let token_start = "ação ".len();
        let token_end = "ação :rev".len();
        assert_eq!(
            extract_trigger_token_at_cursor(draft, token_end),
            Some((":rev", token_start..token_end))
        );

        // Non-boundary offset inside the 2-byte NBSP after ":rev" clamps down to token_end.
        assert_eq!(
            extract_trigger_token_at_cursor(draft, token_end + 1),
            Some((":rev", token_start..token_end))
        );

        // Non-boundary offset inside multi-byte char 'ç' (mid-word) clamps without panicking and returns None.
        let inside_cedilla = "a".len() + 1;
        assert!(!draft.is_char_boundary(inside_cedilla));
        assert!(extract_trigger_token_at_cursor(draft, inside_cedilla).is_none());

        // Offset past draft.len() clamps safely to draft.len().
        assert_eq!(
            extract_trigger_token_at_cursor("Check :rev", usize::MAX),
            Some((":rev", 6..10))
        );
    }

    #[test]
    fn parse_imported_raycast_json_preserves_keywords_and_basic_placeholders() {
        let raw = r#"[
            {
                "name": "Email Signature",
                "keyword": ";sig",
                "text": "Best,\n{clipboard}\nSent on {date} at {time} ({datetime}) — {selection}{cursor}"
            },
            {
                "title": "Explicit Trigger",
                "trigger": "  :rev  ",
                "text": "Review {selection}"
            },
            {
                "name": "No Keyword",
                "keyword": "   ",
                "text": "Plain snippet"
            }
        ]"#;

        let report = parse_imported_snippets_with_report(raw, Some("raycast.json"), 100).unwrap();
        assert_eq!(report.dropped_triggers, 0);
        assert_eq!(report.unsupported_placeholders, 0);
        assert_eq!(report.warning_count(), 0);
        assert_eq!(report.library.prompts.len(), 3);

        assert_eq!(report.library.prompts[0].title, "Email Signature");
        assert_eq!(report.library.prompts[0].trigger.as_deref(), Some(";sig"));
        assert_eq!(
            report.library.prompts[0].text,
            "Best,\n{{clipboard}}\nSent on {{date}} at {{time}} ({{datetime}}) — {{selection}}{{cursor}}"
        );
        assert_eq!(report.library.prompts[1].trigger.as_deref(), Some(":rev"));
        assert_eq!(report.library.prompts[1].text, "Review {{selection}}");
        assert_eq!(report.library.prompts[2].trigger, None);

        // Verify translated placeholders expand natively with `run_quick`.
        let vars = Variables {
            clipboard: Some("Alice".into()),
            date: Some("2026-12-17".into()),
            time: Some("18:30".into()),
            datetime: Some("2026-12-17 18:30".into()),
            selection: Some("selected".into()),
            ..Default::default()
        };
        let expanded = run_quick(&report.library.prompts[0], &vars);
        let (clean_text, cursor_offset) = extract_cursor(&expanded.text);
        assert_eq!(
            clean_text,
            "Best,\nAlice\nSent on 2026-12-17 at 18:30 (2026-12-17 18:30) — selected"
        );
        assert_eq!(cursor_offset, Some(clean_text.len()));
    }

    #[test]
    fn parse_imported_raycast_json_translates_argument_forms() {
        let raw = r#"[
            {
                "name": "Outreach",
                "keyword": ";hi",
                "text": "Hi {argument name=\"Recipient\" default=\"Team\"},\nTopic: {argument name=\"Topic\"}\nPriority: {argument name=\"Priority\" options=\"Low, Medium, High\"}\nKind: {argument options=\"Bug, Feature\"}\nFallback: {argument}\nSanitized: {argument name=\"a=b,c\" default=\"x{y}\"}"
            }
        ]"#;

        let report = parse_imported_snippets_with_report(raw, Some("raycast.json"), 100).unwrap();
        assert_eq!(report.dropped_triggers, 0);
        assert_eq!(report.unsupported_placeholders, 0);
        assert_eq!(report.library.prompts.len(), 1);
        assert_eq!(
            report.library.prompts[0].text,
            "Hi {{input:Recipient=Team}},\nTopic: {{input:Topic}}\nPriority: {{select:Priority=Low,Medium,High}}\nKind: {{select:Bug,Feature}}\nFallback: {{input:argument}}\nSanitized: {{input:a b c=x y}}"
        );
    }

    #[test]
    fn parse_imported_raycast_json_preserves_literal_braces_and_native_tokens() {
        let raw = r#"[
            {
                "name": "Code Snippet",
                "keyword": ";code",
                "text": "const cfg = { date: 1, foo: \"{clipboard}\", keep: {{branch}} };\nfunction f() { return {selection}; }\nKeep {{clipboard}} and {{input:name=ok}} and {unknown_var}"
            }
        ]"#;

        let report = parse_imported_snippets_with_report(raw, Some("code.json"), 100).unwrap();
        assert_eq!(report.dropped_triggers, 0);
        assert_eq!(report.unsupported_placeholders, 0);
        assert_eq!(
            report.library.prompts[0].text,
            "const cfg = { date: 1, foo: \"{{clipboard}}\", keep: {{branch}} };\nfunction f() { return {{selection}}; }\nKeep {{clipboard}} and {{input:name=ok}} and {unknown_var}"
        );
    }

    #[test]
    fn parse_imported_raycast_json_counts_invalid_duplicate_triggers_and_unsupported_placeholders()
    {
        let raw = r#"[
            {
                "name": "First",
                "keyword": ";dup",
                "text": "Tomorrow: {date offset=\"+1d\"} and {uuid}"
            },
            {
                "name": "Duplicate Trigger",
                "keyword": ";DUP",
                "text": "Nested {snippet name=\"sig\"} and {clipboard | uppercase}"
            },
            {
                "name": "Invalid Trigger",
                "keyword": "has space",
                "text": "Encoded {argument name=\"q\" percent-encoded=\"true\"} ok {date}"
            }
        ]"#;

        let report = parse_imported_snippets_with_report(raw, Some("raycast.json"), 100).unwrap();
        assert_eq!(report.library.prompts.len(), 3);
        assert_eq!(report.library.prompts[0].trigger.as_deref(), Some(";dup"));
        assert_eq!(report.library.prompts[1].trigger, None);
        assert_eq!(report.library.prompts[2].trigger, None);
        assert_eq!(report.dropped_triggers, 2);
        assert_eq!(report.unsupported_placeholders, 1);
        assert_eq!(report.warning_count(), 3);

        // Supported dynamic placeholders translate losslessly; unsupported ones remain raw.
        assert_eq!(
            report.library.prompts[0].text,
            "Tomorrow: {{date offset=\"+1d\"}} and {{uuid}}"
        );
        assert_eq!(
            report.library.prompts[1].text,
            "Nested {{snippet:sig}} and {{clipboard | uppercase}}"
        );
        assert_eq!(
            report.library.prompts[2].text,
            "Encoded {argument name=\"q\" percent-encoded=\"true\"} ok {{date}}"
        );
    }

    #[test]
    fn merge_imported_library_with_report_counts_colliding_triggers() {
        let mut existing_prompt = QuickPrompt::new("existing-1", "Existing", "body", 1);
        existing_prompt.trigger = Some(";sig".into());
        let existing = QuickLibrary {
            folders: Vec::new(),
            prompts: vec![existing_prompt],
        };

        let mut colliding = QuickPrompt::new("new-1", "Imported Sig", "new body", 2);
        colliding.trigger = Some(";SIG".into());
        let mut unique = QuickPrompt::new("new-2", "Imported OK", "ok body", 2);
        unique.trigger = Some(";ok".into());
        let mut project_same = QuickPrompt::new("new-3", "Project Sig", "proj body", 2);
        project_same.scope = QuickScope::project("c:/repo");
        project_same.trigger = Some(";sig".into());
        let mut skipped_same_id = QuickPrompt::new("existing-1", "Dup ID", "ignored", 2);
        skipped_same_id.trigger = Some(";sig".into());

        let imported = QuickLibrary {
            folders: Vec::new(),
            prompts: vec![colliding, unique, project_same, skipped_same_id],
        };

        let merge = merge_imported_library_with_report(existing, imported);
        assert_eq!(merge.added, 3);
        assert_eq!(merge.dropped_triggers, 1);

        let by_id = |id: &str| merge.library.prompts.iter().find(|p| p.id == id).unwrap();
        assert_eq!(by_id("existing-1").trigger.as_deref(), Some(";sig"));
        assert_eq!(by_id("new-1").trigger, None);
        assert_eq!(by_id("new-2").trigger.as_deref(), Some(";ok"));
        assert_eq!(by_id("new-3").trigger.as_deref(), Some(";sig"));

        assert_eq!(
            merge.warnings,
            vec![QuickImportWarning {
                snippet_id: "new-1".into(),
                snippet_title: "Imported Sig".into(),
                kind: QuickImportWarningKind::CollidingTriggerInLibrary {
                    trigger: ";SIG".into(),
                },
            }]
        );
    }

    #[test]
    fn parse_imported_raycast_json_records_structured_per_snippet_warnings() {
        let raw = r#"[
            {
                "id": "r-first",
                "name": "First",
                "keyword": ";dup",
                "text": "Tomorrow: {date offset=\"+1d\"} and {uuid}"
            },
            {
                "id": "r-dup",
                "name": "Duplicate Trigger",
                "keyword": ";DUP",
                "text": "Nested {snippet name=\"sig\"} and {clipboard | uppercase}"
            },
            {
                "id": "r-invalid",
                "name": "Invalid Trigger",
                "keyword": "has space",
                "text": "Encoded {argument name=\"q\" percent-encoded=\"true\"} ok {date}"
            }
        ]"#;

        let report = parse_imported_snippets_with_report(raw, Some("raycast.json"), 100).unwrap();
        assert_eq!(report.dropped_triggers, 2);
        assert_eq!(report.unsupported_placeholders, 1);
        assert_eq!(report.warnings.len(), 3);

        assert!(report.warnings.contains(&QuickImportWarning {
            snippet_id: "r-dup".into(),
            snippet_title: "Duplicate Trigger".into(),
            kind: QuickImportWarningKind::DuplicateTriggerInFile {
                trigger: ";DUP".into(),
            },
        }));
        assert!(report.warnings.contains(&QuickImportWarning {
            snippet_id: "r-invalid".into(),
            snippet_title: "Invalid Trigger".into(),
            kind: QuickImportWarningKind::InvalidTrigger {
                trigger: "has space".into(),
            },
        }));
        assert!(report.warnings.contains(&QuickImportWarning {
            snippet_id: "r-invalid".into(),
            snippet_title: "Invalid Trigger".into(),
            kind: QuickImportWarningKind::UnsupportedPlaceholders {
                tokens: vec!["{argument name=\"q\" percent-encoded=\"true\"}".into()],
            },
        }));
    }

    #[test]
    fn raycast_import_translates_day_offsets_uuid_snippet_and_modifiers_without_warnings() {
        let raw = r#"[
            {
                "id": "r-dyn",
                "name": "Dynamic",
                "keyword": ";dyn",
                "text": "{date offset=\"+1d\"} {day} {uuid} {snippet name=\"sig\"} {clipboard | uppercase}"
            }
        ]"#;
        let report = parse_imported_snippets_with_report(raw, Some("raycast.json"), 100).unwrap();
        assert_eq!(report.unsupported_placeholders, 0);
        assert!(report.warnings.is_empty());
        assert_eq!(
            report.library.prompts[0].text,
            "{{date offset=\"+1d\"}} {{day}} {{uuid}} {{snippet:sig}} {{clipboard | uppercase}}"
        );
    }

    #[test]
    fn espanso_yaml_vars_translate_date_clipboard_echo_random_and_warn_on_shell() {
        let raw = r#"
matches:
  - trigger: ":today"
    label: "Today"
    replace: "Date={{mydate}} Clip={{clip}} Echo={{tag}} Pick={{mood}}"
    vars:
      - name: mydate
        type: date
        params:
          format: "%Y/%m/%d"
          offset: 86400
      - name: clip
        type: clipboard
      - name: tag
        type: echo
        params:
          echo: "v1"
      - name: mood
        type: random
        params:
          choices:
            - "ok"
            - "great"
  - trigger: ":sh"
    label: "Shell"
    replace: "Out={{cmd}}"
    vars:
      - name: cmd
        type: shell
        params:
          cmd: "echo hi"
"#;
        let report = parse_imported_snippets_with_report(raw, Some("base.yml"), 100).unwrap();
        assert_eq!(report.library.prompts.len(), 2);
        assert_eq!(
            report.library.prompts[0].text,
            "Date={{date offset=\"+1d\" format=\"%Y/%m/%d\"}} Clip={{clipboard}} Echo=v1 Pick={{select:mood=ok,great}}"
        );
        assert_eq!(report.library.prompts[1].text, "Out={{cmd}}");
        assert_eq!(report.unsupported_placeholders, 1);
        assert!(report.warnings.iter().any(|w| matches!(
            &w.kind,
            QuickImportWarningKind::UnsupportedPlaceholders { tokens }
                if tokens.iter().any(|t| t.contains("{{cmd}}") && t.contains("shell"))
        )));
    }

    #[test]
    fn parse_espanso_yaml_reports_invalid_and_duplicate_triggers() {
        let raw = r#"
matches:
  - trigger: ":ok"
    label: "First OK"
    replace: "Hello"
  - trigger: ":OK"
    label: "Dup Trigger"
    replace: "World"
  - trigger: "bad trigger"
    label: "Spaced Trigger"
    replace: "Body"
"#;

        let report = parse_imported_snippets_with_report(raw, Some("base.yml"), 100).unwrap();
        assert_eq!(report.library.prompts.len(), 3);
        assert_eq!(report.dropped_triggers, 2);
        assert_eq!(report.unsupported_placeholders, 0);
        assert_eq!(report.warnings.len(), 2);

        let dup_id = report.library.prompts[1].id.clone();
        let bad_id = report.library.prompts[2].id.clone();
        assert_eq!(
            report.warnings,
            vec![
                QuickImportWarning {
                    snippet_id: dup_id,
                    snippet_title: "Dup Trigger".into(),
                    kind: QuickImportWarningKind::DuplicateTriggerInFile {
                        trigger: ":OK".into(),
                    },
                },
                QuickImportWarning {
                    snippet_id: bad_id,
                    snippet_title: "Spaced Trigger".into(),
                    kind: QuickImportWarningKind::InvalidTrigger {
                        trigger: "bad trigger".into(),
                    },
                },
            ]
        );
    }

    #[test]
    fn quick_prompt_revisions_record_on_text_or_title_change_only() {
        let mut v1 = QuickPrompt::new("p1", "Review", "Check diff", 100);
        v1.pin_slot = Some(1);

        // Metadata-only edit should not record a revision.
        let mut meta_only = v1.clone();
        meta_only.pin_slot = Some(2);
        meta_only.color = "success".into();
        meta_only.updated_at = 200;
        let after_meta = apply_quick_prompt_update(&v1, meta_only);
        assert!(after_meta.revisions.is_empty());
        assert_eq!(after_meta.pin_slot, Some(2));

        // Text edit records prior title/text/updated_at.
        let mut v2 = after_meta.clone();
        v2.text = "Check diff and tests".into();
        v2.updated_at = 300;
        let after_text = apply_quick_prompt_update(&after_meta, v2);
        assert_eq!(
            after_text.revisions,
            vec![QuickPromptRevision {
                saved_at: 200,
                title: "Review".into(),
                text: "Check diff".into(),
            }]
        );

        // Title edit also records prior version.
        let mut v3 = after_text.clone();
        v3.title = "PR Review".into();
        v3.updated_at = 400;
        let after_title = apply_quick_prompt_update(&after_text, v3);
        assert_eq!(after_title.revisions.len(), 2);
        assert_eq!(after_title.revisions[1].saved_at, 300);
        assert_eq!(after_title.revisions[1].title, "Review");
        assert_eq!(after_title.revisions[1].text, "Check diff and tests");
    }

    #[test]
    fn sanitize_library_caps_revisions_and_clips_fields() {
        let mut prompt = QuickPrompt::new("p1", "Current", "Current body", 999);
        prompt.revisions = (1..=25)
            .map(|i| QuickPromptRevision {
                saved_at: i * 10,
                title: if i == 25 {
                    "T".repeat(MAX_QUICK_TITLE_CHARS + 15)
                } else {
                    format!("Rev {i}")
                },
                text: if i == 25 {
                    "X".repeat(MAX_QUICK_TEXT_CHARS + 25)
                } else {
                    format!("Body {i}")
                },
            })
            .collect();

        let clean = sanitize_library(QuickLibrary {
            folders: Vec::new(),
            prompts: vec![prompt],
        });
        let revs = &clean.prompts[0].revisions;
        assert_eq!(revs.len(), MAX_QUICK_REVISIONS);
        assert_eq!(revs.first().unwrap().saved_at, 60);
        assert_eq!(revs.last().unwrap().saved_at, 250);
        assert_eq!(
            revs.last().unwrap().title.chars().count(),
            MAX_QUICK_TITLE_CHARS
        );
        assert_eq!(
            revs.last().unwrap().text.chars().count(),
            MAX_QUICK_TEXT_CHARS
        );
    }

    #[test]
    fn quick_prompt_revisions_json_round_trip_and_backward_compat() {
        // Legacy JSON without revisions decodes cleanly.
        let legacy = r#"{"id":"p1","title":"Legacy","text":"Hello","updatedAt":42}"#;
        let decoded: QuickPrompt = serde_json::from_str(legacy).unwrap();
        assert!(decoded.revisions.is_empty());

        // Empty revisions are omitted from serialized JSON.
        let serialized_empty = serde_json::to_string(&decoded).unwrap();
        assert!(!serialized_empty.contains("revisions"));

        // Non-empty revisions round-trip cleanly.
        let mut with_rev = decoded.clone();
        with_rev.revisions.push(QuickPromptRevision {
            saved_at: 10,
            title: "Old".into(),
            text: "Old text".into(),
        });
        let json = serde_json::to_string(&with_rev).unwrap();
        assert!(json.contains("\"revisions\""));
        let back: QuickPrompt = serde_json::from_str(&json).unwrap();
        assert_eq!(back, with_rev);
    }

    #[test]
    fn restore_quick_revision_is_non_destructive_and_reversible() {
        let v1 = QuickPrompt::new("p1", "V1", "First version", 100);
        let mut v2_in = v1.clone();
        v2_in.title = "V2".into();
        v2_in.text = "Second version".into();
        v2_in.updated_at = 200;
        let v2 = apply_quick_prompt_update(&v1, v2_in);

        // Restore V1 (index 0): V2 is preserved at the end of revisions.
        let restored = restore_quick_revision(&v2, 0, 300).unwrap();
        assert_eq!(restored.title, "V1");
        assert_eq!(restored.text, "First version");
        assert_eq!(restored.updated_at, 300);
        assert_eq!(restored.revisions.len(), 2);
        assert_eq!(restored.revisions[1].title, "V2");
        assert_eq!(restored.revisions[1].text, "Second version");
        assert_eq!(restored.revisions[1].saved_at, 200);

        // Undo the restore by restoring the newly appended pre-restore revision (index 1).
        let undone = restore_quick_revision(&restored, 1, 400).unwrap();
        assert_eq!(undone.title, "V2");
        assert_eq!(undone.text, "Second version");
        assert_eq!(undone.revisions.len(), 3);
        assert_eq!(undone.revisions[2].title, "V1");
    }

    #[test]
    fn export_quick_library_json_skips_prompt_with_secret_in_revision() {
        let secret = concat!("sk", "-proj-", "abcdefghijklmnopqrstuvwxyz0123456789ABCD");
        let mut p = QuickPrompt::new("p1", "Clean now", "No secret in current text", 200);
        p.revisions.push(QuickPromptRevision {
            saved_at: 100,
            title: "Earlier".into(),
            text: format!("leaked={secret}"),
        });
        let lib = QuickLibrary {
            folders: Vec::new(),
            prompts: vec![p],
        };
        let exported = export_quick_library_json(&lib);
        assert_eq!(exported.exported, 0);
        assert_eq!(exported.skipped_secrets, 1);
        assert!(exported.content.is_empty());
    }

    #[test]
    fn app_filter_serde_is_backward_compatible_and_omits_empty() {
        let legacy_json = r#"{
            "folders": [{ "id": "f1", "name": "Dev" }],
            "prompts": [{ "id": "p1", "title": "Commit", "text": "git commit", "trigger": ":gc" }]
        }"#;
        let lib: QuickLibrary = serde_json::from_str(legacy_json).unwrap();
        assert!(lib.folders[0].app_filter.is_empty());
        assert!(lib.prompts[0].app_filter.is_empty());

        let reserialized = serde_json::to_string(&lib).unwrap();
        assert!(!reserialized.contains("appFilter"));

        let mut scoped = lib.clone();
        scoped.folders[0].app_filter =
            AppFilter::from_raw(r#""C:\Tools\Code.exe", windowsterminal.exe"#, "");
        scoped.prompts[0].app_filter = AppFilter::from_raw("", "Chrome.exe; msedge.exe");
        let json = serde_json::to_string(&scoped).unwrap();
        assert!(json.contains("\"appFilter\""));
        assert!(json.contains("\"includeApps\""));
        assert!(json.contains("\"excludeApps\""));
        let decoded: QuickLibrary = serde_json::from_str(&json).unwrap();
        assert_eq!(
            decoded.folders[0].app_filter.include_apps,
            vec!["code.exe", "windowsterminal.exe"]
        );
        assert_eq!(
            decoded.prompts[0].app_filter.exclude_apps,
            vec!["chrome.exe", "msedge.exe"]
        );
    }

    #[test]
    fn effective_app_filter_inherits_narrows_and_overrides_folder() {
        let folder_inc = AppFilter::new(
            vec!["windowsterminal.exe".into(), "code.exe".into()],
            Vec::new(),
        );
        let folder_exc = AppFilter::new(Vec::new(), vec!["chrome.exe".into(), "msedge.exe".into()]);

        // Empty prompt filter inherits folder filter verbatim.
        assert_eq!(
            effective_app_filter(Some(&folder_inc), &AppFilter::default()),
            folder_inc
        );

        // Prompt exclusion narrows folder allowlist.
        let narrowed = effective_app_filter(
            Some(&folder_inc),
            &AppFilter::new(Vec::new(), vec!["code.exe".into()]),
        );
        assert!(narrowed.matches_exe(Some("windowsterminal.exe")));
        assert!(!narrowed.matches_exe(Some("code.exe")));

        // Prompt allowlist overrides folder allowlist.
        let overridden = effective_app_filter(
            Some(&folder_inc),
            &AppFilter::new(vec!["outlook.exe".into()], Vec::new()),
        );
        assert!(overridden.matches_exe(Some("outlook.exe")));
        assert!(!overridden.matches_exe(Some("code.exe")));

        // Prompt allowlist overrides folder exclusion for the explicitly allowed app.
        let override_excl = effective_app_filter(
            Some(&folder_exc),
            &AppFilter::new(vec!["chrome.exe".into()], Vec::new()),
        );
        assert!(override_excl.matches_exe(Some("chrome.exe")));
        assert!(!override_excl.matches_exe(Some("msedge.exe")));
    }

    #[test]
    fn sanitize_library_allows_non_overlapping_and_fallback_duplicate_triggers() {
        let mut fallback = QuickPrompt::new("p-fb", "Fallback", "Regards", 1);
        fallback.trigger = Some(":sig".into());

        let mut outlook = QuickPrompt::new("p-out", "Outlook", "Formal", 2);
        outlook.trigger = Some(":sig".into());
        outlook.app_filter = AppFilter::new(vec!["outlook.exe".into()], Vec::new());

        let mut slack = QuickPrompt::new("p-slk", "Slack", "Thanks!", 3);
        slack.trigger = Some(":sig".into());
        slack.app_filter = AppFilter::new(vec!["slack.exe".into()], Vec::new());

        let mut overlap = QuickPrompt::new("p-dup", "Outlook 2", "Duplicate", 4);
        overlap.trigger = Some(":sig".into());
        overlap.app_filter =
            AppFilter::new(vec!["OUTLOOK.EXE".into(), "teams.exe".into()], Vec::new());

        let clean = sanitize_library(QuickLibrary {
            folders: Vec::new(),
            prompts: vec![fallback, outlook, slack, overlap],
        });
        assert_eq!(clean.prompts[0].trigger.as_deref(), Some(":sig"));
        assert_eq!(clean.prompts[1].trigger.as_deref(), Some(":sig"));
        assert_eq!(clean.prompts[2].trigger.as_deref(), Some(":sig"));
        assert_eq!(
            clean.prompts[3].trigger, None,
            "overlapping allowlist in same scope must still drop duplicate trigger"
        );
    }

    #[test]
    fn folder_save_and_delete_detect_trigger_conflicts_without_mutating() {
        let mut work_folder = QuickFolder::new("f-work", "Work", 1);
        work_folder.app_filter = AppFilter::new(vec!["slack.exe".into()], Vec::new());

        let mut p_in_folder = QuickPrompt::new("p-work", "Slack sig", "Cheers!", 10);
        p_in_folder.folder_id = Some("f-work".into());
        p_in_folder.trigger = Some(":sig".into());

        let mut p_root = QuickPrompt::new("p-root", "Global sig", "Regards,", 5);
        p_root.trigger = Some(":sig".into());

        let mut p_outlook = QuickPrompt::new("p-out", "Outlook sig", "Best,", 6);
        p_outlook.trigger = Some(":sig".into());
        p_outlook.app_filter = AppFilter::new(vec!["outlook.exe".into()], Vec::new());

        let lib = QuickLibrary {
            folders: vec![work_folder.clone()],
            prompts: vec![p_in_folder, p_root, p_outlook],
        };

        // Saving folder with disjoint allowlist (teams.exe) produces zero conflicts.
        let mut disjoint = work_folder.clone();
        disjoint.app_filter = AppFilter::new(vec!["teams.exe".into()], Vec::new());
        assert!(folder_save_trigger_conflicts(&lib, &disjoint).is_empty());

        // Widening folder to overlap outlook.exe conflicts with p_outlook.
        let mut overlaps_outlook = work_folder.clone();
        overlaps_outlook.app_filter =
            AppFilter::new(vec!["slack.exe".into(), "outlook.exe".into()], Vec::new());
        let conflicts = folder_save_trigger_conflicts(&lib, &overlaps_outlook);
        assert_eq!(conflicts, vec![":sig".to_owned()]);

        // Removing folder allowlist turns p-work into a global fallback, conflicting with p-root.
        let mut cleared = work_folder.clone();
        cleared.app_filter = AppFilter::default();
        let cleared_conflicts = folder_save_trigger_conflicts(&lib, &cleared);
        assert_eq!(cleared_conflicts, vec![":sig".to_owned()]);

        // Deleting f-work moves p-work to root (no filter), conflicting with p-root.
        let delete_conflicts = folder_delete_trigger_conflicts(&lib, "f-work");
        assert_eq!(delete_conflicts, vec![":sig".to_owned()]);
    }

    #[test]
    fn regex_trigger_validation_and_espanso_yaml_round_trip() {
        // Valid regex with named capture and internal space.
        let valid = validate_regex_trigger(r":greet\s+(?P<person>\w+)").unwrap();
        assert_eq!(valid, vec!["person".to_owned()]);

        // Empty-matching regex is rejected.
        assert_eq!(
            validate_regex_trigger("(foo)?"),
            Err(RegexTriggerError::EmptyMatch)
        );

        // Invalid syntax is rejected.
        assert!(matches!(
            validate_regex_trigger(":broken("),
            Err(RegexTriggerError::InvalidSyntax(_))
        ));

        // Too-long regex is rejected.
        assert_eq!(
            validate_regex_trigger(&"a".repeat(MAX_QUICK_REGEX_TRIGGER_CHARS + 1)),
            Err(RegexTriggerError::TooLong)
        );

        // Espanso YAML import preserves valid `regex:` and warns on invalid `regex:`.
        let yaml = r#"
matches:
  - regex: ":greet\\((?P<person>[^)]+)\\)"
    replace: "Hello {{person}}"
    label: "Greet"
  - regex: ":broken("
    replace: "Should warn"
  - regex: "(optional)?"
    replace: "Empty match should warn"
  - trigger: ":lit"
    replace: "Literal body"
"#;
        let report = parse_imported_snippets_with_report(yaml, Some("regex.yml"), 100).unwrap();
        assert_eq!(report.library.prompts.len(), 4);
        assert_eq!(
            report.library.prompts[0].trigger_mode,
            QuickTriggerMode::Regex
        );
        assert_eq!(
            report.library.prompts[0].trigger.as_deref(),
            Some(r":greet\((?P<person>[^)]+)\)")
        );
        assert_eq!(report.library.prompts[1].trigger, None);
        assert_eq!(report.library.prompts[2].trigger, None);
        assert_eq!(
            report.library.prompts[3].trigger_mode,
            QuickTriggerMode::Literal
        );
        assert_eq!(report.library.prompts[3].trigger.as_deref(), Some(":lit"));
        assert_eq!(
            report
                .warnings
                .iter()
                .filter(|w| matches!(w.kind, QuickImportWarningKind::InvalidRegexTrigger { .. }))
                .count(),
            2
        );

        // Round-trip export emits `regex:` for regex prompts and `trigger:` for literal prompts.
        let valid_only = QuickLibrary {
            folders: Vec::new(),
            prompts: vec![
                report.library.prompts[0].clone(),
                report.library.prompts[3].clone(),
            ],
        };
        let exported = export_espanso_yaml(&valid_only);
        assert_eq!(exported.exported, 2);
        assert!(exported.content.contains("regex:"));
        assert!(exported.content.contains("trigger: \":lit\""));
        let reparsed =
            parse_imported_snippets_with_report(&exported.content, Some("rt.yml"), 200).unwrap();
        assert_eq!(reparsed.library.prompts.len(), 2);
        assert_eq!(
            reparsed.library.prompts[0].trigger_mode,
            QuickTriggerMode::Regex
        );
        assert_eq!(
            reparsed.library.prompts[0].trigger,
            report.library.prompts[0].trigger
        );
    }
}
