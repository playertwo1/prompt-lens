use super::*;

impl AppState {
    pub fn find_quick(&self, id: &str) -> Option<QuickPrompt> {
        self.quick_lib.prompts.iter().find(|p| p.id == id).cloned()
    }

    /// Os 8 slots fixos do projeto atual (posicionais: um slot vazio nunca desloca os outros).
    pub fn quick_slots(&self) -> [Option<QuickPrompt>; SLOT_COUNT] {
        let key = self.project_key();
        resolve_slots(&self.quick_lib.prompts, key.as_deref()).map(|p| p.cloned())
    }

    /// Escopo para um item novo: o projeto atual (se `project_only` e houver um) ou global.
    pub fn quick_scope(&self, project_only: bool) -> promptlens_core::quick::QuickScope {
        match (project_only, self.project_key()) {
            (true, Some(key)) => promptlens_core::quick::QuickScope::project(&key),
            _ => promptlens_core::quick::QuickScope::Global,
        }
    }

    /// Variáveis vivas para disparar um Quick Prompt: lê `branch`/`workspace` de `live_vars` em
    /// memória (zero I/O de disco ou git na thread de UI) e o clipboard só se o texto o mencionar
    /// (inclusive através de snippets aninhados).
    pub fn quick_vars(&self, text: &str, cx: &gpui::App) -> Variables {
        let lookup = |target: &str| lookup_snippet_in_prompts(&self.quick_lib.prompts, target);
        let clipboard = if mentions_clipboard_with_snippets(text, &lookup) {
            cx.read_from_clipboard().and_then(|item| item.text())
        } else {
            None
        };
        self.quick_vars_with_clipboard(clipboard)
    }

    /// Snapshot local das variáveis vivas para pré-visualização do formulário, sem ler o clipboard.
    pub fn quick_preview_vars(&self) -> Variables {
        self.quick_vars_with_clipboard(None)
    }

    pub(super) fn quick_vars_with_clipboard(&self, clipboard: Option<String>) -> Variables {
        let mut vars = self.live_vars.clone().with_now();
        if vars.workspace.is_none() {
            vars.workspace = self.project.as_ref().map(|p| p.name.clone());
        }
        vars.clipboard = clipboard;
        vars.selection = self.captured_selection.clone();
        vars
    }

    /// Cria ou atualiza um snippet. Pedir um slot ocupado (no mesmo escopo) desafixa o ocupante.
    pub fn save_quick_prompt(&mut self, mut prompt: QuickPrompt, cx: &mut Context<Self>) {
        let now = now_ms();
        if prompt.id.is_empty() {
            prompt.id = new_id();
        }
        prompt.updated_at = now;
        let saved_prompt = prompt.clone();
        let (id, slot) = (prompt.id.clone(), prompt.pin_slot);
        let mut lib = self.quick_lib.clone();
        match lib.prompts.iter_mut().find(|p| p.id == prompt.id) {
            Some(existing) => *existing = apply_quick_prompt_update(existing, prompt),
            None => lib.prompts.push(prompt),
        }
        assign_slot(&mut lib.prompts, &id, slot, now);
        self.resolve_quick_import_warnings_for_saved(&saved_prompt);
        self.persist_quick(lib, cx);
    }

    /// Restaura uma revisão anterior de um Quick Prompt de forma não destrutiva (anexando o
    /// estado atual ao histórico antes de aplicar a revisão selecionada).
    pub fn restore_quick_prompt_revision(
        &mut self,
        id: &str,
        revision_index: usize,
        cx: &mut Context<Self>,
    ) -> Option<QuickPrompt> {
        let now = now_ms();
        let mut lib = self.quick_lib.clone();
        let existing = lib.prompts.iter_mut().find(|p| p.id == id)?;
        let restored = restore_quick_revision(existing, revision_index, now)?;
        *existing = restored.clone();
        self.resolve_quick_import_warnings_for_saved(&restored);
        self.persist_quick(lib, cx);
        self.find_quick(id).or(Some(restored))
    }

