use super::*;

impl AppState {
    /// Monta um `Snapshot` atualizado a partir do estado atual em memória (sem avisos antigos).
    pub fn capture_snapshot(&self) -> Snapshot {
        Snapshot {
            settings: self.settings.clone(),
            prefs: self.prefs.clone(),
            projects: self.projects.clone(),
            profiles: self.profiles.clone(),
            rules: self.rules.clone(),
            structures: self.structures.clone(),
            eval_cases: self.eval_cases.clone(),
            quick: self.quick_lib.clone(),
            clis: self.clis.clone(),
            telemetry: self.telemetry.clone(),
            mcp_config: self.agent.export_mcp_config_store(),
            project_filters: self
                .project_filters
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            key_sources: self.key_sources.clone(),
            detected_env_vars: self.detected_env_vars.clone(),
            history_count: self.history_count,
            warnings: Vec::new(),
        }
    }

    /// Grava o `Snapshot` mais recente no cache de processo para que a próxima reabertura da
    /// bandeja reflita todas as mutações feitas nesta janela.
    pub fn sync_process_cache(&self, cx: &mut gpui::App) {
        if self.loaded && self.backend.is_some() {
            sync_cached_snapshot(cx, self.capture_snapshot());
            self.configure_agents();
        }
    }

    pub fn load(&mut self, initial_prompt: String, cx: &mut Context<Self>) {
        match request_backend(cx) {
            BackendLoad::Warm(backend, snapshot) => {
                let file_stamps = cached_file_stamps(cx);
                self.hydrate_loaded(backend, *snapshot, initial_prompt, cx);
                self.open_agents(cx);
                if let Some(stamps) = file_stamps {
                    self.revalidate_warm(stamps, cx);
                }
            }
            BackendLoad::Pending(rx) => {
                cx.spawn(async move |this, cx| {
                    let opened = rx.recv().await;
                    let _ = this.update(cx, |state, cx| match opened {
                        Ok(Ok((backend, snapshot))) => {
                            state.hydrate_loaded(backend, snapshot, initial_prompt, cx);
                            state.open_agents(cx);
                        }
                        Ok(Err(error)) => {
                            state.apply_load_error(Some(&error), cx);
                        }
                        Err(_) => {
                            state.apply_load_error(None, cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    pub(super) fn hydrate_loaded(
        &mut self,
        backend: Arc<Backend>,
        snapshot: Snapshot,
        initial_prompt: String,
        cx: &mut Context<Self>,
    ) {
        self.backend = Some(backend);
        self.apply_snapshot(snapshot, cx);
        self.loaded = true;
        self.seed_chain_from_clis(cx);
        self.seed_quick_starters(cx);
        self.sync_process_cache(cx);
        self.refresh_context(initial_prompt, cx);
        self.refresh_live_vars(cx);
        self.agent
            .sync_project(self.project.as_ref().map(|p| p.key.as_str()));
        self.refresh_workspace_mcp(cx);
        self.startup_sync(cx);
        cx.notify();
    }

    pub(super) fn apply_load_error(
        &mut self,
        error: Option<&StorageError>,
        cx: &mut Context<Self>,
    ) {
        self.loaded = true;
        let storage_msg = match error {
            Some(error) => {
                eprintln!("PromptLens: storage open failed: {error}");
                crate::i18n::format_storage_open_error(self.lang, error)
            }
            None => {
                eprintln!("PromptLens: backend warmup cancelled");
                crate::i18n::format_storage_open_cancelled(self.lang)
            }
        };
        let mut parts = vec![storage_msg];
        for warning in crate::app::take_startup_warnings() {
            parts.push(warning.format(self.lang));
        }
        self.notify_user(parts.join(" "), cx);
    }

    /// Reage à entrada em uma aba do Workbench (sondas externas rodam sob demanda, fora da UI).
    pub fn on_tab_entered(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab != Tab::Rules {
            self.cancel_live_structure_eval(cx);
        }
        match tab {
            Tab::History => self.search_history(cx),
            Tab::Settings => self.refresh_autostart_status(cx),
            Tab::Models => self.refresh_provider_probes(cx),
            _ => {}
        }
    }

    /// Revalida o estado de "Iniciar com o Windows" no Registro fora da thread de UI.
    pub fn refresh_autostart_status(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let enabled = cx
                .background_executor()
                .spawn(async move {
                    std::env::current_exe()
                        .ok()
                        .and_then(|exe| is_autostart_enabled(&RegistryRunKey::default(), &exe).ok())
                })
                .await;
            if let Some(on) = enabled {
                let _ = this.update(cx, |state, cx| {
                    if state.prefs.start_with_windows != on {
                        state.prefs.start_with_windows = on;
                        state.sync_process_cache(cx);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Revalida CLIs instaladas, origens das chaves e variáveis de ambiente fora da thread de UI.
    pub fn refresh_provider_probes(&mut self, cx: &mut Context<Self>) {
        let profiles = self.profiles.clone();
        let allow_env = self.settings.allow_env_keys;
        let generation = self.profiles_gen;
        self.run_bg(
            cx,
            move |b| {
                let clis = promptlens_core::cli_runner::detect_installed_clis();
                let key_sources = b.key_sources(&profiles, allow_env);
                let detected_env_vars = detect_present_env_vars();
                (clis, key_sources, detected_env_vars)
            },
            move |state, (clis, key_sources, detected_env_vars), cx| {
                let mut changed = false;
                if state.clis != clis {
                    state.clis = clis;
                    changed = true;
                }
                if state.profiles_gen == generation && state.key_sources != key_sources {
                    state.key_sources = key_sources;
                    changed = true;
                }
                if state.detected_env_vars != detected_env_vars {
                    state.detected_env_vars = detected_env_vars;
                    changed = true;
                }
                if changed {
                    state.sync_process_cache(cx);
                    cx.notify();
                }
            },
        );
    }

    pub(super) fn revalidation_gens(&self) -> RevalidationGens {
        RevalidationGens {
            settings: self.settings_gen,
            prefs: self.prefs_gen,
            projects: self.projects_gen,
            project_filters: self.project_filters_gen,
            profiles: self.profiles_gen,
            synced: self.synced_gen,
            eval_cases: self.eval_cases_gen,
            mcp_config: self.mcp_config_gen,
        }
    }

    /// Revalida em segundo plano o estado de autostart, CLIs instaladas e arquivos JSON alterados
    /// externamente, sem atrasar a primeira pintura da reabertura quente.
    pub(super) fn revalidate_warm(
        &mut self,
        prev_stamps: StorageFileStamps,
        cx: &mut Context<Self>,
    ) {
        let gens = self.revalidation_gens();
        let current_settings = self.settings.clone();
        let current_profiles = self.profiles.clone();
        self.run_bg(
            cx,
            move |b| b.revalidate(&prev_stamps, &current_settings, &current_profiles),
            move |state, delta, cx| {
                let (effects, warnings, new_stamps) = state.apply_revalidation_delta(gens, delta);
                state.sync_process_cache(cx);
                sync_cached_stamps(cx, new_stamps);
                let warnings: Vec<String> = warnings
                    .into_iter()
                    .map(|w| crate::i18n::format_storage_warning(state.lang, w))
                    .collect();
                state.notify_warnings(&warnings, cx);
                if effects.appearance_changed {
                    crate::app::update_tray_labels(state.lang);
                    cx.emit(StateEvent::Appearance);
                }
                if effects.inputs_changed {
                    set_capture_selection(state.prefs.capture_selection);
                    state.sync_expander_prefs();
                    cx.emit(StateEvent::Loaded);
                }
                if effects.clis_changed {
                    state.seed_chain_from_clis(cx);
                }
                if effects.context_filters_changed {
                    state.refresh_context(String::new(), cx);
                }
                if effects.changed {
                    cx.notify();
                }
            },
        );
    }

    pub(super) fn apply_revalidation_delta(
        &mut self,
        gens: RevalidationGens,
        delta: RevalidationDelta,
    ) -> (
        RevalidationEffects,
        Vec<StorageLoadWarning>,
        StorageFileStamps,
    ) {
        let mut effects = RevalidationEffects::default();
        if let Some(settings) = delta.settings
            && self.settings_gen == gens.settings
            && settings != self.settings
        {
            if settings.ui_language != self.settings.ui_language {
                self.lang = Lang::from_tag(&settings.ui_language);
                self.refresh_scope_preview();
                effects.appearance_changed = true;
            }
            self.settings = settings;
            effects.inputs_changed = true;
            effects.changed = true;
        }
        if let Some(prefs) = delta.prefs {
            if self.prefs_gen == gens.prefs && prefs != self.prefs {
                if prefs.theme != self.prefs.theme {
                    self.theme = ThemePref::parse(&prefs.theme);
                    effects.appearance_changed = true;
                }
                self.prefs = prefs;
                effects.inputs_changed = true;
                effects.changed = true;
            }
        } else if let Some(on) = delta.autostart
            && self.prefs_gen == gens.prefs
            && self.prefs.start_with_windows != on
        {
            self.prefs.start_with_windows = on;
            effects.changed = true;
        }
        if let Some(projects) = delta.projects
            && self.projects_gen == gens.projects
            && projects != self.projects
        {
            self.projects = projects;
            effects.changed = true;
        }
        if let Some(project_filters) = delta.project_filters
            && self.project_filters_gen == gens.project_filters
        {
            let filters: HashMap<String, ProjectFilters> = project_filters.into_iter().collect();
            if filters != self.project_filters {
                self.project_filters = filters;
                effects.context_filters_changed = true;
                effects.changed = true;
            }
        }
        if let Some(profiles) = delta.profiles
            && self.profiles_gen == gens.profiles
            && profiles != self.profiles
        {
            self.profiles = profiles;
            effects.changed = true;
        }
        if let Some(key_sources) = delta.key_sources
            && self.profiles_gen == gens.profiles
            && key_sources != self.key_sources
        {
            self.key_sources = key_sources;
            effects.changed = true;
        }
        if let Some(env_vars) = delta.detected_env_vars
            && env_vars != self.detected_env_vars
        {
            self.detected_env_vars = env_vars;
            effects.changed = true;
        }
        if self.synced_gen == gens.synced {
            if let Some(rules) = delta.rules
                && rules != self.rules
            {
                self.rules = rules;
                effects.changed = true;
            }
            if let Some(structures) = delta.structures
                && structures != self.structures
            {
                self.structures = structures;
                effects.changed = true;
            }
            if let Some(quick) = delta.quick
                && quick != self.quick_lib
            {
                self.set_quick_lib(quick);
                effects.changed = true;
            }
        }
        if self.eval_cases_gen == gens.eval_cases
            && let Some(eval_cases) = delta.eval_cases
            && eval_cases != self.eval_cases
        {
            self.eval_cases = eval_cases;
            self.eval_report = None;
            effects.changed = true;
        }
        if let Some(telemetry) = delta.telemetry
            && telemetry != self.telemetry
        {
            self.telemetry = telemetry;
            effects.changed = true;
        }
        if let Some(mcp_config) = delta.mcp_config
            && self.mcp_config_gen == gens.mcp_config
            && mcp_config != self.agent.export_mcp_config_store()
        {
            let disconnect_ids = self.agent.hydrate_mcp_config(mcp_config);
            self.disconnect_mcp_server_ids(disconnect_ids);
            effects.changed = true;
        }
        if delta.clis != self.clis {
            self.clis = delta.clis;
            effects.clis_changed = true;
            effects.changed = true;
        }
        (effects, delta.warnings, delta.file_stamps)
    }

    pub(super) fn apply_snapshot_fields(&mut self, snap: Snapshot) -> Vec<StorageLoadWarning> {
        self.lang = Lang::from_tag(&snap.settings.ui_language);
        self.refresh_scope_preview();
        self.refresh_history_no_project_labels();
        self.theme = ThemePref::parse(&snap.prefs.theme);
        if !self.session_hydrated {
            self.level = level_from_str(&snap.settings.context_level);
            self.quick = match (
                &snap.settings.structure_id,
                snap.settings.active_custom_style(),
                Style::parse(&snap.settings.style),
            ) {
                (Some(id), _, _) if find_structure(id, &snap.structures).is_some() => {
                    QuickSel::Structure(id.clone())
                }
                (_, Some(preset), _) => QuickSel::CustomStyle(preset.id.clone()),
                (_, _, Some(s @ (Style::Bugfix | Style::Refactor | Style::Review))) => {
                    QuickSel::Style(s)
                }
                _ => QuickSel::Auto,
            };
            self.project = snap
                .prefs
                .last_project
                .as_ref()
                .and_then(|path| snap.projects.iter().find(|p| &p.path == path).cloned());
            self.agent
                .sync_project(self.project.as_ref().map(|p| p.key.as_str()));
        }
        self.settings = snap.settings;
        self.prefs = snap.prefs;
        self.projects = snap.projects;
        self.project_filters = snap.project_filters.into_iter().collect();
        self.profiles = snap.profiles;
        self.key_sources = snap.key_sources;
        self.detected_env_vars = snap.detected_env_vars;
        self.clis = snap.clis;
        self.telemetry = snap.telemetry;
        let disconnect_ids = self.agent.hydrate_mcp_config(snap.mcp_config);
        self.disconnect_mcp_server_ids(disconnect_ids);
        self.rules = snap.rules;
        self.structures = snap.structures;
        self.eval_cases = snap.eval_cases;
        self.set_quick_lib(snap.quick);
        self.history_count = snap.history_count;
        self.history_match_count = snap.history_count;
        snap.warnings
    }

    pub(super) fn apply_snapshot(&mut self, snap: Snapshot, cx: &mut Context<Self>) {
        let snap_warnings = self.apply_snapshot_fields(snap);
        self.connect_global_remote_mcp_servers(cx);
        crate::app::update_tray_labels(self.lang);
        set_capture_selection(self.prefs.capture_selection);
        self.sync_expander_prefs();
        crate::app::sync_expander(crate::app::ExpanderSync::ProjectScope {
            project_key: self.project.as_ref().map(|p| p.key.clone()),
        });
        let mut warnings: Vec<String> = crate::app::take_startup_warnings()
            .into_iter()
            .map(|w| w.format(self.lang))
            .collect();
        warnings.extend(
            snap_warnings
                .into_iter()
                .map(|w| crate::i18n::format_storage_warning(self.lang, w)),
        );
        self.notify_warnings(&warnings, cx);
        cx.emit(StateEvent::Appearance);
        cx.emit(StateEvent::Loaded);
    }

    // ------------------------------------------------------------------------------------
    // Tema, idioma e preferências
}
