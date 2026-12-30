use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct SyncedFileStamps {
    pub rules: Option<Option<FileStamp>>,
    pub structures: Option<Option<FileStamp>>,
    pub quick: Option<Option<FileStamp>>,
    pub project_filters: Option<Option<FileStamp>>,
}

impl SyncedFileStamps {
    pub(super) fn apply_to(self, stamps: &mut StorageFileStamps) {
        if let Some(s) = self.rules {
            stamps.rules = s;
        }
        if let Some(s) = self.structures {
            stamps.structures = s;
        }
        if let Some(s) = self.quick {
            stamps.quick = s;
        }
        if let Some(s) = self.project_filters {
            stamps.project_filters = s;
        }
    }
}

impl AppState {
    /// Roda `work` fora da thread de UI e entrega o resultado a `done` já na thread de UI.
    pub fn run_bg<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(Arc<Backend>) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let out = cx
                .background_executor()
                .spawn(async move { work(backend) })
                .await;
            let _ = this.update(cx, |state, cx| done(state, out, cx));
        })
        .detach();
    }

    /// Avisa o usuário por alguns segundos (toast simples).
    pub fn notify_user(&mut self, text: String, cx: &mut Context<Self>) {
        self.notice = Some(text);
        self.notice_gen += 1;
        let generation = self.notice_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(6)).await;
            let _ = this.update(cx, |state, cx| {
                if state.notice_gen == generation {
                    state.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn report_save(&mut self, result: Result<(), SaveError>, cx: &mut Context<Self>) {
        if let Err(error) = result {
            eprintln!("PromptLens: save failed: {error}");
            let text = crate::i18n::format_save_error(self.lang, &error);
            self.notify_user(text, cx);
        }
    }

    pub(super) fn notify_warnings(&mut self, warnings: &[String], cx: &mut Context<Self>) {
        if let Some(text) = format_warnings(self.lang, warnings) {
            self.notify_user(text, cx);
        }
    }

    pub fn set_quick_lib(&mut self, lib: QuickLibrary) {
        self.quick_search_index = QuickSearchIndex::new(&lib);
        crate::app::sync_expander(crate::app::ExpanderSync::QuickLibrary {
            folders: lib.folders.clone(),
            prompts: lib.prompts.clone(),
        });
        self.quick_lib = lib;
    }

    pub(super) fn apply_synced_domains(
        &mut self,
        domains: SyncedDomains,
        synced_gen: u64,
        project_filters_gen: u64,
        cx: &mut Context<Self>,
    ) {
        let synced_fresh = self.synced_gen == synced_gen;
        let filters_fresh = self.project_filters_gen == project_filters_gen;
        if !synced_fresh && !filters_fresh {
            return;
        }
        let mut applied = false;
        let has_synced =
            domains.rules.is_some() || domains.structures.is_some() || domains.quick.is_some();
        if synced_fresh && has_synced {
            self.synced_gen += 1;
            if let Some(rules) = domains.rules {
                self.rules = rules;
            }
            if let Some(structures) = domains.structures {
                self.structures = structures;
            }
            if let Some(quick) = domains.quick {
                self.set_quick_lib(quick);
            }
            applied = true;
        }
        let mut filters_changed = false;
        if filters_fresh && let Some(project_filters) = domains.project_filters {
            let next: HashMap<String, ProjectFilters> = project_filters.into_iter().collect();
            if next != self.project_filters {
                self.project_filters_gen += 1;
                self.project_filters = next;
                filters_changed = true;
                applied = true;
            }
        }
        if applied {
            self.sync_process_cache(cx);
        }
        if filters_changed && self.project.is_some() {
            let prompt = self.preview.take().map(|(p, _)| p).unwrap_or_default();
            self.refresh_context(prompt, cx);
        }
        let warnings: Vec<String> = domains
            .warnings
            .into_iter()
            .filter(|w| match w.domain {
                crate::backend::StorageDomain::ProjectFilters => filters_fresh,
                _ => synced_fresh,
            })
            .map(|w| crate::i18n::format_storage_warning(self.lang, w))
            .collect();
        self.notify_warnings(&warnings, cx);
    }

    pub(super) fn sync_warm_stamps(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut StorageFileStamps),
    ) {
        mutate_cached_stamps(cx, update);
    }

    /// Salva um domínio sincronizado (`rules`, `structures`, `quick` ou `project_filters`), executa
    /// `auto_sync` apenas quando o domínio está ativo em `settings.sync_scope`, reporta erros de
    /// gravação/sync e recarrega somente os domínios sincronizados (ou o domínio cuja gravação
    /// falhou) para não sobrescrever domínios desativados em memória.
    pub(super) fn persist_and_sync(
        &mut self,
        domain: SyncDomain,
        cx: &mut Context<Self>,
        save: impl FnOnce(&Backend) -> Result<(), StorageError> + Send + 'static,
    ) {
        self.sync_process_cache(cx);
        if domain == SyncDomain::ProjectFilters {
            self.project_filters_gen += 1;
        } else {
            self.synced_gen += 1;
        }
        let generation = self.synced_gen;
        let filters_gen = self.project_filters_gen;
        let lang = self.lang;
        let scope = self.settings.sync_scope;
        let domain_enabled = domain.is_enabled(scope);
        let Some(backend) = self.backend.clone() else {
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let (saved, sync, domains, stamps) = cx
                .background_executor()
                .spawn(async move {
                    let saved = save(&backend);
                    let sync = domain_enabled.then(|| backend.auto_sync(scope)).flatten();
                    let reload_scope = SyncScope {
                        rules: (saved.is_err() && domain == SyncDomain::Rules)
                            || (sync.is_some() && scope.rules),
                        structures: (saved.is_err() && domain == SyncDomain::Structures)
                            || (sync.is_some() && scope.structures),
                        quick_prompts: (saved.is_err() && domain == SyncDomain::Quick)
                            || (sync.is_some() && scope.quick_prompts),
                    };
                    let reload_project_filters = (saved.is_err()
                        && domain == SyncDomain::ProjectFilters)
                        || (sync.is_some() && scope.any());
                    let domains = (reload_scope.any() || reload_project_filters).then(|| {
                        backend.synced_domains_for_reload(reload_scope, reload_project_filters)
                    });
                    let dir = backend.storage.dir();
                    let stamps = SyncedFileStamps {
                        rules: (domain == SyncDomain::Rules || (sync.is_some() && scope.rules))
                            .then(|| FileStamp::read(&dir.join("rules.json"))),
                        structures: (domain == SyncDomain::Structures
                            || (sync.is_some() && scope.structures))
                            .then(|| FileStamp::read(&dir.join("structures.json"))),
                        quick: (domain == SyncDomain::Quick
                            || (sync.is_some() && scope.quick_prompts))
                            .then(|| FileStamp::read(&dir.join("quick.json"))),
                        project_filters: (domain == SyncDomain::ProjectFilters
                            || (sync.is_some() && scope.any()))
                        .then(|| FileStamp::read(&dir.join("project_filters.json"))),
                    };
                    (saved, sync, domains, stamps)
                })
                .await;
            let updated = this.update(cx, |state, cx| {
                if let Err(err) = saved {
                    state.report_save(Err(err.into()), cx);
                }
                if let Some(Err(err)) = sync {
                    eprintln!("PromptLens: sync failed: {err}");
                    let text = crate::i18n::format_sync_error(lang, &err);
                    state.notify_user(text, cx);
                }
                state.sync_warm_stamps(cx, |cached| stamps.apply_to(cached));
                if let Some(domains) = domains.clone() {
                    state.apply_synced_domains(domains, generation, filters_gen, cx);
                }
                cx.notify();
            });
            if updated.is_err() {
                cx.update(|cx| {
                    mutate_cached_stamps(cx, |cached| stamps.apply_to(cached));
                    if let Some(domains) = domains {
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
        cx.notify();
    }

    // ------------------------------------------------------------------------------------
    // Carga inicial e cache de processo
}
