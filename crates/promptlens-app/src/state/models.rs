use super::*;

impl AppState {
    pub fn detect_clis(&mut self, cx: &mut Context<Self>) {
        self.run_bg(
            cx,
            |_| promptlens_core::cli_runner::detect_installed_clis(),
            |state, clis, cx| {
                state.clis = clis;
                state.sync_process_cache(cx);
                cx.notify();
            },
        );
    }

    /// Sem perfis salvos e com CLIs detectadas, monta a cadeia (Claude → Codex → Agy) para o app
    /// abrir pronto para melhorar prompts. `chain_auto_seeded` só vira `true` quando alguma CLI foi
    /// de fato adicionada: uma execução anterior que não achou nenhuma (PATH incompleto) não impede
    /// a semeadura quando as CLIs aparecem.
    pub(super) fn seed_chain_from_clis(&mut self, cx: &mut Context<Self>) {
        let plan = seed_plan(
            !self.profiles.is_empty(),
            !self.clis.is_empty(),
            self.prefs.chain_auto_seeded,
            self.prefs.chain_user_emptied,
        );
        let seeded = match plan {
            SeedPlan::Skip => return,
            SeedPlan::MarkSeeded => true,
            SeedPlan::Seed => self.add_detected_clis(None, cx) > 0,
        };
        if seeded {
            self.prefs.chain_auto_seeded = true;
            self.save_prefs(cx);
        }
    }

    /// Resumo do 1º modelo da cadeia para o rodapé: `Claude Code · haiku · Medium`.
    /// `None` quando não há nada configurado nem detectado.
    pub fn primary_model_line(&self, lang: Lang) -> Option<String> {
        let source = self.ordered_enabled_profiles();
        let first = source.first()?;
        Some(model_line(lang, first))
    }

    /// Adiciona à cadeia as CLIs detectadas que ainda não estão nela; devolve quantas entraram.
    pub fn add_detected_clis(&mut self, only: Option<CliKind>, cx: &mut Context<Self>) -> usize {
        let mut profiles = self.profiles.clone();
        let before = profiles.len();
        for cli in &self.clis {
            if only.is_some_and(|k| k != cli.kind)
                || profiles.iter().any(|p| p.preset == cli.kind.preset_id())
            {
                continue;
            }
            profiles.push(Profile::from_preset(&new_id(), cli.kind.preset_id()));
        }
        let added = profiles.len() - before;
        if added > 0 {
            self.persist_profiles(profiles, cx);
        }
        added
    }

    pub fn move_profile(&mut self, index: usize, delta: isize, cx: &mut Context<Self>) {
        let target = index as isize + delta;
        if target < 0 || target as usize >= self.profiles.len() {
            return;
        }
        let mut profiles = self.profiles.clone();
        profiles.swap(index, target as usize);
        self.persist_profiles(profiles, cx);
    }

