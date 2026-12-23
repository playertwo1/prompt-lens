use super::*;

impl AppState {
    pub(super) fn apply_select_project_state(&mut self, project: Option<Project>) {
        self.live_vars_gen = self.live_vars_gen.wrapping_add(1);
        self.live_vars = Variables::default();
        self.prefs.last_project = project.as_ref().map(|p| p.path.clone());
        self.project = project;
        self.project_accessible = true;
        self.agent
            .sync_project(self.project.as_ref().map(|p| p.key.as_str()));
        self.omitted_context.clear();
        self.excluded.clear();
        self.project_files.clear();
        self.ignore_files = IgnoreFilesInfo::default();
        self.undo.clear();
    }

    pub fn select_project(
        &mut self,
        project: Option<Project>,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        self.apply_select_project_state(project.clone());
        self.save_prefs(cx);
        if let Some(p) = project {
            self.projects_gen += 1;
            let generation = self.projects_gen;
            let selected_path = p.path.clone();
            let path = PathBuf::from(p.path);
            self.run_bg(
                cx,
                move |b| {
                    let accessible = std::fs::read_dir(&path).is_ok();
                    let touched = b.storage.touch_project(&path).ok();
                    let list = b.storage.projects().map_err(|e| e.to_string());
                    let stamp = FileStamp::read(&b.storage.dir().join("projects.json"));
                    (accessible, touched, list, stamp)
                },
                move |state, (accessible, touched, list, stamp), cx| {
                    state.sync_warm_stamps(cx, |stamps| stamps.projects = stamp);
                    if state.projects_gen != generation {
                        return;
                    }
                    if state
                        .project
                        .as_ref()
                        .is_some_and(|cur| cur.path == selected_path)
                    {
                        state.project_accessible = accessible;
                        if let Some(refreshed) = touched {
                            state.project = Some(refreshed);
                        }
                    }
                    if let Ok(projects) = list {
                        state.projects = projects;
                        state.sync_process_cache(cx);
                    }
                    cx.notify();
                },
            );
        }
        self.refresh_context(prompt, cx);
        self.refresh_live_vars(cx);
        self.refresh_workspace_mcp(cx);
        cx.notify();
    }

    /// Descobre servidores MCP do workspace ativo em segundo plano (sem I/O síncrono na UI).
    pub fn refresh_workspace_mcp(&mut self, cx: &mut Context<Self>) {
        self.mcp_discovery_gen = self.mcp_discovery_gen.wrapping_add(1);
        let generation = self.mcp_discovery_gen;

        let Some(project) = self.project.clone() else {
            self.agent.clear_project_mcp();
            cx.notify();
            return;
        };

        let root = PathBuf::from(&project.path);
        let project_key = if !project.key.is_empty() {
            project.key
        } else {
            normalize_project_key(&root)
        };

        self.run_bg(
            cx,
            move |_b| discover_workspace_mcp_configs(&root, &project_key),
            move |state, discovery, cx| {
                if state.mcp_discovery_gen != generation {
                    return;
                }
                state.agent.apply_workspace_mcp(discovery);
                cx.notify();
            },
        );
    }

    /// Lê um ou mais arquivos JSON `mcpServers` em segundo plano e registra os servidores válidos
    /// no escopo global.
    pub fn import_mcp_json_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        const MAX_MCP_JSON_BYTES: u64 = 512 * 1024;
        if paths.is_empty() {
            return;
        }