    pub fn delete_quick_prompt(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut lib = self.quick_lib.clone();
        lib.prompts.retain(|p| p.id != id);
        self.remove_quick_import_warnings_for_deleted(id);
        self.persist_quick(lib, cx);
    }

    pub fn clear_quick_import_warnings(&mut self) -> bool {
        self.quick_import_warnings.take().is_some()
    }

    pub fn toggle_quick_import_warnings_expanded(&mut self) -> bool {
        if let Some(summary) = self.quick_import_warnings.as_mut() {
            summary.expanded = !summary.expanded;
            return true;
        }
        false
    }

    pub(crate) fn resolve_quick_import_warnings_for_saved(&mut self, prompt: &QuickPrompt) {
        let Some(summary) = self.quick_import_warnings.as_mut() else {
            return;
        };
        let fallback_title = if prompt.title.trim().is_empty() {
            prompt
                .text
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .chars()
                .take(40)
                .collect::<String>()
        } else {
            prompt.title.clone()
        };
        summary.warnings.retain_mut(|warning| {
            if warning.snippet_id != prompt.id {
                return true;
            }
            warning.snippet_title = fallback_title.clone();
            match &mut warning.kind {
                QuickImportWarningKind::InvalidTrigger { .. }
                | QuickImportWarningKind::InvalidRegexTrigger { .. }
                | QuickImportWarningKind::DuplicateTriggerInFile { .. }
                | QuickImportWarningKind::CollidingTriggerInLibrary { .. } => false,
                QuickImportWarningKind::UnsupportedPlaceholders { tokens } => {
                    tokens.retain(|token| prompt.text.contains(token.as_str()));
                    !tokens.is_empty()
                }
            }
        });
        if summary.warnings.is_empty() {
            self.quick_import_warnings = None;
        }
    }

    pub(crate) fn remove_quick_import_warnings_for_deleted(&mut self, id: &str) {
        let Some(summary) = self.quick_import_warnings.as_mut() else {
            return;
        };
        summary.warnings.retain(|warning| warning.snippet_id != id);
        if summary.warnings.is_empty() {
            self.quick_import_warnings = None;
        }
    }

    pub(crate) fn apply_quick_import_warnings(
        &mut self,
        existing_ids: &std::collections::HashSet<String>,
        report: &QuickImportReport,
        merge: &QuickMergeReport,
    ) {
        if merge.added == 0 {
            return;
        }
        let mut warnings: Vec<QuickImportWarning> = report
            .warnings
            .iter()
            .filter(|w| !existing_ids.contains(&w.snippet_id))
            .cloned()
            .collect();
        warnings.extend(merge.warnings.iter().cloned());
        if warnings.is_empty() {
            self.quick_import_warnings = None;
        } else {
            self.quick_import_warnings = Some(QuickImportWarningSummary {
                imported_count: merge.added,
                warnings,
                expanded: true,
            });
        }
    }

    pub fn save_quick_folder(
        &mut self,
        mut folder: QuickFolder,
        cx: &mut Context<Self>,
    ) -> Result<(), Vec<String>> {
        if folder.id.is_empty() {
            folder.id = new_id();
        }
        let conflicts =
            promptlens_core::quick::folder_save_trigger_conflicts(&self.quick_lib, &folder);
        if !conflicts.is_empty() {
            return Err(conflicts);
        }
        folder.updated_at = now_ms();
        let mut lib = self.quick_lib.clone();
        match lib.folders.iter_mut().find(|f| f.id == folder.id) {
            Some(existing) => *existing = folder,
            None => lib.folders.push(folder),
        }
        self.persist_quick(lib, cx);
        Ok(())
    }

    /// Exclui a pasta; os snippets dela vão para a raiz (nunca são apagados junto).
    pub fn delete_quick_folder(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), Vec<String>> {
        let conflicts =
            promptlens_core::quick::folder_delete_trigger_conflicts(&self.quick_lib, id);
        if !conflicts.is_empty() {
            return Err(conflicts);
        }
        let now = now_ms();
        let mut lib = self.quick_lib.clone();
        lib.folders.retain(|f| f.id != id);
        for p in lib
            .prompts
            .iter_mut()
            .filter(|p| p.folder_id.as_deref() == Some(id))
        {
            p.folder_id = None;
            p.updated_at = now;
        }
        self.persist_quick(lib, cx);
        Ok(())
    }