    pub fn toggle_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut profiles = self.profiles.clone();
        if let Some(p) = profiles.iter_mut().find(|p| p.id == id) {
            p.enabled = !p.enabled;
        }
        self.persist_profiles(profiles, cx);
    }

    /// Troca o modelo de um perfil (vazio = padrão do CLI) e salva na hora.
    pub fn set_profile_model(&mut self, id: &str, model: String, cx: &mut Context<Self>) {
        let mut profiles = self.profiles.clone();
        if let Some(p) = profiles.iter_mut().find(|p| p.id == id) {
            p.model = model;
        }
        self.persist_profiles(profiles, cx);
    }

    /// Troca o esforço de um perfil (`None` = Auto) e salva na hora.
    pub fn set_profile_effort(&mut self, id: &str, effort: Option<String>, cx: &mut Context<Self>) {
        let mut profiles = self.profiles.clone();
        if let Some(p) = profiles.iter_mut().find(|p| p.id == id) {
            p.effort = effort;
        }
        self.persist_profiles(profiles, cx);
    }

    pub(super) fn cleanup_removed_profile_state(&mut self, id: &str) {
        if let Some((_, cancel)) = self.profile_test_cancels.remove(id) {
            cancel.cancel();
        }
        self.conn.remove(id);
        if self.active_profile_override.as_deref() == Some(id) {
            self.active_profile_override = None;
        }
    }

    pub fn remove_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        self.cleanup_removed_profile_state(id);
        let profiles: Vec<Profile> = self
            .profiles
            .iter()
            .filter(|p| p.id != id)
            .cloned()
            .collect();
        let key = secret_key_name(id);
        self.run_bg(cx, move |b| b.secrets.delete(&key).ok(), |_, _, _| {});
        self.persist_profiles(profiles, cx);
    }

    pub(super) fn sync_chain_user_emptied(&mut self, is_empty: bool) -> bool {
        if is_empty == self.prefs.chain_user_emptied {
            return false;
        }
        self.prefs.chain_user_emptied = is_empty;
        true
    }

    pub(super) fn set_profiles_and_sync_emptied(
        &mut self,
        profiles: Vec<Profile>,
        cx: &mut Context<Self>,
    ) {
        // Esvaziar a cadeia é escolha do usuário: lembrar para não semeá-la de novo no próximo start.
        if self.sync_chain_user_emptied(profiles.is_empty()) {
            self.save_prefs(cx);
        }
        self.profiles = profiles;
        self.sync_process_cache(cx);
    }

    pub(super) fn apply_key_sources(
        &mut self,
        generation: u64,
        sources: HashMap<String, KeySource>,
    ) -> bool {
        if self.profiles_gen != generation {
            return false;
        }
        self.key_sources = sources;
        true
    }

    pub(super) fn run_key_sources_refresh(
        &mut self,
        cx: &mut Context<Self>,
        save_settings: bool,
        save_profiles: bool,
        persist: impl FnOnce(&Backend, &[Profile]) -> Result<(), SaveError> + Send + 'static,
        on_applied: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        self.profiles_gen += 1;
        let generation = self.profiles_gen;
        let profiles = self.profiles.clone();
        let allow_env = self.settings.allow_env_keys;
        self.run_bg(
            cx,
            move |b| {
                let res = persist(&b, &profiles).map(|()| b.key_sources(&profiles, allow_env));
                let dir = b.storage.dir();
                let settings_stamp =
                    save_settings.then(|| FileStamp::read(&dir.join("settings.json")));
                let profiles_stamp =
                    save_profiles.then(|| FileStamp::read(&dir.join("profiles.json")));
                (res, settings_stamp, profiles_stamp)
            },
            move |state, (result, settings_stamp, profiles_stamp), cx| {
                if settings_stamp.is_some() || profiles_stamp.is_some() {
                    state.sync_warm_stamps(cx, |stamps| {
                        if let Some(s) = settings_stamp {
                            stamps.settings = s;
                        }
                        if let Some(p) = profiles_stamp {
                            stamps.profiles = p;
                        }
                    });
                }
                match result {
                    Ok(sources) => {
                        if state.apply_key_sources(generation, sources) {
                            state.sync_process_cache(cx);
                            on_applied(state, cx);
                        }
                    }
                    Err(error) => state.report_save(Err(error), cx),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    pub fn persist_profiles(&mut self, profiles: Vec<Profile>, cx: &mut Context<Self>) {
        self.set_profiles_and_sync_emptied(profiles, cx);
        self.run_key_sources_refresh(
            cx,
            false,
            true,
            |b, profiles| {
                b.storage
                    .save_profiles(profiles.to_vec())
                    .map_err(SaveError::from)
            },
            |_, _| {},
        );
    }

    /// Salva o perfil do modal; a chave, se digitada, vai para o Credential Manager antes de
    /// recalcular `key_sources` na mesma tarefa de segundo plano (sem corrida de leitura/gravação).
    pub fn save_provider(
        &mut self,
        profile: Profile,
        key: Option<String>,
        clear_saved_secret: bool,
        cx: &mut Context<Self>,
    ) {
        let mut profiles = self.profiles.clone();
        match profiles.iter_mut().find(|p| p.id == profile.id) {
            Some(existing) => *existing = profile.clone(),
            None => profiles.push(profile.clone()),
        }
        self.set_profiles_and_sync_emptied(profiles, cx);
        self.cancel_draft_test();
        self.draft = None;
        let secret = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        let profile_id = profile.id;
        self.run_key_sources_refresh(
            cx,
            false,
            true,
            move |b, profiles| {
                let name = secret_key_name(&profile_id);
                if let Some(secret) = secret {
                    b.secrets.set(&name, &secret)?;
                } else if clear_saved_secret {
                    b.secrets.delete(&name)?;
                }
                b.storage
                    .save_profiles(profiles.to_vec())
                    .map_err(SaveError::from)
            },
            |_, _| {},
        );
    }

    /// Cancela qualquer teste de conexão em andamento no modal de provedor e invalida resultados antigos.
    pub fn cancel_draft_test(&mut self) {
        self.draft_test_gen = self.draft_test_gen.wrapping_add(1);
        if let Some(cancel) = self.draft_test_cancel.take() {
            cancel.cancel();
        }
    }

    pub fn test_profile(
        &mut self,
        profile: Profile,
        key: Option<String>,
        for_draft: bool,
        allow_saved_secret: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let id = profile.id.clone();
        let cancel = CancellationToken::new();
        let generation = if for_draft {
            self.cancel_draft_test();
            self.draft_test_cancel = Some(cancel.clone());
            if let Some(d) = &mut self.draft {
                d.conn = Some(Conn::Testing);
            }
            self.draft_test_gen
        } else {
            self.profile_test_gen = self.profile_test_gen.wrapping_add(1);
            let generation = self.profile_test_gen;
            if let Some((_, prev)) = self
                .profile_test_cancels
                .insert(id.clone(), (generation, cancel.clone()))
            {
                prev.cancel();
            }
            self.conn.insert(id.clone(), Conn::Testing);
            generation
        };
        let allow_env = self.settings.allow_env_keys;
        let online_models = self.prefs.online_models;
        let lang = self.lang;
        let cache_preset = profile.preset.clone();
        let cache_base_url = profile.base_url.clone();
        let is_cli_profile = profile.provider == ProviderKind::Cli;
        cx.notify();
        let cancel_for_task = cancel.clone();
        cx.spawn(async move |this, cx| {
            let handle = promptlens_core::runtime::shared().spawn(test_connection(
                backend,
                profile,
                key,
                allow_env,
                allow_saved_secret,
                online_models,
                cancel_for_task,
            ));
            let outcome = handle.await;
            let _ = this.update(cx, |state, cx| {
                if for_draft {
                    if state.draft_test_gen != generation || cancel.is_cancelled() {
                        return;
                    }
                    state.draft_test_cancel = None;
                } else {
                    let is_current = state
                        .profile_test_cancels
                        .get(&id)
                        .is_some_and(|(g, _)| *g == generation);
                    if !is_current || cancel.is_cancelled() {
                        return;
                    }
                    state.profile_test_cancels.remove(&id);
                }
                let conn = match &outcome {
                    Ok(Ok(res)) if res.online_models_skipped => Conn::OnlineModelsDisabled,
                    Ok(Ok(res)) => Conn::Ok(res.ms),
                    Ok(Err(e)) if e.message == "error.cli_sign_in" => {
                        Conn::AuthRequired(promptlens_core::i18n::error_text(lang, e))
                    }
                    Ok(Err(e)) => Conn::Failed(promptlens_core::i18n::error_text(lang, e)),
                    Err(e) => Conn::Failed(e.to_string()),
                };
                if let Ok(Ok(res)) = &outcome
                    && !res.online_models_skipped
                    && !is_cli_profile
                    && !res.models.is_empty()
                {
                    state.cache_models(&cache_preset, &cache_base_url, res.models.clone());
                }
                if for_draft {
                    if let Some(d) = &mut state.draft {
                        d.conn = Some(conn.clone());
                        if let Ok(Ok(res)) = &outcome {
                            if res.online_models_skipped {
                                d.clear_models();
                            } else {
                                d.set_models(res.models.clone());
                            }
                            d.model_highlight = 0;
                        }
                        if d.editing.is_some() {
                            state.conn.insert(id, conn);
                        }
                    }
                } else {
                    state.conn.insert(id, conn);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cached_models(&self, preset: &str, base_url: &str) -> Vec<ModelInfo> {
        self.model_catalog_cache
            .get(&model_catalog_cache_key(preset, base_url))
            .cloned()
            .unwrap_or_default()
    }

    pub fn cache_models(&mut self, preset: &str, base_url: &str, models: Vec<ModelInfo>) {
        if !models.is_empty() {
            self.model_catalog_cache
                .insert(model_catalog_cache_key(preset, base_url), models);
        }
    }

    pub fn average_ms(&self, profile_id: &str) -> Option<u64> {
        self.telemetry
            .stats(profile_id)
            .filter(|s| s.runs > 0)
            .map(|s| s.average_ms())
    }

    pub fn set_fallback_on(&mut self, on: FallbackOn, cx: &mut Context<Self>) {
        self.settings.fallback_on = on;
        self.save_settings(cx);
        cx.notify();
    }

    pub fn set_fallback_enabled(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.fallback_enabled = on;
        self.save_settings(cx);
        cx.notify();
    }

    pub fn set_timeout_seconds(&mut self, seconds: u64, cx: &mut Context<Self>) {
        self.settings.timeout_seconds = clamp_timeout_seconds(seconds);
        self.save_settings(cx);
        cx.notify();
    }

    pub fn set_allow_env_keys(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.allow_env_keys = on;
        self.settings_gen += 1;
        self.sync_process_cache(cx);
        let settings = self.settings.clone();
        self.run_key_sources_refresh(
            cx,
            true,
            false,
            move |b, _| b.storage.save_settings(&settings).map_err(SaveError::from),
            |_, _| {},
        );
    }

    /// Ativa `allow_env_keys` mediante confirmação explícita do usuário e adiciona provedores
    /// correspondentes às variáveis de ambiente detectadas que ainda não estejam na cadeia.
    pub fn enable_env_keys_and_seed_profiles(&mut self, cx: &mut Context<Self>) {
        self.settings.allow_env_keys = true;
        self.settings_gen += 1;
        let mut profiles = self.profiles.clone();
        for preset in PRESETS.iter().filter(|p| !p.env.is_empty()) {
            if self.detected_env_vars.contains(&preset.env)
                && !profiles.iter().any(|p| p.preset == preset.id)
            {
                profiles.push(Profile::from_preset(&new_id(), preset.id));
            }
        }
        self.set_profiles_and_sync_emptied(profiles, cx);
        let settings = self.settings.clone();
        let lang = self.lang;
        self.run_key_sources_refresh(
            cx,
            true,
            true,
            move |b, profiles| {
                b.storage.save_settings(&settings)?;
                b.storage
                    .save_profiles(profiles.to_vec())
                    .map_err(SaveError::from)
            },
            move |state, cx| {
                let text = tx(lang, "ui.env_keys_enabled").to_string();
                state.notify_user(text, cx);
            },
        );
    }
}

pub fn format_warnings(lang: Lang, warnings: &[String]) -> Option<String> {
    let first = warnings.first()?;
    if warnings.len() == 1 {
        Some(first.clone())
    } else {
        let more = (warnings.len() - 1).to_string();
        Some(trx(
            lang,
            "ui.warnings_summary",
            &[("first", first), ("more", &more)],
        ))
    }
}

/// Motivo curto e localizado de uma tentativa que falhou, usando os campos estruturados de `Attempt`.
pub(super) fn attempt_reason(lang: Lang, attempt: &Attempt, raw: &str) -> String {
    let base = if let Some(key) = attempt
        .error_key
        .as_deref()
        .filter(|k| promptlens_core::i18n::has_key(k))
    {
        promptlens_core::i18n::t(lang, key).to_string()
    } else if promptlens_core::i18n::has_key(raw) {
        promptlens_core::i18n::t(lang, raw).to_string()
    } else if let Some(class) = attempt.class {
        promptlens_core::i18n::t(lang, error_class_key(class)).to_string()
    } else {
        raw.to_string()
    };
    let base = base.trim_end_matches('.');
    let mut meta = Vec::new();
    if let Some(status) = attempt.status {
        meta.push(status.to_string());
    }
    if let Some(secs) = attempt.retry_after_secs {
        meta.push(trx(lang, "error.wait_secs", &[("secs", &secs.to_string())]));
    }
    let meta_str = (!meta.is_empty()).then(|| meta.join(" · "));
    let detail = attempt.detail.as_deref().filter(|d| !d.trim().is_empty());
    match (meta_str, detail) {
        (Some(m), Some(d)) => format!("{base} ({m}: {d})"),
        (Some(m), None) => format!("{base} ({m})"),
        (None, Some(d)) => format!("{base} ({d})"),
        (None, None) => base.to_string(),
    }
}

pub(super) fn error_class_key(class: promptlens_core::fallback::ErrorClass) -> &'static str {
    use promptlens_core::fallback::ErrorClass;
    match class {
        ErrorClass::Timeout => "error.class_timeout",
        ErrorClass::RateLimited => "error.class_rate_limited",
        ErrorClass::ServerError => "error.class_server",
        ErrorClass::Auth => "error.class_auth",
        ErrorClass::Cancelled => "error.class_cancelled",
        ErrorClass::Other => "error.class_other",
    }
}

/// `há 5 min`, `há 2 h`... sem depender de fuso horário.
/// `<agente> · <modelo> · <esforço>` de um perfil (`—`/`Auto` quando não definido).
pub fn model_line(lang: Lang, profile: &Profile) -> String {
    let model = promptlens_core::presets::effective_model(profile);
    let model = if model.is_empty() {
        trx(lang, "ui.model_default", &[])
    } else {
        model
    };
    let effort = match profile.effort.as_deref() {
        Some("low") => "Low",
        Some("medium") => "Medium",
        Some("high") => "High",
        _ => "Auto",
    };
    let name = profile.label.split(" (").next().unwrap_or(&profile.label);
    format!("{name} · {model} · {effort}")
}

pub fn ago(lang: Lang, created_ms: i64) -> String {
    let now = promptlens_core::storage::now_ms();
    let secs = ((now - created_ms) / 1000).max(0);
    let (key, n) = match secs {
        0..=59 => return tx(lang, "ui.ago_now").to_string(),
        60..=3599 => ("ui.ago_min", secs / 60),
        3600..=86399 => ("ui.ago_hour", secs / 3600),
        _ => ("ui.ago_day", secs / 86400),
    };
    trx(lang, key, &[("n", &n.to_string())])
}
