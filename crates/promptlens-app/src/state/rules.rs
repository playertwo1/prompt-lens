use super::*;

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

    /// Executa a avaliação determinística offline (zero chamadas de rede) para as duas estruturas escolhidas.
    pub fn run_structure_eval(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(b)) = self.effective_eval_structures() else {
            self.eval_report = None;
            cx.notify();
            return;
        };
        self.eval_report = Some(compare_structures(&a, &b));
        cx.notify();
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

    /// Exporta apenas as regras para um arquivo JSON em segundo plano.
    pub fn export_rules_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        let file_label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("promptlens-rules.json")
            .to_string();
        self.run_bg(
            cx,
            move |b| b.storage.export_rules_json(&path),
            move |state, result, cx| match result {
                Ok(report) if report.pushed == 0 && report.skipped_secrets > 0 => {
                    let skipped = report.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.rules_export_all_secrets",
                        &[("skipped", &skipped)],
                    );
                    state.notify_user(text, cx);
                }
                Ok(report) if report.pushed == 0 => {
                    let text = tx(lang, "ui.rules_export_empty").to_string();
                    state.notify_user(text, cx);
                }
                Ok(report) if report.skipped_secrets > 0 => {
                    let count = report.pushed.to_string();
                    let skipped = report.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.rules_exported_skipped",
                        &[
                            ("count", &count),
                            ("file", &file_label),
                            ("skipped", &skipped),
                        ],
                    );
                    state.notify_user(text, cx);
                }
                Ok(report) => {
                    let count = report.pushed.to_string();
                    let text = trx(
                        lang,
                        "ui.rules_exported",
                        &[("count", &count), ("file", &file_label)],
                    );
                    state.notify_user(text, cx);
                }
                Err(error) => {
                    let text = crate::i18n::format_sync_error(lang, &error);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    /// Importa apenas regras de um arquivo JSON em segundo plano.
    pub fn import_rules_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        self.synced_gen += 1;
        let generation = self.synced_gen;
        self.run_bg(
            cx,
            move |b| {
                let report = b.storage.import_rules_json(&path)?;
                let domains = (report.pulled > 0).then(|| b.synced_domains());
                Ok::<_, StorageError>((report, domains))
            },
            move |state, result, cx| match result {
                Ok((report, domains)) => {
                    if state.synced_gen == generation
                        && let Some(domains) = domains
                    {
                        state.apply_synced_domains(domains, cx);
                    }
                    let text = if report.pulled == 0 {
                        tx(lang, "ui.rules_import_empty").to_string()
                    } else if report.skipped_secrets > 0 {
                        let count = report.pulled.to_string();
                        let skipped = report.skipped_secrets.to_string();
                        trx(
                            lang,
                            "ui.rules_imported_skipped",
                            &[("count", &count), ("skipped", &skipped)],
                        )
                    } else {
                        let count = report.pulled.to_string();
                        trx(lang, "ui.rules_imported", &[("count", &count)])
                    };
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

    /// Exporta apenas as estruturas personalizadas para um arquivo JSON em segundo plano.
    pub fn export_structures_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        let file_label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("promptlens-structures.json")
            .to_string();
        self.run_bg(
            cx,
            move |b| b.storage.export_structures_json(&path),
            move |state, result, cx| match result {
                Ok(report) if report.pushed == 0 && report.skipped_secrets > 0 => {
                    let skipped = report.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.structures_export_all_secrets",
                        &[("skipped", &skipped)],
                    );
                    state.notify_user(text, cx);
                }
                Ok(report) if report.pushed == 0 => {
                    let text = tx(lang, "ui.structures_export_empty").to_string();
                    state.notify_user(text, cx);
                }
                Ok(report) if report.skipped_secrets > 0 => {
                    let count = report.pushed.to_string();
                    let skipped = report.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.structures_exported_skipped",
                        &[
                            ("count", &count),
                            ("file", &file_label),
                            ("skipped", &skipped),
                        ],
                    );
                    state.notify_user(text, cx);
                }
                Ok(report) => {
                    let count = report.pushed.to_string();
                    let text = trx(
                        lang,
                        "ui.structures_exported",
                        &[("count", &count), ("file", &file_label)],
                    );
                    state.notify_user(text, cx);
                }
                Err(error) => {
                    let text = crate::i18n::format_sync_error(lang, &error);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    /// Importa apenas estruturas personalizadas de um arquivo JSON em segundo plano.
    pub fn import_structures_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        self.synced_gen += 1;
        let generation = self.synced_gen;
        self.run_bg(
            cx,
            move |b| {
                let report = b.storage.import_structures_json(&path)?;
                let domains = (report.pulled > 0).then(|| b.synced_domains());
                Ok::<_, StorageError>((report, domains))
            },
            move |state, result, cx| match result {
                Ok((report, domains)) => {
                    if state.synced_gen == generation
                        && let Some(domains) = domains
                    {
                        state.apply_synced_domains(domains, cx);
                    }
                    let text = if report.pulled == 0 {
                        tx(lang, "ui.structures_import_empty").to_string()
                    } else if report.skipped_secrets > 0 {
                        let count = report.pulled.to_string();
                        let skipped = report.skipped_secrets.to_string();
                        trx(
                            lang,
                            "ui.structures_imported_skipped",
                            &[("count", &count), ("skipped", &skipped)],
                        )
                    } else {
                        let count = report.pulled.to_string();
                        trx(lang, "ui.structures_imported", &[("count", &count)])
                    };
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
