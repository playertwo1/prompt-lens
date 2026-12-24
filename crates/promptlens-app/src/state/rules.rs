use super::*;
use promptlens_core::fallback::{ChainOptions, DefaultCompleter};
use promptlens_core::storage::sync::SyncReport;
use std::time::Duration;

/// Modo de avaliação na aba Estruturas: montagem local 100% offline ou execução ao vivo em lote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EvalMode {
    #[default]
    Offline,
    Live,
}

/// Estado de uma execução ao vivo em lote na aba Estruturas.
#[derive(Debug, Clone)]
pub struct LiveEvalRunState {
    pub generation: u64,
    pub running: bool,
    pub completed: usize,
    pub total: usize,
    pub cancel: CancellationToken,
    pub report: Option<(LiveStructureEvalReport, LiveStructureEvalReport)>,
    pub error: Option<String>,
}

#[derive(Clone, Copy)]
struct ExportToastKeys {
    all_secrets: &'static str,
    empty: &'static str,
    exported_skipped: &'static str,
    exported: &'static str,
}

#[derive(Clone, Copy)]
struct ImportToastKeys {
    all_secrets: Option<&'static str>,
    empty: &'static str,
    imported_skipped: &'static str,
    imported: &'static str,
}

fn format_import_toast(lang: Lang, report: SyncReport, keys: ImportToastKeys) -> String {
    if report.pulled == 0
        && report.skipped_secrets > 0
        && let Some(all_secrets_key) = keys.all_secrets
    {
        let skipped = report.skipped_secrets.to_string();
        trx(lang, all_secrets_key, &[("skipped", &skipped)])
    } else if report.pulled == 0 {
        tx(lang, keys.empty).to_string()
    } else if report.skipped_secrets > 0 {
        let count = report.pulled.to_string();
        let skipped = report.skipped_secrets.to_string();
        trx(
            lang,
            keys.imported_skipped,
            &[("count", &count), ("skipped", &skipped)],
        )
    } else {
        let count = report.pulled.to_string();
        trx(lang, keys.imported, &[("count", &count)])
    }
}

impl AppState {
    /// Todas as estruturas disponíveis (embutidas + personalizadas).
    pub fn all_structures(&self) -> Vec<Structure> {
        built_in_structures()
            .into_iter()
            .chain(self.structures.iter().cloned())
            .collect()
    }

    /// Resolve o par efetivo `(Estrutura A, Estrutura B)` para a avaliação offline.
    pub fn effective_eval_structures(&self) -> (Option<Structure>, Option<Structure>) {
        let all = self.all_structures();
        let find = |id: &Option<String>| {
            id.as_deref()
                .and_then(|target| all.iter().find(|s| s.id == target).cloned())
        };
        let struct_a = find(&self.eval_struct_a)
            .or_else(|| find(&self.settings.structure_id))
            .or_else(|| all.first().cloned());
        let struct_b = find(&self.eval_struct_b)
            .or_else(|| {
                all.iter()
                    .find(|s| Some(s.id.as_str()) != struct_a.as_ref().map(|a| a.id.as_str()))
                    .cloned()
            })
            .or_else(|| struct_a.clone());
        (struct_a, struct_b)
    }

    /// Monta o contexto ativo (regras globais/do projeto, instruções extras, estilo, agente e idioma)
    /// seguindo exatamente a mesma lógica de `build_rules_prompt_preview`.
    pub fn build_eval_context(&self) -> EvalContext {
        let (style, custom_instructions) = self.resolve_active_style_and_custom();
        let workspace_name = self.project.as_ref().map_or("", |p| p.name.as_str());
        let project_key = self.project_key();
        let rules = applicable_rules(&self.rules, workspace_name, project_key.as_deref());
        EvalContext {
            rules,
            custom_instructions,
            agent: self.settings.agent.clone(),
            style,
            output_language: self.settings.output_language.clone(),
        }
    }

