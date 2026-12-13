//! Quick Prompts: snippets reutilizáveis em pastas, com slots fixos `1–8` (P5, D13).
//!
//! Tudo aqui é puro e **local**: nenhuma chamada de rede ou de LLM. Disparar um Quick Prompt é
//! só expandir `{{branch}}`, `{{workspace}}` e `{{clipboard}}` e entregar o texto (inserir no
//! composer ou enviar), em poucos milissegundos.
//!
//! Slots fixos: `pin_slot` é gravado no próprio snippet e o vetor de slots é posicional
//! (`[Option<_>; 8]`). Desafixar o slot 4 apenas esvazia a posição 4; o slot 5 continua no 5.

use crate::variables::{Variables, expand};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const SLOT_COUNT: usize = 8;
pub const MAX_QUICK_PROMPTS: usize = 500;
pub const MAX_QUICK_FOLDERS: usize = 100;
pub const MAX_QUICK_TITLE_CHARS: usize = 80;
pub const MAX_QUICK_NAME_CHARS: usize = 60;
pub const MAX_QUICK_TEXT_CHARS: usize = 20_000;
pub const MAX_PROJECT_PATH_CHARS: usize = 400;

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
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub updated_at: i64,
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
    /// Slot fixo `1..=8` (`Ctrl+1..8`), ou `None`.
    #[serde(default)]
    pub pin_slot: Option<u8>,
    /// Alto impacto: exige dois cliques (o 1º arma, o 2º dispara).
    #[serde(default)]
    pub confirm_2_clicks: bool,
    #[serde(default)]
    pub delivery_mode: DeliveryMode,
    #[serde(default)]
    pub updated_at: i64,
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
            pin_slot: None,
            confirm_2_clicks: false,
            delivery_mode: DeliveryMode::Insert,
            updated_at: now,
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

fn clean_scope(scope: QuickScope) -> QuickScope {
    match scope {
        QuickScope::Project(p) if !p.trim().is_empty() => QuickScope::project(p.trim()),
        QuickScope::Project(_) => QuickScope::Global,
        global => global,
    }
}

/// Limpa a biblioteca antes de gravar: limites de tamanho, ids únicos, pasta existente, slots
/// válidos e **no máximo um snippet por slot dentro de cada escopo** (o primeiro da lista fica).
pub fn sanitize_library(lib: QuickLibrary) -> QuickLibrary {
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
        folders.push(f);
        if folders.len() >= MAX_QUICK_FOLDERS {
            break;
        }
    }
    let folder_ids: HashSet<&str> = folders.iter().map(|f| f.id.as_str()).collect();

    let mut seen = HashSet::new();
    let mut taken: HashSet<(QuickScope, u8)> = HashSet::new();
    let mut prompts = Vec::new();
    for mut p in lib.prompts {
        p.id = p.id.trim().to_string();
        p.text = p.text.chars().take(MAX_QUICK_TEXT_CHARS).collect();
        if p.id.is_empty() || p.text.trim().is_empty() || !seen.insert(p.id.clone()) {
            continue;
        }
        p.title = clip(&p.title, MAX_QUICK_TITLE_CHARS);
        if p.title.is_empty() {
            p.title = clip(p.text.lines().next().unwrap_or_default(), 40);
        }
        p.icon = clip(&p.icon, 8);
        p.color = clip(&p.color, 16);
        p.scope = clean_scope(p.scope);
        p.folder_id = p.folder_id.filter(|id| folder_ids.contains(id.as_str()));
        p.pin_slot = p.pin_slot.filter(|s| (1..=SLOT_COUNT as u8).contains(s));
        if let Some(slot) = p.pin_slot
            && !taken.insert((p.scope.clone(), slot))
        {
            p.pin_slot = None;
        }
        prompts.push(p);
        if prompts.len() >= MAX_QUICK_PROMPTS {
            break;
        }
    }
    QuickLibrary { folders, prompts }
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
    /// O disparo exige dois cliques.
    pub needs_confirmation: bool,
}

/// Expande as variáveis vivas e devolve o que entregar. Sem I/O: o custo é só o do texto.
pub fn run_quick(prompt: &QuickPrompt, vars: &Variables) -> QuickRun {
    QuickRun {
        text: expand(&prompt.text, vars),
        mode: prompt.delivery_mode,
        needs_confirmation: prompt.confirm_2_clicks,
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
    let folder_map: HashMap<&str, (&str, String)> = lib
        .folders
        .iter()
        .filter(|f| f.scope.applies_to(project_key))
        .map(|f| (f.id.as_str(), (f.name.as_str(), fold_text(&f.name))))
        .collect();

    let query_folded = fold_text(query);
    let terms: Vec<&str> = query_folded.split_whitespace().collect();

    let mut matches: Vec<QuickPromptMatch<'a>> = lib
        .prompts
        .iter()
        .filter(|p| p.scope.applies_to(project_key) && scope.matches(&p.scope))
        .filter_map(|prompt| {
            let folder_info = prompt
                .folder_id
                .as_deref()
                .and_then(|id| folder_map.get(id));
            let folder_name = folder_info.map(|(name, _)| *name);
            let folder_folded = folder_info.map_or("", |(_, folded)| folded.as_str());

            let project_boost = if !prompt.scope.is_global() { 45 } else { 0 };
            let slot_boost = prompt
                .pin_slot
                .map_or(0, |s| 30 + (SLOT_COUNT as i32 + 1 - i32::from(s)));

            if terms.is_empty() {
                let empty_score = if prompt.pin_slot.is_some() { 200 } else { 0 }
                    + slot_boost
                    + if !prompt.scope.is_global() { 100 } else { 0 };
                return Some(QuickPromptMatch {
                    prompt,
                    folder_name,
                    score: empty_score,
                });
            }

            let title_folded = fold_text(&prompt.title);
            let text_folded = fold_text(&prompt.text);

            let mut score = 0i32;
            for term in &terms {
                let mut term_score = 0i32;
                if title_folded.starts_with(term) {
                    term_score = term_score.max(120);
                } else if title_folded.split_whitespace().any(|w| w.starts_with(term)) {
                    term_score = term_score.max(100);
                } else if title_folded.contains(term) {
                    term_score = term_score.max(80);
                }

                if !folder_folded.is_empty() {
                    if folder_folded.starts_with(term) {
                        term_score = term_score.max(60);
                    } else if folder_folded.contains(term) {
                        term_score = term_score.max(40);
                    }
                }

                if text_folded.contains(term) {
                    term_score = term_score.max(20);
                }

                if term_score == 0 {
                    return None;
                }
                score += term_score;
            }

            let normalized_query = terms.join(" ");
            if title_folded == normalized_query {
                score += 500;
            } else if title_folded.starts_with(&normalized_query) {
                score += 350;
            } else if title_folded
                .split_whitespace()
                .any(|w| w.starts_with(&normalized_query))
            {
                score += 220;
            }

            score += project_boost + slot_boost;

            Some(QuickPromptMatch {
                prompt,
                folder_name,
                score,
            })
        })
        .collect();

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

    matches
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

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(run.needs_confirmation);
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
}
