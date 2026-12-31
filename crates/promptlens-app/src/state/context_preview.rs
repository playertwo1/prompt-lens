use super::*;

impl AppState {
    pub fn active_project_filters(&self) -> ProjectFilters {
        self.project_key()
            .and_then(|k| self.project_filters.get(&k))
            .cloned()
            .unwrap_or_default()
    }

    pub fn effective_exclude_patterns(&self) -> Vec<String> {
        let filters = self.active_project_filters();
        let mut out = Vec::new();
        if filters.use_default_excludes {
            for pat in DEFAULT_EXCLUDES.lines() {
                let s = pat.to_string();
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        for pat in filters.exclude_patterns {
            if !out.contains(&pat) {
                out.push(pat);
            }
        }
        out
    }

    pub(super) fn save_active_project_filters(
        &mut self,
        filters: ProjectFilters,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.project_key() else {
            return;
        };
        let clean = sanitize_project_filters(filters);
        if clean.is_default() {
            self.project_filters.remove(&key);
        } else {
            self.project_filters.insert(key.clone(), clean.clone());
        }
        self.persist_and_sync(SyncDomain::ProjectFilters, cx, move |b| {
            b.storage.save_project_filters_by_key(&key, clean)
        });
        self.reset_project_files_scan();
        self.refresh_context(prompt, cx);
    }

    pub fn pin_context_pattern(&mut self, pattern: String, prompt: String, cx: &mut Context<Self>) {
        let trimmed = pattern.trim().replace('\\', "/");
        let trimmed = trimmed.trim_start_matches("./").trim_start_matches('/');
        if trimmed.is_empty() || self.project.is_none() {
            return;
        }
        if trimmed.contains("..")
            || promptlens_core::context::files::is_sensitive(trimmed)
            || promptlens_core::context::files::is_agent_config(trimmed)
            || promptlens_core::context::files::is_personal_notes(trimmed)
            || promptlens_core::context::files::is_binary_path(trimmed)
        {
            let msg = self.l().t("ui.pin_file_blocked").to_string();
            self.notify_user(msg, cx);
            return;
        }
        let mut filters = self.active_project_filters();
        if !filters.always_include.iter().any(|p| p == trimmed) {
            filters.always_include.push(trimmed.to_string());
            self.save_active_project_filters(filters, prompt, cx);
        }
    }

    pub fn unpin_context_item(
        &mut self,
        path_or_pattern: &str,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        if self.project.is_none() {
            return;
        }
        let mut filters = self.active_project_filters();
        let before = filters.always_include.len();
        filters.always_include.retain(|p| p != path_or_pattern);
        if filters.always_include.len() == before {
            // Se o item veio de um glob, remove os globs que casam com esse caminho.
            filters.always_include.retain(|pat| {
                !promptlens_core::context::instructions::matches_extra_pattern(pat, path_or_pattern)
            });
        }
        if filters.always_include.len() != before {
            self.excluded.remove(&format!("extra:{path_or_pattern}"));
            self.save_active_project_filters(filters, prompt, cx);
        }
    }

    pub fn add_exclude_pattern(&mut self, pattern: String, prompt: String, cx: &mut Context<Self>) {
        let trimmed = pattern.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || self.project.is_none() {
            return;
        }
        let mut filters = self.active_project_filters();
        if filters.use_default_excludes && DEFAULT_EXCLUDES.lines().any(|d| d == trimmed) {
            return;
        }
        if !filters.exclude_patterns.iter().any(|p| p == trimmed) {
            filters.exclude_patterns.push(trimmed.to_string());
            self.save_active_project_filters(filters, prompt, cx);
        }
    }

    pub fn remove_exclude_pattern(
        &mut self,
        pattern: &str,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        if self.project.is_none() {
            return;
        }
        let mut filters = self.active_project_filters();
        if filters.use_default_excludes && DEFAULT_EXCLUDES.lines().any(|d| d == pattern) {
            let mut next: Vec<String> = DEFAULT_EXCLUDES
                .lines()
                .filter(|d| *d != pattern)
                .map(str::to_string)
                .collect();
            for custom in filters.exclude_patterns {
                if custom != pattern && !next.contains(&custom) {
                    next.push(custom);
                }
            }
            filters.use_default_excludes = false;
            filters.exclude_patterns = next;
            self.save_active_project_filters(filters, prompt, cx);
            return;
        }
        let before = filters.exclude_patterns.len();
        filters.exclude_patterns.retain(|p| p != pattern);
        if filters.exclude_patterns.len() != before {
            self.save_active_project_filters(filters, prompt, cx);
        }
    }

    pub fn restore_default_excludes(&mut self, prompt: String, cx: &mut Context<Self>) {
        if self.project.is_none() {
            return;
        }
        let mut filters = self.active_project_filters();
        if !filters.use_default_excludes || !filters.exclude_patterns.is_empty() {
            filters.use_default_excludes = true;
            filters.exclude_patterns.clear();
            self.save_active_project_filters(filters, prompt, cx);
        }
    }

    /// Anexa uma menção `@` efêmera apenas ao prompt atual (nunca modifica `ProjectFilters.always_include`).
    pub fn add_ephemeral_mention(
        &mut self,
        mention: EphemeralMention,
        prompt: String,
        cx: &mut Context<Self>,
    ) -> bool {
        let normalized = match mention {
            EphemeralMention::File(raw) => {
                if self.project.is_none() {
                    return false;
                }
                let cleaned = raw.trim().replace('\\', "/");
                let cleaned = cleaned.trim_start_matches("./").trim_start_matches('/');
                if cleaned.is_empty()
                    || cleaned.contains("..")
                    || promptlens_core::context::files::is_sensitive(cleaned)
                    || promptlens_core::context::files::is_agent_config(cleaned)
                    || promptlens_core::context::files::is_personal_notes(cleaned)
                    || promptlens_core::context::files::is_binary_path(cleaned)
                {
                    let msg = self.l().t("ui.pin_file_blocked").to_string();
                    self.notify_user(msg, cx);
                    return false;
                }
                EphemeralMention::File(cleaned.to_owned())
            }
            EphemeralMention::Folder(raw) => {
                if self.project.is_none() {
                    return false;
                }
                let cleaned = raw.trim().replace('\\', "/");
                let cleaned = cleaned
                    .trim_start_matches("./")
                    .trim_start_matches('/')
                    .trim_end_matches('/');
                if cleaned.is_empty()
                    || cleaned.contains("..")
                    || promptlens_core::context::files::is_sensitive(cleaned)
                    || promptlens_core::context::files::is_agent_config(cleaned)
                    || promptlens_core::context::files::is_personal_notes(cleaned)
                {
                    let msg = self.l().t("ui.pin_file_blocked").to_string();
                    self.notify_user(msg, cx);
                    return false;
                }
                EphemeralMention::Folder(cleaned.to_owned())
            }
            EphemeralMention::GitDiff => {
                if self.project.is_none() {
                    return false;
                }
                EphemeralMention::GitDiff
            }
            EphemeralMention::Url(raw) => {
                let parsed = match promptlens_core::context::validate_url(&raw) {
                    Ok(url) => url,
                    Err(_) => {
                        let msg = self.l().t("ui.mention_url_invalid").to_string();
                        self.notify_user(msg, cx);
                        return false;
                    }
                };
                if promptlens_core::context::is_blocked_host(&parsed) {
                    let msg = self.l().t("ui.mention_url_blocked").to_string();
                    self.notify_user(msg, cx);
                    return false;
                }
                EphemeralMention::Url(parsed.into())
            }
        };
        let url_to_fetch = match &normalized {
            EphemeralMention::Url(url) => Some(url.clone()),
            _ => None,
        };
        let added = if !self.ephemeral_mentions.contains(&normalized) {
            self.ephemeral_mentions.push(normalized);
            true
        } else {
            false
        };
        if let Some(url) = url_to_fetch {
            let needs_fetch = added
                || matches!(
                    self.url_mention_states.get(&url),
                    None | Some(UrlMentionStatus::Failed(_))
                );
            if needs_fetch {
                self.start_url_mention_fetch(url, false, cx);
            }
        }
        if added {
            self.refresh_context(prompt, cx);
            cx.notify();
        }
        true
    }

    /// Reexecuta a busca em segundo plano de uma menção `@url` após falha.
    pub fn retry_url_mention(&mut self, url: String, prompt: String, cx: &mut Context<Self>) {
        if !self
            .ephemeral_mentions
            .iter()
            .any(|m| matches!(m, EphemeralMention::Url(u) if u == &url))
        {
            return;
        }
        self.last_context_prompt = prompt;
        if let Some(backend) = &self.backend {
            backend.engine.invalidate_cached_url(&url);
        }
        self.start_url_mention_fetch(url, true, cx);
        cx.notify();
    }

    fn start_url_mention_fetch(
        &mut self,
        url: String,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.backend.clone() else {
            self.url_mention_states
                .insert(url, UrlMentionStatus::Loading);
            return;
        };
        if !force_refresh && backend.engine.get_cached_url(&url).is_some() {
            self.url_mention_states.insert(url, UrlMentionStatus::Ready);
            return;
        }
        if let Some(prev) = self.url_mention_cancels.remove(&url) {
            prev.cancel();
        }
        let cancel = CancellationToken::new();
        self.url_mention_cancels.insert(url.clone(), cancel.clone());
        self.url_mention_states
            .insert(url.clone(), UrlMentionStatus::Loading);

        let fetch_url = url.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let client = backend.http_client().map_err(|e| {
                        promptlens_core::context::UrlFetchError::Network(e.to_string())
                    })?;
                    promptlens_core::runtime::shared().block_on(
                        promptlens_core::context::fetch_url_markdown(&client, &fetch_url, &cancel),
                    )
                })
                .await;

            let _ = this.update(cx, |state, cx| {
                let still_attached = state
                    .ephemeral_mentions
                    .iter()
                    .any(|m| matches!(m, EphemeralMention::Url(u) if u == &url));
                if !still_attached {
                    state.url_mention_cancels.remove(&url);
                    state.url_mention_states.remove(&url);
                    return;
                }
                state.url_mention_cancels.remove(&url);
                match outcome {
                    Ok(fetched) => {
                        if let Some(backend) = &state.backend {
                            backend.engine.insert_cached_url(
                                url.clone(),
                                promptlens_core::context::CachedUrlContent {
                                    url: fetched.url,
                                    title: fetched.title,
                                    markdown: fetched.markdown,
                                    fetched_at: std::time::Instant::now(),
                                },
                            );
                        }
                        state
                            .url_mention_states
                            .insert(url, UrlMentionStatus::Ready);
                        let prompt = state.last_context_prompt.clone();
                        state.refresh_context(prompt, cx);
                    }
                    Err(promptlens_core::context::UrlFetchError::Cancelled) => {}
                    Err(err) => {
                        let msg = state.format_url_fetch_error(&err);
                        state
                            .url_mention_states
                            .insert(url, UrlMentionStatus::Failed(msg));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn format_url_fetch_error(
        &self,
        err: &promptlens_core::context::UrlFetchError,
    ) -> String {
        use promptlens_core::context::UrlFetchError;
        let l = self.l();
        match err {
            UrlFetchError::InvalidUrl | UrlFetchError::UnsupportedScheme(_) => {
                l.t("ui.mention_url_invalid").to_string()
            }
            UrlFetchError::BlockedAddress => l.t("ui.mention_url_blocked").to_string(),
            UrlFetchError::Timeout => l.t("ui.mention_url_err_timeout").to_string(),
            UrlFetchError::TooManyRedirects | UrlFetchError::InvalidRedirect => {
                l.t("ui.mention_url_err_redirects").to_string()
            }
            UrlFetchError::UnsupportedContentType(_) => {
                l.t("ui.mention_url_err_content_type").to_string()
            }
            UrlFetchError::HttpStatus(code) => {
                let code_s = code.to_string();
                l.f("ui.mention_url_err_http", &[("code", &code_s)])
            }
            UrlFetchError::Cancelled | UrlFetchError::Network(_) => {
                l.t("ui.mention_url_err_network").to_string()
            }
        }
    }

    /// Remove todas as menções `@` efêmeras e cancela buscas de `@url` em andamento.
    pub fn clear_ephemeral_mentions(&mut self) {
        self.ephemeral_mentions.clear();
        self.url_mention_states.clear();
        for (_, cancel) in self.url_mention_cancels.drain() {
            cancel.cancel();
        }
    }

    /// Remove uma menção `@` efêmera pelo índice e atualiza o preview de contexto.
    pub fn remove_ephemeral_mention(
        &mut self,
        index: usize,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        if index < self.ephemeral_mentions.len() {
            let removed = self.ephemeral_mentions.remove(index);
            if let EphemeralMention::Url(url) = removed {
                if let Some(cancel) = self.url_mention_cancels.remove(&url) {
                    cancel.cancel();
                }
                self.url_mention_states.remove(&url);
            }
            self.refresh_context(prompt, cx);
            cx.notify();
        }
    }

    pub(crate) fn set_project_files(&mut self, files: Vec<String>) {
        self.project_files = files;
        let next_version = self.project_mention_index.version.wrapping_add(1);
        self.project_mention_index =
            ProjectMentionIndex::from_files(&self.project_files, next_version);
        self.project_files_status = ProjectFilesLoadStatus::Loaded;
    }

    pub(crate) fn reset_project_files_scan(&mut self) {
        if let Some(prev) = self.project_files_cancel.take() {
            prev.cancel();
        }
        self.project_files_gen = self.project_files_gen.wrapping_add(1);
        self.project_files.clear();
        self.project_files_status = ProjectFilesLoadStatus::Idle;
        let next_version = self.project_mention_index.version.wrapping_add(1);
        self.project_mention_index = ProjectMentionIndex {
            version: next_version,
            folders: Vec::new(),
            files: Vec::new(),
        };
    }

    pub(crate) fn begin_project_files_scan(&mut self) -> Option<ProjectFilesScanRequest> {
        if self.project_files_status != ProjectFilesLoadStatus::Idle {
            return None;
        }
        let root = self.project_path()?;
        if let Some(prev) = self.project_files_cancel.take() {
            prev.cancel();
        }
        self.project_files_gen = self.project_files_gen.wrapping_add(1);
        let generation = self.project_files_gen;
        let cancel = CancellationToken::new();
        self.project_files_cancel = Some(cancel.clone());
        self.project_files_status = ProjectFilesLoadStatus::Loading;
        let expected_key = self.project_key();
        let excludes = self.effective_exclude_patterns();
        Some(ProjectFilesScanRequest {
            generation,
            cancel,
            root,
            expected_key,
            excludes,
        })
    }

    pub(crate) fn finish_project_files_scan(
        &mut self,
        generation: u64,
        expected_key: Option<&str>,
        files: Vec<String>,
    ) -> bool {
        if self.project_files_gen != generation || self.project_key().as_deref() != expected_key {
            return false;
        }
        self.project_files_cancel = None;
        self.set_project_files(files);
        true
    }

    pub fn load_project_files_if_needed(&mut self, cx: &mut Context<Self>) {
        let Some(ProjectFilesScanRequest {
            generation,
            cancel,
            root,
            expected_key,
            excludes,
        }) = self.begin_project_files_scan()
        else {
            return;
        };
        self.run_bg(
            cx,
            move |_b| {
                let compiled = promptlens_core::context::files::Excludes::compile(&excludes);
                let listed = promptlens_core::context::files::walk_files(
                    &root,
                    promptlens_core::context::files::MAX_WALK_FILES,
                    promptlens_core::context::files::MAX_WALK_DEPTH,
                    &cancel,
                )
                .unwrap_or_default();
                if cancel.is_cancelled() {
                    return Vec::new();
                }
                listed
                    .into_iter()
                    .filter(|f| {
                        !promptlens_core::context::files::is_sensitive(f)
                            && !promptlens_core::context::files::is_agent_config(f)
                            && !promptlens_core::context::files::is_personal_notes(f)
                            && !promptlens_core::context::files::is_binary_path(f)
                            && compiled.allows(f)
                    })
                    .collect::<Vec<_>>()
            },
            move |state, files, cx| {
                if state.finish_project_files_scan(generation, expected_key.as_deref(), files) {
                    cx.notify();
                }
            },
        );
    }

    pub(super) fn context_request(&self, prompt: &str) -> Request {
        let mut req = Request::new(prompt, self.level);
        req.root = self.project_path();
        req.workspace_name = self
            .project
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_default();
        req.agent = self.settings.agent.clone();
        req.options.mask_secrets = self.prefs.mask_secrets;
        req.options.compress_code = self.context_compress_code;
        req.options.token_encoding = self.token_encoding();
        req.options.custom_token_budget = self.custom_token_budget;
        let filters = self.active_project_filters();
        req.options.always_include = filters.always_include;
        req.options.exclude_patterns = self.effective_exclude_patterns();
        req.options.exclude_ids = self.excluded.clone();
        req.ephemeral_mentions = self.ephemeral_mentions.clone();

        req
    }

    pub fn set_mask_secrets(&mut self, on: bool, prompt: String, cx: &mut Context<Self>) {
        self.prefs.mask_secrets = on;
        self.save_prefs(cx);
        if let Some(backend) = &self.backend {
            backend.engine.clear_cache();
        }
        self.refresh_context(prompt, cx);
        cx.notify();
    }

    pub fn set_context_compress_code(&mut self, on: bool, prompt: String, cx: &mut Context<Self>) {
        if self.context_compress_code == on {
            return;
        }
        self.context_compress_code = on;
        self.refresh_context(prompt, cx);
        cx.notify();
    }

    pub fn token_encoding(&self) -> promptlens_core::tokens::TokenEncoding {
        self.settings.token_encoding
    }

    pub fn set_token_encoding(
        &mut self,
        encoding: promptlens_core::tokens::TokenEncoding,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        if self.settings.token_encoding == encoding {
            return;
        }
        self.settings.token_encoding = encoding;
        self.save_settings(cx);
        if let Some(backend) = &self.backend {
            backend.engine.clear_cache();
        }
        self.refresh_context(prompt, cx);
        cx.notify();
    }

    pub fn set_custom_token_budget(
        &mut self,
        budget: Option<usize>,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        let normalized = normalize_custom_token_budget(budget);
        if self.custom_token_budget == normalized {
            return;
        }
        self.custom_token_budget = normalized;
        if let Some(backend) = &self.backend {
            backend.engine.clear_cache();
        }
        self.refresh_context(prompt, cx);
        cx.notify();
    }

    pub fn effective_context_budget(&self) -> usize {
        self.custom_token_budget
            .unwrap_or_else(|| self.level.budget())
    }

    /// Recoleta o contexto em segundo plano (cancela a coleta anterior).
    pub fn refresh_context(&mut self, prompt: String, cx: &mut Context<Self>) {
        self.last_context_prompt = prompt.clone();
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if let Some(old) = self.ctx_cancel.take() {
            old.cancel();
        }
        let cancel = CancellationToken::new();
        self.ctx_cancel = Some(cancel.clone());
        self.ctx_gen += 1;
        let generation = self.ctx_gen;
        self.preview = None;
        let request = self.context_request(&prompt);
        let root_check = request.root.clone();
        cx.spawn(async move |this, cx| {
            // Pequena espera: digitar rápido não dispara uma coleta nem redesenha por tecla.
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let alive = this
                .update(cx, |state, cx| {
                    if state.ctx_gen != generation || cancel.is_cancelled() {
                        return false;
                    }
                    let should_notify = !state.context_busy && state.context.is_empty();
                    state.context_busy = true;
                    if should_notify {
                        cx.notify();
                    }
                    true
                })
                .unwrap_or(false);
            if !alive {
                return;
            }
            let accessible = cx
                .background_executor()
                .spawn(async move {
                    root_check
                        .as_ref()
                        .is_none_or(|path| std::fs::read_dir(path).is_ok())
                })
                .await;
            let outcome = backend.engine.gather_async(request, cancel).await;
            let _ = this.update(cx, |state, cx| {
                if state.ctx_gen != generation {
                    return;
                }
                state.context_busy = false;
                state.project_accessible = accessible;
                if let Ok(block) = outcome {
                    state.apply_block(&block);
                    state.preview = Some((prompt, block));
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn apply_block(&mut self, block: &ContextBlock) {
        let mut entries: Vec<CtxEntry> = block
            .items
            .iter()
            .map(|i| CtxEntry {
                id: i.id.clone(),
                kind: i.kind.clone(),
                label: i.label.clone(),
                note: if i.content.ends_with("…(diff truncated)")
                    || i.content.lines().any(|line| line == "…")
                {
                    Some("trimmed".into())
                } else {
                    i.note.clone()
                },
                content: i.content.clone(),
                chars: i.chars,
                tokens: i.tokens,
                pinned: i.id.starts_with("extra:"),
                masked: i.secrets_masked > 0
                    || promptlens_core::context::secrets::contains_redaction_marker(&i.content),
                secrets_masked: i.secrets_masked,
                masked_secrets: i.masked_secrets.clone(),
            })
            .collect();
        if self.level != Level::Off && block.level != Some(Level::Off) {
            let present: HashSet<String> = entries.iter().map(|e| e.id.clone()).collect();
            for prev in self.context.drain(..) {
                if self.excluded.contains(&prev.id) && !present.contains(&prev.id) {
                    entries.push(prev);
                }
            }
        }
        // Itens fixados (`always_include`) vêm sempre no topo da lista e dos chips.
        entries.sort_by_key(|e| !e.pinned);
        self.context = entries;
        let has_url_mentions = self
            .ephemeral_mentions
            .iter()
            .any(|m| matches!(m, EphemeralMention::Url(_)));
        if self.level == Level::Off
            || block.level == Some(Level::Off)
            || (self.project.is_none() && !has_url_mentions)
        {
            self.omitted_context.clear();
        } else {
            self.omitted_context = block.omitted.clone();
        }
        self.capabilities = block.capabilities.clone();
        self.ignore_files = block.ignore_files.clone();
        if self.project.is_none() {
            self.reset_project_files_scan();
        } else if !block.files.is_empty() {
            self.set_project_files(block.files.clone());
        }
    }

    pub fn toggle_context(&mut self, id: &str, prompt: String, cx: &mut Context<Self>) {
        if self.phase.busy() {
            return;
        }
        if !self.excluded.remove(id) {
            self.excluded.insert(id.to_string());
        }
        self.preview = None;
        self.refresh_context(prompt, cx);
        cx.notify();
    }

    pub fn context_chars(&self) -> usize {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id))
            .map(|c| c.chars)
            .sum()
    }

    pub fn context_tokens(&self) -> usize {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id))
            .map(|c| c.tokens)
            .sum()
    }

    pub fn active_context_count(&self) -> usize {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id))
            .count()
    }

    pub fn omitted_context_chars(&self) -> usize {
        self.omitted_context.iter().map(|o| o.chars).sum()
    }

    // ------------------------------------------------------------------------------------
    // Anexos

    /// Itens de contexto ativos (não excluídos), prontos para empacotamento em `<project_context>`.
    pub fn active_context_items(&self) -> Vec<promptlens_core::context::Item> {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id))
            .map(|c| promptlens_core::context::Item {
                id: c.id.clone(),
                kind: c.kind.clone(),
                label: c.label.clone(),
                note: c.note.clone(),
                content: c.content.clone(),
                chars: c.chars,
                tokens: c.tokens,
                secrets_masked: c.secrets_masked,
                masked_secrets: c.masked_secrets.clone(),
            })
            .collect()
    }

    /// Opções ativas de formatação para pré-visualização e cópia do contexto empacotado.
    pub fn context_format_options(&self) -> ContextFormatOptions {
        ContextFormatOptions {
            format: self.context_export_format,
            line_numbers: self.context_export_line_numbers,
        }
    }

    /// Payload empacotado com os itens ativos atuais (já redigidos) no formato selecionado.
    pub fn packed_context_preview(&self) -> String {
        let items = self.active_context_items();
        promptlens_core::context::format_project_context_with(&items, self.context_format_options())
    }

    /// Entradas nomeadas de segredos mascarados nos itens de contexto ativos (pré-envio).
    pub fn active_context_redactions(&self) -> Vec<RedactionGroup> {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id) && !c.masked_secrets.is_empty())
            .map(|c| RedactionGroup {
                source: RedactionSource::Context(c.label.clone()),
                entries: c.masked_secrets.clone(),
            })
            .collect()
    }

    /// Rótulos dos itens de contexto ativos que tiveram segredos mascarados.
    pub fn active_context_masked_labels(&self) -> Vec<String> {
        self.context
            .iter()
            .filter(|c| c.masked && !self.excluded.contains(&c.id))
            .map(|c| c.label.clone())
            .collect()
    }

    /// Resolve o prompt de sistema, as regras ativas e o registro `origins` do editor na mesma função (S15).
    pub fn resolve_editor_instructions(&self, prompt: &str) -> ResolvedEditor {
        let structure = match &self.quick {
            QuickSel::Structure(id) => find_structure(id, &self.structures),
            _ => None,
        };
        let (style, custom_instructions) = self.resolve_active_style_and_custom();
        let mode_id = match &self.quick {
            QuickSel::Auto => "auto",
            QuickSel::Style(s) => s.as_str(),
            QuickSel::CustomStyle(id) => id.as_str(),
            QuickSel::Structure(_) => style.as_str(),
        };
        let project_key = self.project_key();
        let project_name = self.project.as_ref().map(|p| p.name.as_str());
        let workspace = project_name.unwrap_or("");
        resolve_editor(&EditorResolutionInput {
            rules: &self.rules,
            workspace,
            project_key: project_key.as_deref(),
            project_name,
            project_accessible: self.project_accessible,
            mode_id,
            style,
            structure: structure.as_ref(),
            agent: self.settings.agent.as_deref(),
            output_language: &self.settings.output_language,
            request_for_lang: prompt,
            custom_instructions: &custom_instructions,
            mask_rule_texts: self.prefs.mask_secrets,
        })
    }

    /// Registra as origens vistas na prévia do editor para conferir antes do envio (S15.3).
    pub fn record_previewed_origins(&mut self, prompt: &str) -> Vec<InstructionOrigin> {
        let resolved = self.resolve_editor_instructions(prompt);
        self.previewed_origins = Some((self.project_key(), resolved.origins.clone()));
        resolved.origins
    }

    /// Abre ou recolhe o painel "Ver origem" do editor; ao abrir, fixa as origens vistas.
    pub fn toggle_origins_preview(&mut self, prompt: &str, cx: &mut Context<Self>) {
        self.origins_preview_open = !self.origins_preview_open;
        if self.origins_preview_open {
            let _ = self.record_previewed_origins(prompt);
        }
        cx.notify();
    }
}

/// Normaliza o orçamento personalizado de tokens: valores `<= 0` voltam para `None` (padrão do nível).
pub fn normalize_custom_token_budget(budget: Option<usize>) -> Option<usize> {
    budget.filter(|&value| value > 0)
}

/// Faz o parse do campo numérico de orçamento personalizado; vazio, zero, negativo ou inválido vira `None`.
pub fn parse_custom_token_budget_input(raw: &str) -> Option<usize> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed: isize = trimmed.parse().ok()?;
    (parsed > 0).then_some(parsed as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AppContext as _;

    #[test]
    fn effective_context_budget_prefers_custom_budget_over_level_default() {
        let mut state = AppState::new();
        state.level = Level::Standard;
        assert_eq!(state.effective_context_budget(), Level::Standard.budget());

        state.custom_token_budget = Some(16_000);
        assert_eq!(state.effective_context_budget(), 16_000);

        state.custom_token_budget = None;
        assert_eq!(state.effective_context_budget(), Level::Standard.budget());
    }

    #[test]
    fn custom_token_budget_normalization_rejects_zero_and_negative_inputs() {
        assert_eq!(normalize_custom_token_budget(Some(8_000)), Some(8_000));
        assert_eq!(normalize_custom_token_budget(Some(0)), None);
        assert_eq!(normalize_custom_token_budget(None), None);

        assert_eq!(parse_custom_token_budget_input("16000"), Some(16_000));
        assert_eq!(parse_custom_token_budget_input("  4000  "), Some(4_000));
        assert_eq!(parse_custom_token_budget_input("0"), None);
        assert_eq!(parse_custom_token_budget_input("-500"), None);
        assert_eq!(parse_custom_token_budget_input(""), None);
        assert_eq!(parse_custom_token_budget_input("abc"), None);
    }

    #[test]
    fn set_custom_token_budget_updates_state_and_resets_non_positive_values() {
        super::super::tests::run_headless_gpui_test(|mut cx| async move {
            let entity = cx.new(|_| AppState::new());
            cx.update(|cx| {
                entity.update(cx, |state, cx| {
                    state.level = Level::Basic;
                    assert_eq!(state.effective_context_budget(), Level::Basic.budget());

                    state.set_custom_token_budget(Some(12_000), "prompt".into(), cx);
                    assert_eq!(state.custom_token_budget, Some(12_000));
                    assert_eq!(state.effective_context_budget(), 12_000);
                    assert_eq!(
                        state.context_request("prompt").options.custom_token_budget,
                        Some(12_000)
                    );

                    // Zero resets to None (level default).
                    state.set_custom_token_budget(Some(0), "prompt".into(), cx);
                    assert_eq!(state.custom_token_budget, None);
                    assert_eq!(state.effective_context_budget(), Level::Basic.budget());
                    assert_eq!(
                        state.context_request("prompt").options.custom_token_budget,
                        None
                    );
                });
            });
        });
    }
}