    /// Executa a avaliação determinística offline (zero chamadas de rede) para as duas estruturas escolhidas.
    pub fn run_structure_eval(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(b)) = self.effective_eval_structures() else {
            self.eval_report = None;
            cx.notify();
            return;
        };
        let eval_ctx = self.build_eval_context();
        self.eval_report = Some(compare_structures(&a, &b, &self.eval_cases, &eval_ctx));
        cx.notify();
    }

    /// Resolve o perfil efetivo selecionado para avaliação ao vivo em lote.
    pub fn effective_eval_profile(&self) -> Option<String> {
        let valid = |id: &Option<String>| {
            id.as_deref()
                .filter(|target| self.profiles.iter().any(|p| p.enabled && p.id == *target))
                .map(str::to_string)
        };
        valid(&self.eval_profile_id)
            .or_else(|| {
                self.active_profile_id()
                    .filter(|target| self.profiles.iter().any(|p| p.enabled && p.id == *target))
                    .map(str::to_string)
            })
            .or_else(|| {
                self.profiles
                    .iter()
                    .find(|p| p.enabled)
                    .map(|p| p.id.clone())
            })
    }

    /// `true` quando há um lote de avaliação ao vivo em andamento.
    pub fn is_live_eval_running(&self) -> bool {
        self.eval_live_run.as_ref().is_some_and(|r| r.running)
    }

    /// Alterna entre avaliação Offline e Ao vivo, cancelando qualquer lote em andamento.
    pub fn set_eval_mode(&mut self, mode: EvalMode, cx: &mut Context<Self>) {
        if self.eval_mode != mode {
            self.cancel_live_structure_eval(cx);
            self.eval_mode = mode;
            cx.notify();
        }
    }

    /// Seleciona o perfil de provedor para a avaliação ao vivo.
    pub fn set_eval_profile(&mut self, profile_id: String, cx: &mut Context<Self>) {
        self.eval_profile_id = Some(profile_id);
        if let Some(run) = &mut self.eval_live_run
            && !run.running
        {
            run.report = None;
            run.error = None;
        }
        cx.notify();
    }

    /// Cancela imediatamente qualquer avaliação ao vivo em andamento sem corromper o estado.
    pub fn cancel_live_structure_eval(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = &mut self.eval_live_run
            && run.running
        {
            run.cancel.cancel();
            run.running = false;
            cx.notify();
        }
    }

    /// Executa a avaliação ao vivo em lote para as duas estruturas escolhidas usando o perfil selecionado.
    pub fn run_live_structure_eval(&mut self, cx: &mut Context<Self>) {
        if self.is_live_eval_running() {
            return;
        }
        let (Some(struct_a), Some(struct_b)) = self.effective_eval_structures() else {
            return;
        };
        let Some(profile_id) = self.effective_eval_profile() else {
            return;
        };
        let enabled_cases: Vec<EvalCase> = self
            .eval_cases
            .iter()
            .filter(|c| c.enabled && !c.request.trim().is_empty())
            .cloned()
            .collect();
        if enabled_cases.is_empty() {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };

        self.eval_live_gen = self.eval_live_gen.wrapping_add(1);
        let generation = self.eval_live_gen;
        let cancel = CancellationToken::new();
        let total = enabled_cases.len().saturating_mul(2);
        self.eval_live_run = Some(LiveEvalRunState {
            generation,
            running: true,
            completed: 0,
            total,
            cancel: cancel.clone(),
            report: None,
            error: None,
        });

        let eval_ctx = self.build_eval_context();
        let profiles = self.profiles.clone();
        let clis = self.clis.clone();
        let allow_env = self.settings.allow_env_keys;
        let timeout_s = self.settings.timeout_seconds.max(5);
        let fallback_on = self.settings.fallback_on;
        cx.notify();

        let (progress_tx, progress_rx) = std::sync::mpsc::channel::<LiveEvalProgress>();

        let progress_cancel = cancel.clone();
        cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            loop {
                let mut latest = None;
                let mut disconnected = false;
                loop {
                    match progress_rx.try_recv() {
                        Ok(ev) => latest = Some(ev),
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
                if let Some(ev) = latest {
                    let active = this
                        .update(cx, |state, cx| {
                            if let Some(run) = &mut state.eval_live_run
                                && run.generation == generation
                                && run.running
                            {
                                run.completed = ev.completed.min(ev.total);
                                run.total = ev.total;
                                cx.notify();
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if !active {
                        break;
                    }
                }
                if disconnected || progress_cancel.is_cancelled() {
                    break;
                }
                executor.timer(Duration::from_millis(80)).await;
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            let runtime = promptlens_core::runtime::shared();
            let run_cancel = cancel.clone();
            let handle = runtime.spawn(async move {
                let (chain, _labels) = resolve_ab_slot_chain(
                    backend,
                    profiles,
                    clis,
                    profile_id,
                    allow_env,
                    run_cancel.clone(),
                )
                .await;
                if run_cancel.is_cancelled() {
                    return Ok::<_, String>(None);
                }
                let completer = DefaultCompleter::new().map_err(|e| e.message)?;
                let opts = LiveEvalOptions {
                    chain_options: ChainOptions {
                        timeout: Duration::from_secs(timeout_s),
                        fallback_on,
                        ..ChainOptions::default()
                    },
                    ..LiveEvalOptions::default()
                };
                let (rep_a, rep_b) = compare_structures_live(
                    &struct_a,
                    &struct_b,
                    &enabled_cases,
                    &eval_ctx,
                    &chain,
                    Arc::new(completer),
                    &opts,
                    &run_cancel,
                    Some(progress_tx),
                )
                .await;
                Ok(Some((rep_a, rep_b)))
            });

            let joined = handle.await;
            let _ = this.update(cx, |state, cx| {
                let Some(run) = &mut state.eval_live_run else {
                    return;
                };
                if run.generation != generation {
                    return;
                }
                run.running = false;
                match joined {
                    Ok(Ok(Some((rep_a, rep_b)))) => {
                        run.completed = run.total;
                        run.report = Some((rep_a, rep_b));
                        run.error = None;
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(msg)) => {
                        run.error = Some(msg);
                    }
                    Err(err) => {
                        run.error = Some(err.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Persiste a lista de casos de avaliação em segundo plano sem bloquear a thread de UI.
    fn persist_eval_cases(&mut self, cases: Vec<EvalCase>, cx: &mut Context<Self>) {
        self.eval_cases = cases.clone();
        self.eval_cases_gen += 1;
        self.eval_report = None;
        self.sync_process_cache(cx);
        cx.notify();
        self.run_bg(
            cx,
            move |b| {
                b.storage.save_eval_cases(cases)?;
                Ok::<_, StorageError>(FileStamp::read(&b.storage.dir().join("eval_cases.json")))
            },
            move |state, result, cx| match result {
                Ok(stamp) => {
                    mutate_cached_stamps(cx, |s| s.eval_cases = stamp);
                }
                Err(error) => {
                    eprintln!("PromptLens: failed to save eval cases: {error}");
                    let text = crate::i18n::format_sync_error(state.lang, &error);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    /// Salva (cria ou atualiza) um caso de teste personalizado para a avaliação offline.
    pub fn save_eval_case(&mut self, mut case: EvalCase, cx: &mut Context<Self>) {
        let mut list = self.eval_cases.clone();
        if case.id.trim().is_empty() {
            case.id = format!("eval-{}", new_id());
        }
        match list.iter_mut().find(|c| c.id == case.id) {
            Some(slot) => *slot = case,
            None => list.push(case),
        }
        self.persist_eval_cases(list, cx);
    }

    /// Alterna se um caso de teste está habilitado na próxima avaliação.
    pub fn toggle_eval_case(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut list = self.eval_cases.clone();
        if let Some(case) = list.iter_mut().find(|c| c.id == id) {
            case.enabled = !case.enabled;
            self.persist_eval_cases(list, cx);
        }
    }

    /// Remove um caso de teste da suíte local.
    pub fn delete_eval_case(&mut self, id: &str, cx: &mut Context<Self>) {
        let list: Vec<EvalCase> = self
            .eval_cases
            .iter()
            .filter(|c| c.id != id)
            .cloned()
            .collect();
        self.persist_eval_cases(list, cx);
    }

    /// Carrega os 8 casos de referência de `fixtures-eval.json` sem duplicar IDs existentes.
    pub fn load_starter_eval_cases(&mut self, cx: &mut Context<Self>) {
        let (merged, added) = merge_eval_cases(&self.eval_cases, reference_eval_cases());
        let lang = self.lang;
        if added == 0 {
            let text = tx(lang, "rules.eval_starters_already_loaded").to_string();
            self.notify_user(text, cx);
            return;
        }
        self.persist_eval_cases(merged, cx);
        let count = added.to_string();
        let text = trx(lang, "rules.eval_starters_loaded", &[("count", &count)]);
        self.notify_user(text, cx);
    }

    /// Exporta os casos de avaliação para um arquivo JSON em segundo plano (com varredura de segredos).
    pub fn export_eval_cases_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.export_domain_json(
            path,
            "promptlens-eval-cases.json",
            ExportToastKeys {
                all_secrets: "rules.eval_export_all_secrets",
                empty: "rules.eval_export_empty",
                exported_skipped: "rules.eval_exported_skipped",
                exported: "rules.eval_exported",
            },
            Storage::export_eval_cases_json,
            cx,
        );
    }

    /// Importa casos de avaliação de um arquivo JSON em segundo plano (com varredura de segredos).
    pub fn import_eval_cases_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        self.eval_cases_gen += 1;
        let generation = self.eval_cases_gen;
        self.run_bg(
            cx,
            move |b| {
                let report = b.storage.import_eval_cases_json(&path)?;
                let cases = (report.pulled > 0)
                    .then(|| b.storage.eval_cases())
                    .transpose()?;
                let stamp = FileStamp::read(&b.storage.dir().join("eval_cases.json"));
                Ok::<_, StorageError>((report, cases, stamp))
            },
            move |state, result, cx| match result {
                Ok((report, cases, stamp)) => {
                    if state.eval_cases_gen == generation
                        && let Some(cases) = cases
                    {
                        state.eval_cases = cases;
                        state.eval_report = None;
                        state.sync_process_cache(cx);
                        mutate_cached_stamps(cx, |s| s.eval_cases = stamp);
                    }
                    let text = format_import_toast(
                        lang,
                        report,
                        ImportToastKeys {
                            all_secrets: Some("rules.eval_import_all_secrets"),
                            empty: "rules.eval_import_empty",
                            imported_skipped: "rules.eval_imported_skipped",
                            imported: "rules.eval_imported",
                        },
                    );
                    state.notify_user(text, cx);
                    cx.notify();
                }
                Err(error) => {
                    let text = crate::i18n::format_sync_error(lang, &error);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    /// Grava uma regra (nova ou existente). `project_only` vale só para o projeto atual.
    pub fn save_rule(
        &mut self,
        id: Option<String>,
        text: String,
        project_only: bool,
        cx: &mut Context<Self>,
    ) {
        let scope = if project_only {
            self.project_key()
                .map(|k| project_scope(&k))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let mut rules = self.rules.clone();
        match id
            .as_ref()
            .and_then(|id| rules.iter_mut().find(|r| &r.id == id))
        {
            Some(rule) => {
                rule.text = text;
                rule.scope = scope;
            }
            None => rules.push(Rule {
                id: new_id(),
                text,
                scope,
                enabled: true,
            }),
        }
        self.persist_rules(rules, cx);
    }

    pub fn delete_rule(&mut self, id: &str, cx: &mut Context<Self>) {
        let rules: Vec<Rule> = self.rules.iter().filter(|r| r.id != id).cloned().collect();
        self.persist_rules(rules, cx);
    }

    pub fn toggle_rule(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut rules = self.rules.clone();
        if let Some(r) = rules.iter_mut().find(|r| r.id == id) {
            r.enabled = !r.enabled;
        }
        self.persist_rules(rules, cx);
    }

    /// Reordena uma regra visível no escopo do projeto atual trocando-a com a vizinha visível.
    /// Retorna `true` quando a ordem efetivamente muda.
    pub fn move_rule_in_scope(&mut self, id: &str, delta: isize) -> bool {
        if delta == 0 {
            return false;
        }
        let scope_key = self.project_key().map(|k| project_scope(&k));
        let visible_indices: Vec<usize> = self
            .rules
            .iter()
            .enumerate()
            .filter_map(|(idx, r)| {
                (r.scope.is_empty() || scope_key.as_deref() == Some(r.scope.as_str()))
                    .then_some(idx)
            })
            .collect();
        let Some(pos) = visible_indices
            .iter()
            .position(|&idx| self.rules[idx].id == id)
        else {
            return false;
        };
        let target_pos = pos as isize + delta;
        if target_pos < 0 || target_pos as usize >= visible_indices.len() {
            return false;
        }
        let from = visible_indices[pos];
        let to = visible_indices[target_pos as usize];
        self.rules.swap(from, to);
        true
    }

    pub fn move_rule(&mut self, id: &str, delta: isize, cx: &mut Context<Self>) {
        if self.move_rule_in_scope(id, delta) {
            let rules = self.rules.clone();
            self.persist_rules(rules, cx);
        }
    }

    pub(super) fn persist_rules(&mut self, rules: Vec<Rule>, cx: &mut Context<Self>) {
        self.rules = rules.clone();
        self.persist_and_sync(SyncDomain::Rules, cx, move |b| b.storage.save_rules(rules));
    }

    fn export_domain_json(
        &mut self,
        path: PathBuf,
        default_filename: &'static str,
        keys: ExportToastKeys,
        export_fn: fn(&Storage, &Path) -> Result<SyncReport, StorageError>,
        cx: &mut Context<Self>,
    ) {
        let lang = self.lang;
        let file_label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(default_filename)
            .to_string();
        self.run_bg(
            cx,
            move |b| export_fn(&b.storage, &path),
            move |state, result, cx| {
                let text = match result {
                    Ok(report) if report.pushed == 0 && report.skipped_secrets > 0 => {
                        let skipped = report.skipped_secrets.to_string();
                        trx(lang, keys.all_secrets, &[("skipped", &skipped)])
                    }
                    Ok(report) if report.pushed == 0 => tx(lang, keys.empty).to_string(),
                    Ok(report) if report.skipped_secrets > 0 => {
                        let count = report.pushed.to_string();
                        let skipped = report.skipped_secrets.to_string();
                        trx(
                            lang,
                            keys.exported_skipped,
                            &[
                                ("count", &count),
                                ("file", &file_label),
                                ("skipped", &skipped),
                            ],
                        )
                    }
                    Ok(report) => {
                        let count = report.pushed.to_string();
                        trx(
                            lang,
                            keys.exported,
                            &[("count", &count), ("file", &file_label)],
                        )
                    }
                    Err(error) => crate::i18n::format_sync_error(lang, &error),
                };
                state.notify_user(text, cx);
            },
        );
    }

    fn import_synced_domain_json(
        &mut self,
        path: PathBuf,
        keys: ImportToastKeys,
        import_fn: fn(&Storage, &Path) -> Result<SyncReport, StorageError>,
        cx: &mut Context<Self>,
    ) {
        let lang = self.lang;
        self.synced_gen += 1;
        let generation = self.synced_gen;
        let filters_gen = self.project_filters_gen;
        self.run_bg(
            cx,
            move |b| {
                let report = import_fn(&b.storage, &path)?;
                let domains = (report.pulled > 0).then(|| b.synced_domains());
                Ok::<_, StorageError>((report, domains))
            },
            move |state, result, cx| match result {
                Ok((report, domains)) => {
                    if let Some(domains) = domains {
                        state.apply_synced_domains(domains, generation, filters_gen, cx);
                    }
                    let text = format_import_toast(lang, report, keys);
                    state.notify_user(text, cx);
                    cx.notify();
                }
                Err(error) => {
                    let text = crate::i18n::format_sync_error(lang, &error);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    /// Exporta apenas as regras para um arquivo JSON em segundo plano.
    pub fn export_rules_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.export_domain_json(
            path,
            "promptlens-rules.json",
            ExportToastKeys {
                all_secrets: "ui.rules_export_all_secrets",
                empty: "ui.rules_export_empty",
                exported_skipped: "ui.rules_exported_skipped",
                exported: "ui.rules_exported",
            },
            Storage::export_rules_json,
            cx,
        );
    }

    /// Importa apenas regras de um arquivo JSON em segundo plano.
    pub fn import_rules_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.import_synced_domain_json(
            path,
            ImportToastKeys {
                all_secrets: None,
                empty: "ui.rules_import_empty",
                imported_skipped: "ui.rules_imported_skipped",
                imported: "ui.rules_imported",
            },
            Storage::import_rules_json,
            cx,
        );
    }

    /// Exporta apenas as estruturas personalizadas para um arquivo JSON em segundo plano.
    pub fn export_structures_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.export_domain_json(
            path,
            "promptlens-structures.json",
            ExportToastKeys {
                all_secrets: "ui.structures_export_all_secrets",
                empty: "ui.structures_export_empty",
                exported_skipped: "ui.structures_exported_skipped",
                exported: "ui.structures_exported",
            },
            Storage::export_structures_json,
            cx,
        );
    }

    /// Importa apenas estruturas personalizadas de um arquivo JSON em segundo plano.
    pub fn import_structures_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.import_synced_domain_json(
            path,
            ImportToastKeys {
                all_secrets: None,
                empty: "ui.structures_import_empty",
                imported_skipped: "ui.structures_imported_skipped",
                imported: "ui.structures_imported",
            },
            Storage::import_structures_json,
            cx,
        );
    }

    pub fn save_structure(
        &mut self,
        id: Option<String>,
        label: String,
        sections: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let mut list = self.structures.clone();
        match id
            .as_ref()
            .and_then(|id| list.iter_mut().find(|s| &s.id == id))
        {
            Some(s) => {
                s.label = label;
                s.sections = sections;
            }
            None => list.push(Structure {
                id: format!("custom-{}", new_id()),
                label,
                sections,
            }),
        }
        self.persist_structures(list, cx);
    }

    pub fn delete_structure(&mut self, id: &str, cx: &mut Context<Self>) {
        let list: Vec<Structure> = self
            .structures
            .iter()
            .filter(|s| s.id != id)
            .cloned()
            .collect();
        if self.settings.structure_id.as_deref() == Some(id) {
            self.settings.structure_id = None;
            self.quick = QuickSel::Auto;
            self.save_settings(cx);
        }
        self.persist_structures(list, cx);
    }

    pub(super) fn persist_structures(&mut self, list: Vec<Structure>, cx: &mut Context<Self>) {
        self.structures = list.clone();
        self.persist_and_sync(SyncDomain::Structures, cx, move |b| {
            b.storage.save_structures(list)
        });
    }

    pub fn set_default_structure(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.quick = id.clone().map_or(QuickSel::Auto, QuickSel::Structure);
        self.settings.structure_id = id;
        self.save_settings(cx);
        cx.notify();
    }

    // ------------------------------------------------------------------------------------
    // Quick Prompts, pastas e slots fixos 1–8 (P5)
}
