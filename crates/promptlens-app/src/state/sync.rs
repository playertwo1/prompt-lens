use super::*;

impl AppState {
    /// Relê branch e workspace do projeto atual em segundo plano.
    pub fn refresh_live_vars(&mut self, cx: &mut Context<Self>) {
        self.live_vars_gen = self.live_vars_gen.wrapping_add(1);
        let generation = self.live_vars_gen;
        let root = self.project_path();
        let name = self.project_name_raw();
        cx.spawn(async move |this, cx| {
            let vars = cx
                .background_executor()
                .spawn(async move { Variables::from_project(root.as_deref(), &name, None) })
                .await;
            let _ = this.update(cx, |state, cx| {
                if state.apply_live_vars(generation, vars) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn apply_live_vars(&mut self, generation: u64, vars: Variables) -> bool {
        if self.live_vars_gen != generation {
            return false;
        }
        self.live_vars = vars;
        crate::app::sync_expander(crate::app::ExpanderSync::LiveVars(self.live_vars.clone()));
        true
    }

    pub(super) fn project_name_raw(&self) -> String {
        self.project
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_default()
    }

    /// Expande variáveis vivas (`{{branch}}`, `{{workspace}}`, `{{clipboard}}`, `{{date}}`,
    /// `{{time}}`, `{{datetime}}`, `{{selection}}`, `{{snippet:...}}`) no texto que vai ser entregue.
    pub fn expand_for_delivery(&self, text: &str, cx: &gpui::App) -> String {
        if !text.contains("{{") {
            return text.to_string();
        }
        let lookup = |wanted: &str| {
            self.quick_lib
                .prompts
                .iter()
                .find(|p| {
                    p.title.eq_ignore_ascii_case(wanted)
                        || p.trigger
                            .as_deref()
                            .is_some_and(|t| t.eq_ignore_ascii_case(wanted))
                        || p.id.eq_ignore_ascii_case(wanted)
                })
                .map(|p| p.text.as_str())
        };
        let clipboard =
            if promptlens_core::variables::mentions_clipboard_with_snippets(text, &lookup) {
                cx.read_from_clipboard().and_then(|item| item.text())
            } else {
                None
            };
        let vars = self.quick_vars_with_clipboard(clipboard);
        promptlens_core::variables::expand_with_snippets(text, &vars, &lookup)
    }

    pub fn set_sync_path(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        self.settings.sync_file_path = path.filter(|p| !p.trim().is_empty());
        if self.settings.sync_file_path.is_none() {
            self.sync_ui.last_error = None;
        }
        self.save_settings(cx);
        cx.notify();
    }

    pub fn set_sync_scope(&mut self, scope: SyncScope, cx: &mut Context<Self>) {
        if self.settings.sync_scope == scope {
            return;
        }
        self.settings.sync_scope = scope;
        self.save_settings(cx);
        cx.notify();
    }

    /// Sync ao abrir: puxa o que as outras máquinas mudaram (silencioso se nada mudou).
    pub(super) fn startup_sync(&mut self, cx: &mut Context<Self>) {
        if !self.settings.sync_scope.any()
            || self
                .settings
                .sync_file_path
                .as_deref()
                .is_none_or(|p| p.trim().is_empty())
        {
            return;
        }
        self.run_sync(SyncAction::Now, false, cx);
    }

    pub fn run_sync(&mut self, action: SyncAction, announce: bool, cx: &mut Context<Self>) {
        if self.sync_ui.in_flight {
            return;
        }
        let configured = self
            .settings
            .sync_file_path
            .clone()
            .filter(|p| !p.trim().is_empty());
        if matches!(action, SyncAction::Now) && configured.is_none() {
            let text = tx(self.lang, "ui.sync_no_path").to_string();
            self.notify_user(text, cx);
            return;
        }
        if !self.settings.sync_scope.any() {
            if announce {
                let text = tx(self.lang, "ui.sync_status_no_scope").to_string();
                self.notify_user(text, cx);
            }
            return;
        }
        let lang = self.lang;
        let scope = self.settings.sync_scope;
        self.synced_gen += 1;
        let generation = self.synced_gen;
        let filters_gen = self.project_filters_gen;
        let Some(backend) = self.backend.clone() else {
            return;
        };
        self.sync_ui.in_flight = true;
        self.sync_ui.last_error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let is_export = matches!(&action, SyncAction::Export(_));
                    let result = match (&action, &configured) {
                        (SyncAction::Now, Some(path)) => backend
                            .storage
                            .sync_with_file_with_scope(Path::new(path), scope),
                        (SyncAction::Export(path), _) => {
                            backend.storage.export_json_with_scope(path, scope)
                        }
                        (SyncAction::Import(path), _) => {
                            backend.storage.import_json_with_scope(path, scope)
                        }
                        (SyncAction::Now, None) => return Err(StorageError::NotFound),
                    };
                    let report = result?;
                    let reload_scope = SyncScope {
                        rules: !is_export && scope.rules && report.rules.pulled > 0,
                        structures: !is_export && scope.structures && report.structures.pulled > 0,
                        quick_prompts: !is_export
                            && scope.quick_prompts
                            && report.quick_prompts.pulled > 0,
                    };
                    let reload_project_filters =
                        !is_export && scope.any() && report.project_filters.pulled > 0;
                    let domains = (reload_scope.any() || reload_project_filters).then(|| {
                        backend.synced_domains_for_reload(reload_scope, reload_project_filters)
                    });
                    let dir = backend.storage.dir();
                    let stamps = background::SyncedFileStamps {
                        rules: reload_scope
                            .rules
                            .then(|| FileStamp::read(&dir.join("rules.json"))),
                        structures: reload_scope
                            .structures
                            .then(|| FileStamp::read(&dir.join("structures.json"))),
                        quick: reload_scope
                            .quick_prompts
                            .then(|| FileStamp::read(&dir.join("quick.json"))),
                        project_filters: reload_project_filters
                            .then(|| FileStamp::read(&dir.join("project_filters.json"))),
                    };
                    Ok::<_, StorageError>((report, domains, stamps))
                })
                .await;
            let cached_domains = result.as_ref().ok().and_then(|(_, d, _)| d.clone());
            let cached_stamps = result.as_ref().ok().map(|(_, _, s)| *s);
            let updated = this.update(cx, |state, cx| match result {
                Ok((report, domains, stamps)) => {
                    let rules_status =
                        crate::i18n::format_sync_domain_status(lang, report.rules, scope.rules);
                    let structures_status = crate::i18n::format_sync_domain_status(
                        lang,
                        report.structures,
                        scope.structures,
                    );
                    let quick_status = crate::i18n::format_sync_domain_status(
                        lang,
                        report.quick_prompts,
                        scope.quick_prompts,
                    );
                    let summary = trx(
                        lang,
                        "ui.sync_done",
                        &[
                            ("rules", &rules_status),
                            ("structures", &structures_status),
                            ("quick", &quick_status),
                            ("skipped", &report.skipped_secrets.to_string()),
                        ],
                    );
                    state.sync_ui.in_flight = false;
                    state.sync_ui.last_synced_at = state.quick_vars_with_clipboard(None).time;
                    state.sync_ui.last_summary = Some(summary.clone());
                    state.sync_ui.last_error = None;
                    if announce || report.pulled > 0 {
                        state.notify_user(summary, cx);
                    }
                    state.sync_warm_stamps(cx, |cached| stamps.apply_to(cached));
                    if let Some(domains) = domains {
                        state.apply_synced_domains(domains, generation, filters_gen, cx);
                    }
                    cx.notify();
                }
                Err(error) => {
                    eprintln!("PromptLens: sync failed: {error}");
                    let text = crate::i18n::format_sync_error(lang, &error);
                    state.sync_ui.in_flight = false;
                    state.sync_ui.last_error = Some(text.clone());
                    state.notify_user(text, cx);
                    cx.notify();
                }
            });
            if updated.is_err() && (cached_stamps.is_some() || cached_domains.is_some()) {
                cx.update(|cx| {
                    if let Some(stamps) = cached_stamps {
                        mutate_cached_stamps(cx, |cached| stamps.apply_to(cached));
                    }
                    if let Some(domains) = cached_domains {
                        mutate_cached_snapshot(cx, |snap| {
                            if let Some(rules) = domains.rules {
                                snap.rules = rules;
                            }
                            if let Some(structures) = domains.structures {
                                snap.structures = structures;
                            }
                            if let Some(quick) = domains.quick {
                                snap.quick = quick;
                            }
                            if let Some(project_filters) = domains.project_filters {
                                snap.project_filters = project_filters;
                            }
                        });
                    }
                });
            }
        })
        .detach();
    }

    /// Abre um arquivo do contexto (caminho relativo ao projeto) no editor configurado.
    pub fn open_context_file(&mut self, relative: String, cx: &mut Context<Self>) {
        let rel = Path::new(&relative);
        let unsafe_path = rel.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        });
        let Some(root) = self.project_path().filter(|_| !unsafe_path) else {
            return;
        };
        let path = root.join(rel);
        let editor = self.prefs.editor.clone();
        let lang = self.lang;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    WindowsFileOpener.open(&OpenRequest {
                        path,
                        line: None,
                        editor,
                    })
                })
                .await;
            if let Err(error) = result {
                eprintln!("PromptLens: open context file failed: {error}");
                let _ = this.update(cx, |state, cx| {
                    let text = crate::i18n::format_file_open_error(lang, &error);
                    state.notify_user(text, cx);
                });
            }
        })
        .detach();
    }

    // ------------------------------------------------------------------------------------
    // Projeto, nível e modo rápido
}