        self.run_bg(
            cx,
            move |_b| {
                paths
                    .into_iter()
                    .map(|path| {
                        let label = path.to_string_lossy().to_string();
                        let read = std::fs::metadata(&path)
                            .and_then(|meta| {
                                if meta.len() > MAX_MCP_JSON_BYTES {
                                    Err(std::io::Error::new(
                                        std::io::ErrorKind::InvalidData,
                                        "file exceeds 512 KB limit",
                                    ))
                                } else {
                                    std::fs::read_to_string(&path)
                                }
                            })
                            .map_err(|e| e.to_string());
                        (label, read)
                    })
                    .collect::<Vec<(String, Result<String, String>)>>()
            },
            move |state, results, cx| {
                let mut imported_total = 0usize;
                let mut warning_total = 0usize;
                for (label, content) in results {
                    match content {
                        Ok(raw) => {
                            let report = state.agent.import_global_mcp_json(&raw, &label);
                            imported_total += report.imported.len();
                            warning_total += report.warnings.len();
                        }
                        Err(err) => {
                            warning_total += 1;
                            state.agent.push_mcp_warning(McpImportWarning::new(
                                &label,
                                None,
                                format!("could not read MCP JSON file: {err}"),
                                McpServerScope::Global,
                            ));
                        }
                    }
                }
                if imported_total > 0 {
                    state.save_mcp_config(cx);
                    let count_str = imported_total.to_string();
                    let msg = state
                        .l()
                        .f("ui.agent_mcp_import_toast", &[("count", &count_str)]);
                    state.notify_user(msg, cx);
                } else if warning_total > 0 {
                    let msg = state.l().t("ui.agent_mcp_import_none").to_string();
                    state.notify_user(msg, cx);
                }
                cx.notify();
            },
        );
    }

    /// Persiste servidores MCP globais e overrides de desativação de workspace em `mcp-servers.json`
    /// fora da thread de UI.
    pub(super) fn save_mcp_config(&mut self, cx: &mut Context<Self>) {
        self.mcp_config_gen += 1;
        self.sync_process_cache(cx);
        let store = self.agent.export_mcp_config_store();
        self.run_bg(
            cx,
            move |b| {
                let res = store.save(b.storage.dir()).map_err(SaveError::from);
                let stamp = FileStamp::read(&b.storage.dir().join(McpConfigStore::FILE));
                (res, stamp)
            },
            |state, (result, stamp), cx| {
                state.sync_warm_stamps(cx, |stamps| stamps.mcp_servers = stamp);
                state.report_save(result, cx);
            },
        );
    }

    /// Remove um servidor MCP registrado pelo `server_id`, revoga suas permissões no `McpGate`
    /// e persiste a remoção em `mcp-servers.json` quando for um servidor global.
    pub fn remove_mcp_server(&mut self, server_id: &str, cx: &mut Context<Self>) {
        let was_global = self
            .agent
            .mcp_catalog()
            .get(server_id)
            .is_some_and(|srv| !srv.scope.is_project());
        if self.agent.remove_mcp_server(server_id) {
            if was_global {
                self.save_mcp_config(cx);
            }
            cx.notify();
        }
    }

    /// Alterna o estado desativado de um servidor MCP de workspace (`McpServerScope::Project`),
    /// revoga permissões no `McpGate` ao desativar e persiste o override por projeto.
    pub fn toggle_workspace_mcp_server(&mut self, server_id: &str, cx: &mut Context<Self>) {
        if self.agent.toggle_workspace_mcp_server(server_id).is_some() {
            self.save_mcp_config(cx);
            cx.notify();
        }
    }

    /// Dispensa os avisos de importação/descoberta MCP exibidos na aba Tools.
    pub fn clear_mcp_warnings(&mut self, cx: &mut Context<Self>) {
        if !self.agent.mcp_warnings().is_empty() {
            self.agent.clear_mcp_warnings();
            cx.notify();
        }
    }

    pub fn add_project(&mut self, path: PathBuf, prompt: String, cx: &mut Context<Self>) {
        self.run_bg(
            cx,
            move |b| b.storage.touch_project(&path),
            move |state, result, cx| match result {
                Ok(project) => {
                    if !state.projects.iter().any(|p| p.key == project.key) {
                        state.projects.push(project.clone());
                        state.sync_process_cache(cx);
                    }
                    state.select_project(Some(project), prompt, cx);
                }
                Err(error) => state.report_save(Err(error.into()), cx),
            },
        );
    }

    pub fn toggle_pin(&mut self, project: &Project, cx: &mut Context<Self>) {
        let path = PathBuf::from(&project.path);
        let pinned = !project.pinned;
        if let Some(p) = self.projects.iter_mut().find(|p| p.key == project.key) {
            p.pinned = pinned;
        }
        self.sync_process_cache(cx);
        self.projects_gen += 1;
        let generation = self.projects_gen;
        self.run_bg(
            cx,
            move |b| {
                let res = b
                    .storage
                    .set_project_pinned(&path, pinned)
                    .and_then(|()| b.storage.projects());
                let stamp = FileStamp::read(&b.storage.dir().join("projects.json"));
                (res, stamp)
            },
            move |state, (result, stamp), cx| {
                state.sync_warm_stamps(cx, |stamps| stamps.projects = stamp);
                match result {
                    Ok(projects) if state.projects_gen == generation => {
                        state.projects = projects;
                        state.sync_process_cache(cx);
                    }
                    Ok(_) => {}
                    Err(error) => state.report_save(Err(error.into()), cx),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    pub fn set_level(&mut self, level: Level, prompt: String, cx: &mut Context<Self>) {
        self.level = level;
        if level == Level::Off {
            self.omitted_context.clear();
        }
        self.settings.context_level = level.as_str().to_string();
        self.save_settings(cx);
        self.refresh_context(prompt, cx);
        cx.notify();
    }

    pub fn set_quick(&mut self, quick: QuickSel, cx: &mut Context<Self>) {
        self.quick = quick;
        match &self.quick {
            QuickSel::Auto => {
                self.settings.style = Style::Balanced.as_str().into();
                self.settings.structure_id = None;
            }
            QuickSel::Style(s) => {
                self.settings.style = s.as_str().into();
                self.settings.structure_id = None;
            }
            QuickSel::CustomStyle(id) => {
                self.settings.style = custom_style_tag(id);
                self.settings.structure_id = None;
            }
            QuickSel::Structure(id) => self.settings.structure_id = Some(id.clone()),
        }
        self.save_settings(cx);
        cx.notify();
    }

    pub fn set_style(&mut self, style: Style, cx: &mut Context<Self>) {
        self.set_quick(
            if style == Style::Balanced {
                QuickSel::Auto
            } else {
                QuickSel::Style(style)
            },
            cx,
        );
    }

    pub fn set_custom_style(&mut self, id: String, cx: &mut Context<Self>) {
        self.set_quick(QuickSel::CustomStyle(id), cx);
    }

    pub fn upsert_custom_style(&mut self, style: CustomStyle, cx: &mut Context<Self>) {
        if let Some(existing) = self
            .settings
            .custom_styles
            .iter_mut()
            .find(|s| s.id == style.id)
        {
            *existing = style;
        } else {
            self.settings.custom_styles.push(style);
        }
        self.save_settings(cx);
        cx.notify();
    }

    pub fn delete_custom_style(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = self.settings.custom_styles.len();
        self.settings.custom_styles.retain(|s| s.id != id);
        if self.settings.custom_styles.len() == before {
            return;
        }
        let tag = custom_style_tag(id);
        if self.settings.style == tag {
            self.settings.style = Style::Balanced.as_str().into();
        }
        if matches!(&self.quick, QuickSel::CustomStyle(active) if active == id) {
            self.quick = QuickSel::Auto;
        }
        self.save_settings(cx);
        cx.notify();
    }

    pub fn active_custom_style(&self) -> Option<&CustomStyle> {
        match &self.quick {
            QuickSel::CustomStyle(id) => self.settings.find_custom_style(id),
            QuickSel::Auto => self.settings.active_custom_style(),
            QuickSel::Style(_) | QuickSel::Structure(_) => None,
        }
    }

    pub fn resolve_active_style_and_custom(&self) -> (Style, String) {
        match &self.quick {
            QuickSel::Style(s) => (*s, self.settings.custom_instructions.clone()),
            QuickSel::CustomStyle(id) => {
                let (style, custom) = self.settings.resolve_style(&custom_style_tag(id));
                (style, custom.to_string())
            }
            QuickSel::Auto | QuickSel::Structure(_) => {
                let (style, custom) = self.settings.resolve_active_style();
                (style, custom.to_string())
            }
        }
    }

    pub fn set_output_language(&mut self, code: &str, cx: &mut Context<Self>) {
        self.settings.output_language = code.to_string();
        self.save_settings(cx);
        cx.notify();
    }

    /// Lista de perfis habilitados (ou CLIs detectadas), com o perfil ativo selecionado em 1º lugar.
    pub(super) fn ordered_enabled_profiles(&self) -> Vec<Profile> {
        let mut source: Vec<Profile> = if self.profiles.is_empty() {
            crate::backend::profiles_from_clis(&self.clis)
        } else {
            self.profiles
                .iter()
                .filter(|p| p.enabled)
                .cloned()
                .collect()
        };
        if let Some(active_id) = self.active_profile_id() {
            if let Some(pos) = source.iter().position(|p| p.id == active_id) {
                if pos > 0 {
                    let chosen = source.remove(pos);
                    source.insert(0, chosen);
                }
            } else if let Some(chosen) = self.profiles.iter().find(|p| p.id == active_id).cloned() {
                source.insert(0, chosen);
            }
        }
        source
    }

    /// Rótulos da cadeia de modelos (a salva, ou as CLIs detectadas enquanto nada foi salvo).
    pub fn chain_labels(&self) -> Vec<String> {
        self.ordered_enabled_profiles()
            .into_iter()
            .map(|p| p.label)
            .collect()
    }

    // ------------------------------------------------------------------------------------
    // Contexto (preview com checkboxes)
}