    pub fn toggle_quick_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(folder) = self.quick_lib.folders.iter_mut().find(|f| f.id == id) else {
            return;
        };
        folder.collapsed = !folder.collapsed;
        let lib = self.quick_lib.clone();
        self.run_bg(
            cx,
            move |b| b.storage.save_quick(lib).map_err(SaveError::from),
            |state, result, cx| state.report_save(result, cx),
        );
        cx.notify();
    }

    /// Reordena uma pasta (`delta` = -1 sobe, +1 desce) entre as pastas.
    pub fn move_quick_folder(&mut self, id: &str, delta: isize, cx: &mut Context<Self>) {
        let mut lib = self.quick_lib.clone();
        let Some(from) = lib.folders.iter().position(|f| f.id == id) else {
            return;
        };
        let to = from.saturating_add_signed(delta).min(lib.folders.len() - 1);
        if to != from {
            let folder = lib.folders.remove(from);
            lib.folders.insert(to, folder);
            self.persist_quick(lib, cx);
        }
    }

    pub(super) fn persist_quick(&mut self, lib: QuickLibrary, cx: &mut Context<Self>) {
        let lib = sanitize_library(lib);
        let emptied = lib.prompts.is_empty();
        if emptied != self.prefs.quick_user_emptied {
            self.prefs.quick_user_emptied = emptied;
            self.save_prefs(cx);
        }
        self.set_quick_lib(lib.clone());
        self.persist_and_sync(SyncDomain::Quick, cx, move |b| b.storage.save_quick(lib));
    }

    /// Semeia o pacote inicial de Quick Prompts no primeiro uso e aplica migrações aditivas de
    /// novas versões do pacote inicial para usuários existentes, respeitando exclusão total.
    pub(super) fn seed_quick_starters(&mut self, cx: &mut Context<Self>) {
        let has_quick = !self.quick_lib.prompts.is_empty() || !self.quick_lib.folders.is_empty();
        let plan = seed_plan(
            has_quick,
            true,
            self.prefs.quick_auto_seeded,
            self.prefs.quick_user_emptied,
        );
        match plan {
            SeedPlan::Skip => {}
            SeedPlan::MarkSeeded => {
                self.prefs.quick_auto_seeded = true;
                self.save_prefs(cx);
            }
            SeedPlan::Seed => {
                let lib = starter_pack(self.lang, now_ms());
                self.prefs.quick_auto_seeded = true;
                self.prefs.quick_user_emptied = false;
                self.prefs.quick_starter_pack_version = STARTER_PACK_VERSION;
                self.save_prefs(cx);
                self.persist_quick(lib, cx);
                return;
            }
        }
        if !self.prefs.quick_user_emptied
            && self.prefs.quick_starter_pack_version < STARTER_PACK_VERSION
        {
            self.prefs.quick_starter_pack_version = STARTER_PACK_VERSION;
            self.save_prefs(cx);
            if has_quick {
                let delta = context_quality_starter_pack(self.lang, now_ms());
                let (merged, added) = merge_imported_library(self.quick_lib.clone(), delta);
                if added > 0 {
                    self.persist_quick(merged, cx);
                }
            }
        }
    }

    /// Restaura o pacote inicial de Quick Prompts sem duplicar IDs nem sobrescrever itens existentes.
    pub fn restore_starter_quick_prompts(&mut self, cx: &mut Context<Self>) {
        let lib = merge_starter_pack(self.quick_lib.clone(), self.lang, now_ms());
        self.prefs.quick_auto_seeded = true;
        self.prefs.quick_user_emptied = false;
        self.prefs.quick_starter_pack_version = STARTER_PACK_VERSION;
        self.save_prefs(cx);
        self.persist_quick(lib, cx);
        let text = tx(self.lang, "ui.quick_restored").to_string();
        self.notify_user(text, cx);
    }

    /// Importa snippets de um arquivo JSON (Sync/QuickLibrary/Raycast) ou YAML (Espanso) em segundo plano.
    pub fn import_quick_snippets(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        let now = now_ms();
        self.run_bg(
            cx,
            move |_| {
                let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                let hint = path.file_name().and_then(|n| n.to_str());
                parse_imported_snippets_with_report(&raw, hint, now)
            },
            move |state, result, cx| match result {
                Ok(report) => {
                    let existing_ids: std::collections::HashSet<String> = state
                        .quick_lib
                        .prompts
                        .iter()
                        .map(|p| p.id.clone())
                        .collect();
                    let merge = merge_imported_library_with_report(
                        state.quick_lib.clone(),
                        report.library.clone(),
                    );
                    if merge.added == 0 {
                        let text = tx(lang, "ui.quick_import_empty").to_string();
                        state.notify_user(text, cx);
                    } else {
                        state.prefs.quick_auto_seeded = true;
                        state.apply_quick_import_warnings(&existing_ids, &report, &merge);
                        state.persist_quick(merge.library, cx);
                        let count = merge.added.to_string();
                        let dropped_triggers = report.dropped_triggers + merge.dropped_triggers;
                        let unsupported_placeholders = report.unsupported_placeholders;
                        let text = if dropped_triggers > 0 || unsupported_placeholders > 0 {
                            let triggers = dropped_triggers.to_string();
                            let placeholders = unsupported_placeholders.to_string();
                            trx(
                                lang,
                                "ui.quick_imported_with_warnings",
                                &[
                                    ("count", &count),
                                    ("triggers", &triggers),
                                    ("placeholders", &placeholders),
                                ],
                            )
                        } else {
                            trx(lang, "ui.quick_imported", &[("count", &count)])
                        };
                        state.notify_user(text, cx);
                    }
                }
                Err(error) => {
                    let text = trx(lang, "ui.quick_import_error", &[("error", &error)]);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    /// Exporta Quick Prompts para JSON (`QuickLibrary`) ou YAML (Espanso) em segundo plano.
    pub fn export_quick_snippets(
        &mut self,
        path: PathBuf,
        format: QuickExportFormat,
        cx: &mut Context<Self>,
    ) {
        let lang = self.lang;
        let lib = self.quick_lib.clone();
        let file_label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(match format {
                QuickExportFormat::Json => "promptlens-snippets.json",
                QuickExportFormat::Yaml => "promptlens-snippets.yaml",
            })
            .to_string();
        self.run_bg(
            cx,
            move |_| {
                let res = match format {
                    QuickExportFormat::Json => export_quick_library_json(&lib),
                    QuickExportFormat::Yaml => export_espanso_yaml(&lib),
                };
                if res.exported > 0 {
                    write_text_atomic(&path, &res.content, Some(SecretGuardTarget::SyncFile))
                        .map_err(|e| e.to_string())?;
                }
                Ok::<_, String>(res)
            },
            move |state, result, cx| match result {
                Ok(res) if res.exported == 0 && res.skipped_secrets > 0 => {
                    let skipped = res.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.quick_export_all_secrets",
                        &[("skipped", &skipped)],
                    );
                    state.notify_user(text, cx);
                }
                Ok(res) if res.exported == 0 => {
                    let text = tx(lang, "ui.quick_export_empty").to_string();
                    state.notify_user(text, cx);
                }
                Ok(res) if res.skipped_secrets > 0 => {
                    let count = res.exported.to_string();
                    let skipped = res.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.quick_exported_skipped",
                        &[
                            ("count", &count),
                            ("file", &file_label),
                            ("skipped", &skipped),
                        ],
                    );
                    state.notify_user(text, cx);
                }
                Ok(res) => {
                    let count = res.exported.to_string();
                    let text = trx(
                        lang,
                        "ui.quick_exported",
                        &[("count", &count), ("file", &file_label)],
                    );
                    state.notify_user(text, cx);
                }
                Err(error) => {
                    let text = trx(lang, "ui.quick_export_error", &[("error", &error)]);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    // ------------------------------------------------------------------------------------
    // Modelos e fallback
}
