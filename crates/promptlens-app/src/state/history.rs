use super::*;

impl AppState {
    pub(super) fn history_page_truncate<T>(list: &mut Vec<T>, page_size: usize) -> bool {
        if list.len() > page_size {
            list.truncate(page_size);
            true
        } else {
            false
        }
    }

    pub fn history_list_item_count(&self) -> usize {
        self.history.len() + usize::from(self.history_has_more)
    }

    pub(super) fn history_no_project_label(&self) -> SharedString {
        L(self.lang).t("ui.no_project_short")
    }

    pub(super) fn refresh_history_no_project_labels(&mut self) {
        let label = self.history_no_project_label();
        for (entry, meta) in self.history.iter().zip(self.history_rows.iter_mut()) {
            if entry.project.is_none() {
                meta.project_label = label.clone();
            }
        }
    }

    pub(super) fn sync_history_list_tail(&self) {
        let expected = self.history_list_item_count();
        let current = self.history_list.item_count();
        if current == expected {
            return;
        }
        let len = self.history.len();
        if len <= current {
            self.history_list
                .splice(len..current, usize::from(self.history_has_more));
        } else {
            self.history_list
                .reset_with_uniform_height(expected, px(HISTORY_ROW_HEIGHT_HINT));
        }
    }

    pub(crate) fn replace_history_page(&mut self, list: Vec<EntrySummary>, has_more: bool) {
        let none = self.history_no_project_label();
        self.history_rows = list
            .iter()
            .map(|entry| HistoryRowMeta::from_entry(entry, &none))
            .collect();
        self.history = list;
        self.history_has_more = has_more;
        self.history_list
            .reset_with_uniform_height(self.history_list_item_count(), px(HISTORY_ROW_HEIGHT_HINT));
    }

    pub(crate) fn append_history_page(&mut self, page: Vec<EntrySummary>, has_more: bool) {
        let old_len = self.history.len();
        let old_total = self.history_list.item_count();
        let none = self.history_no_project_label();
        self.history_rows.extend(
            page.iter()
                .map(|entry| HistoryRowMeta::from_entry(entry, &none)),
        );
        let added = page.len();
        self.history.extend(page);
        self.history_has_more = has_more;
        let new_tail = added + usize::from(has_more);
        if old_len <= old_total {
            self.history_list.splice(old_len..old_total, new_tail);
        } else {
            self.history_list.reset_with_uniform_height(
                self.history_list_item_count(),
                px(HISTORY_ROW_HEIGHT_HINT),
            );
        }
    }

    pub(super) fn remove_history_entry(
        &mut self,
        id: i64,
    ) -> Option<(usize, EntrySummary, HistoryRowMeta)> {
        let idx = self.history.iter().position(|e| e.id == id)?;
        let entry = self.history.remove(idx);
        let meta = if idx < self.history_rows.len() {
            self.history_rows.remove(idx)
        } else {
            let none = self.history_no_project_label();
            HistoryRowMeta::from_entry(&entry, &none)
        };
        if idx < self.history_list.item_count() {
            self.history_list.splice(idx..idx + 1, 0);
        } else {
            self.history_list.reset_with_uniform_height(
                self.history_list_item_count(),
                px(HISTORY_ROW_HEIGHT_HINT),
            );
        }
        Some((idx, entry, meta))
    }

    pub(super) fn restore_history_entry(
        &mut self,
        idx: usize,
        entry: EntrySummary,
        meta: HistoryRowMeta,
    ) {
        let pos = idx.min(self.history.len());
        self.history.insert(pos, entry);
        let meta_pos = pos.min(self.history_rows.len());
        self.history_rows.insert(meta_pos, meta);
        if pos <= self.history_list.item_count() {
            self.history_list.splice(pos..pos, 1);
        } else {
            self.history_list.reset_with_uniform_height(
                self.history_list_item_count(),
                px(HISTORY_ROW_HEIGHT_HINT),
            );
        }
    }

    pub fn current_history_query(&self) -> Query {
        Query {
            text: Some(self.history_query.clone()).filter(|t| !t.trim().is_empty()),
            project: self.history_project.clone(),
            model: self.history_model.clone(),
            style: self.history_style.clone(),
            pinned_only: self.history_pinned_only,
            before: None,
            limit: 0,
            offset: 0,
        }
    }

    pub fn has_history_filters(&self) -> bool {
        self.current_history_query().has_filters()
    }

    pub fn scoped_history_count(&self) -> i64 {
        if self.has_history_filters() {
            self.history_match_count
        } else {
            self.history_count
        }
    }

    pub fn history_empty_state(&self) -> HistoryEmptyState {
        classify_history_empty_state(
            self.history_error.is_some(),
            self.has_history_filters(),
            self.prefs.save_history,
        )
    }

    pub(super) fn next_history_page_query(&self) -> Query {
        let text = Some(self.history_query.clone()).filter(|t| !t.trim().is_empty());
        let (before, offset) = if text.is_some() {
            (None, self.history.len())
        } else {
            (
                self.history.last().map(|e| (e.pinned, e.created_ms, e.id)),
                0,
            )
        };
        Query {
            text,
            project: self.history_project.clone(),
            model: self.history_model.clone(),
            style: self.history_style.clone(),
            pinned_only: self.history_pinned_only,
            before,
            limit: Self::HISTORY_PAGE_SIZE + 1,
            offset,
        }
    }

    #[cfg(test)]
    pub(super) fn apply_history_detail_for_gen(&mut self, generation: u64, entry: Entry) -> bool {
        let id = entry.id;
        matches!(
            self.apply_history_detail_result_for_gen(generation, id, Ok(entry)),
            HistoryDetailOutcome::Loaded
        )
    }

    pub(super) fn apply_history_detail_result_for_gen(
        &mut self,
        generation: u64,
        id: i64,
        result: Result<Entry, HistoryDetailError>,
    ) -> HistoryDetailOutcome {
        if self.history_detail_gen != generation || self.history_selected != Some(id) {
            return HistoryDetailOutcome::Ignored;
        }
        match result {
            Ok(entry) => {
                if entry.id != id {
                    return HistoryDetailOutcome::Ignored;
                }
                self.history_detail = Some(entry);
                self.history_detail_error = None;
                HistoryDetailOutcome::Loaded
            }
            Err(HistoryDetailError::NotFound) => {
                let removed = self.remove_history_entry(id);
                let next = if let Some((idx, _, _)) = removed {
                    self.history_count = (self.history_count - 1).max(0);
                    self.history_match_count = (self.history_match_count - 1).max(0);
                    self.history
                        .get(idx)
                        .or_else(|| idx.checked_sub(1).and_then(|prev| self.history.get(prev)))
                        .or_else(|| self.history.first())
                        .map(|e| e.id)
                } else {
                    self.history.first().map(|e| e.id)
                };
                self.history_selected = next;
                self.history_detail = None;
                self.history_detail_error = None;
                self.history_detail_gen += 1;
                self.history_filters_dirty = true;
                self.history_filters_gen += 1;
                HistoryDetailOutcome::Evicted { next }
            }
            Err(HistoryDetailError::Storage(msg)) => {
                self.history_detail = None;
                self.history_detail_error = Some((id, msg));
                HistoryDetailOutcome::Error
            }
        }
    }

    pub(super) fn load_history_detail(
        &mut self,
        id: i64,
        reuse_in_composer: bool,
        cx: &mut Context<Self>,
    ) {
        self.history_selected = Some(id);
        self.history_detail_gen += 1;
        self.history_detail_error = None;
        let generation = self.history_detail_gen;
        if let Some(entry) = self.history_detail.as_ref().filter(|e| e.id == id) {
            if reuse_in_composer {
                let text = entry.original.clone();
                self.tab = Tab::Improve;
                cx.emit(StateEvent::SetComposer(text));
            }
            cx.notify();
            return;
        }
        self.history_detail = None;
        let wait_clear = self.inflight_history_clear.clone();
        cx.notify();
        self.run_bg(
            cx,
            move |b| {
                if let Some(barrier) = wait_clear {
                    let _ = barrier.wait();
                }
                b.storage
                    .history()
                    .and_then(|h| h.get(id))
                    .map_err(HistoryDetailError::from)
            },
            move |state, result, cx| {
                match state.apply_history_detail_result_for_gen(generation, id, result) {
                    HistoryDetailOutcome::Ignored => return,
                    HistoryDetailOutcome::Loaded => {
                        if reuse_in_composer
                            && let Some(text) =
                                state.history_detail.as_ref().map(|e| e.original.clone())
                        {
                            state.tab = Tab::Improve;
                            cx.emit(StateEvent::SetComposer(text));
                        }
                    }
                    HistoryDetailOutcome::Evicted { next } => {
                        state.sync_process_cache(cx);
                        if let Some(next_id) = next {
                            state.select_history(Some(next_id), cx);
                            return;
                        }
                    }
                    HistoryDetailOutcome::Error => {}
                }
                cx.notify();
            },
        );
    }

    pub fn select_history(&mut self, id: Option<i64>, cx: &mut Context<Self>) {
        let Some(id) = id else {
            self.history_selected = None;
            self.history_detail_gen += 1;
            self.history_detail = None;
            cx.notify();
            return;
        };
        self.load_history_detail(id, false, cx);
    }

    pub fn reuse_history(&mut self, id: i64, cx: &mut Context<Self>) {
        self.load_history_detail(id, true, cx);
    }

    pub(super) fn apply_history_search_result(
        &mut self,
        generation: u64,
        filters_gen: u64,
        result: Result<HistorySearchPage, String>,
    ) -> bool {
        if self.history_gen != generation {
            return false;
        }
        match result {
            Ok(mut page) => {
                self.history_error = None;
                let has_more =
                    Self::history_page_truncate(&mut page.entries, Self::HISTORY_PAGE_SIZE);
                self.replace_history_page(page.entries, has_more);
                self.history_count = page.total_count;
                self.history_match_count = page.matched_count;
                if let Some((projects, models, styles)) = page.filters {
                    self.history_projects = projects;
                    self.history_models = models;
                    self.history_styles = styles;
                    if self.history_filters_gen == filters_gen {
                        self.history_filters_dirty = false;
                    }
                }
                if self
                    .history_selected
                    .is_none_or(|id| !self.history.iter().any(|e| e.id == id))
                {
                    self.history_selected = self.history.first().map(|e| e.id);
                }
                if self.history_selected.is_none()
                    || self
                        .history_detail
                        .as_ref()
                        .is_some_and(|e| Some(e.id) != self.history_selected)
                {
                    self.history_detail = None;
                    self.history_detail_error = None;
                    self.history_detail_gen += 1;
                } else if self
                    .history_detail_error
                    .as_ref()
                    .is_some_and(|(id, _)| Some(*id) != self.history_selected)
                {
                    self.history_detail_error = None;
                }
            }
            Err(error) => {
                self.replace_history_page(Vec::new(), false);
                self.history_selected = None;
                self.history_detail = None;
                self.history_detail_error = None;
                self.history_detail_gen += 1;
                self.history_loading_more = false;
                self.history_match_count = 0;
                self.history_error = Some(HistoryError::Search(error));
            }
        }
        true
    }

    pub(super) fn apply_history_load_more_result(
        &mut self,
        generation: u64,
        result: Result<Vec<EntrySummary>, String>,
    ) -> bool {
        if self.history_gen != generation {
            return false;
        }
        self.history_loading_more = false;
        match result {
            Ok(mut page) => {
                self.history_error = None;
                let has_more = Self::history_page_truncate(&mut page, Self::HISTORY_PAGE_SIZE);
                self.append_history_page(page, has_more);
            }
            Err(error) => {
                self.history_error = Some(HistoryError::LoadMore(error));
            }
        }
        true
    }

    pub fn search_history(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
        self.history_gen += 1;
        let generation = self.history_gen;
        self.spawn_history_search(generation, None, cx);
    }

    pub fn search_history_debounced(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
        self.history_gen += 1;
        let generation = self.history_gen;
        self.spawn_history_search(generation, Some(Duration::from_millis(120)), cx);
    }

    pub fn retry_history(&mut self, cx: &mut Context<Self>) {
        if matches!(self.history_error, Some(HistoryError::LoadMore(_))) && !self.history.is_empty()
        {
            self.load_more_history(cx);
        } else {
            self.search_history(cx);
        }
    }

    pub(super) fn execute_history_search(
        history: &History,
        query: &Query,
        fetch_filters: bool,
    ) -> Result<HistorySearchPage, String> {
        let list = history.search_summaries(query).map_err(|e| e.to_string())?;
        let total = history.count().map_err(|e| e.to_string())?;
        let matched = if query.has_filters() {
            history.count_matching(query).map_err(|e| e.to_string())?
        } else {
            total
        };
        let filters = if fetch_filters {
            let projects = history.projects().unwrap_or_default();
            let models = history.models().unwrap_or_default();
            let styles = history.styles().unwrap_or_default();
            Some((projects, models, styles))
        } else {
            None
        };
        Ok(HistorySearchPage {
            entries: list,
            total_count: total,
            matched_count: matched,
            filters,
        })
    }

    pub(super) fn spawn_history_search(
        &mut self,
        generation: u64,
        delay: Option<Duration>,
        cx: &mut Context<Self>,
    ) {
        self.flush_pending_history_clear_and_sync(cx);
        // "Carregar mais" fica indisponível até a página 1 da nova busca chegar.
        self.history_has_more = false;
        self.history_loading_more = false;
        self.sync_history_list_tail();
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let query = Query {
            before: None,
            limit: Self::HISTORY_PAGE_SIZE + 1,
            offset: 0,
            ..self.current_history_query()
        };
        let fetch_filters = self.history_filters_dirty;
        let filters_gen = self.history_filters_gen;
        let wait_clear = self.inflight_history_clear.clone();
        cx.spawn(async move |this, cx| {
            if let Some(wait) = delay {
                cx.background_executor().timer(wait).await;
                let alive = this
                    .update(cx, |state, _| state.history_gen == generation)
                    .unwrap_or(false);
                if !alive {
                    return;
                }
            }
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some(barrier) = wait_clear
                        && !barrier.wait()
                    {
                        return None;
                    }
                    let res = backend
                        .storage
                        .history()
                        .map_err(|e| e.to_string())
                        .and_then(|history| {
                            Self::execute_history_search(&history, &query, fetch_filters)
                        });
                    Some(res)
                })
                .await;
            let Some(result) = result else {
                return;
            };
            let _ = this.update(cx, |state, cx| {
                if state.apply_history_search_result(generation, filters_gen, result) {
                    if let Some(id) = state.history_selected
                        && state.history_detail.as_ref().is_none_or(|e| e.id != id)
                    {
                        state.select_history(Some(id), cx);
                    } else {
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn load_more_history(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
        if self.history_loading_more || !self.history_has_more {
            return;
        }
        let generation = self.history_gen;
        self.history_loading_more = true;
        let query = self.next_history_page_query();
        let wait_clear = self.inflight_history_clear.clone();
        cx.notify();
        self.run_bg(
            cx,
            move |b| {
                if let Some(barrier) = wait_clear
                    && !barrier.wait()
                {
                    return None;
                }
                let res = b
                    .storage
                    .history()
                    .map_err(|e| e.to_string())
                    .and_then(|history| {
                        history.search_summaries(&query).map_err(|e| e.to_string())
                    });
                Some(res)
            },
            move |state, result, cx| {
                let Some(result) = result else {
                    if state.history_gen == generation {
                        state.history_loading_more = false;
                        cx.notify();
                    }
                    return;
                };
                if state.apply_history_load_more_result(generation, result) {
                    cx.notify();
                }
            },
        );
    }

    pub fn set_history_pinned(&mut self, id: i64, pinned: bool, cx: &mut Context<Self>) {
        if let Some(detail) = self.history_detail.as_mut().filter(|e| e.id == id) {
            detail.pinned = pinned;
        }
        if let Some(idx) = self.history.iter().position(|e| e.id == id) {
            self.history[idx].pinned = pinned;
            if let Some(meta) = self.history_rows.get_mut(idx) {
                meta.pinned = pinned;
            }
        }
        cx.notify();
        self.run_bg(
            cx,
            move |b| {
                let history = b.storage.history()?;
                history.set_pinned(id, pinned)
            },
            move |state, result, cx| match result {
                Ok(true) => {
                    state.search_history(cx);
                }
                Ok(false) => {
                    cx.notify();
                }
                Err(error) => {
                    state.report_save(Err(error.into()), cx);
                    state.search_history(cx);
                }
            },
        );
    }

    pub fn export_history(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let query = self.current_history_query();
        let is_json = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.run_bg(
            cx,
            move |b| {
                let history = b.storage.history()?;
                if is_json {
                    history.export_json(&query, &path)
                } else {
                    history.export_markdown(&query, &path)
                }
            },
            move |state, result, cx| match result {
                Ok(count) => {
                    let n = count.to_string();
                    let msg = state
                        .l()
                        .f("ui.history_exported", &[("n", &n), ("name", &file_name)]);
                    state.notify_user(msg, cx);
                }
                Err(error) => {
                    state.report_save(Err(error.into()), cx);
                }
            },
        );
    }

    pub fn export_history_entry(&mut self, entry: Entry, path: PathBuf, cx: &mut Context<Self>) {
        let is_json = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.run_bg(
            cx,
            move |_| {
                let entries = [entry];
                let content = if is_json {
                    promptlens_core::storage::history::format_entries_json(&entries)?
                } else {
                    promptlens_core::storage::history::format_entries_markdown(&entries)
                };
                std::fs::write(&path, content)?;
                Ok::<(), StorageError>(())
            },
            move |state, result, cx| match result {
                Ok(()) => {
                    let msg = state
                        .l()
                        .f("ui.history_exported_one", &[("name", &file_name)]);
                    state.notify_user(msg, cx);
                }
                Err(error) => {
                    state.report_save(Err(error.into()), cx);
                }
            },
        );
    }

    pub fn delete_history(&mut self, id: i64, cx: &mut Context<Self>) {
        let pending_clear = self.pending_history_clear.take();
        let pending_clear_spec = pending_clear.as_ref().map(|p| (p.query.clone(), p.max_id));
        let had_pending_clear = pending_clear.is_some();
        let removed = self.remove_history_entry(id);
        let prev_selected = self.history_selected;
        let prev_detail = self.history_detail.clone();
        let backend = self.backend.clone();
        let prev_barrier = self.inflight_history_clear.clone();
        let new_barrier = if backend.is_some() && had_pending_clear {
            let barrier = HistoryClearBarrier::new();
            self.inflight_history_clear = Some(barrier.clone());
            Some(barrier)
        } else {
            None
        };
        if self.history_selected == Some(id) {
            let next = self.history.first().map(|e| e.id);
            self.select_history(next, cx);
        } else if self.history_detail.as_ref().is_some_and(|e| e.id == id) {
            self.history_detail = None;
            self.history_detail_error = None;
            self.history_detail_gen += 1;
        } else if self
            .history_detail_error
            .as_ref()
            .is_some_and(|(err_id, _)| *err_id == id)
        {
            self.history_detail_error = None;
        }
        let Some(backend) = backend else {
            cx.notify();
            return;
        };
        let bg_barrier = new_barrier.clone();
        let task = cx.spawn(async move |this, cx| {
            let (clear_result, delete_result, total_after) = cx
                .background_executor()
                .spawn(async move {
                    let guard = bg_barrier.map(HistoryClearGuard::new);
                    if let Some(prev) = prev_barrier {
                        let _ = prev.wait();
                    }
                    let history = match backend.storage.history() {
                        Ok(h) => h,
                        Err(error) => {
                            if let Some(guard) = guard {
                                guard.complete(false);
                            }
                            let clear_err = pending_clear_spec.map(|_| {
                                Err(StorageError::Io(std::io::Error::other(error.to_string())))
                            });
                            return (clear_err, Err(error), None);
                        }
                    };
                    let clear_result = pending_clear_spec.map(|(query, max_id)| {
                        history.clear_matching_up_to(&query, max_id).map(|_| ())
                    });
                    let delete_result = history.delete(id);
                    let total_after = if clear_result.as_ref().is_some_and(Result::is_ok) {
                        history.count().ok()
                    } else {
                        None
                    };
                    if let Some(guard) = guard {
                        guard.complete(clear_result.as_ref().is_none_or(Result::is_ok));
                    }
                    (clear_result, delete_result, total_after)
                })
                .await;
            let deleted = matches!(delete_result, Ok(true));
            let clear_succeeded = clear_result.as_ref().is_some_and(Result::is_ok);
            let clear_err_msg = clear_result
                .as_ref()
                .and_then(|r| r.as_ref().err())
                .map(ToString::to_string);
            let updated = this.update(cx, |state, cx| {
                if let Some(barrier) = &new_barrier
                    && state
                        .inflight_history_clear
                        .as_ref()
                        .is_some_and(|cur| cur.ptr_eq(barrier))
                {
                    state.inflight_history_clear = None;
                }
                let mut rolled_back_clear = false;
                if let Some(Err(error)) = clear_result {
                    if let Some(pending) = pending_clear
                        && state.pending_history_clear.is_none()
                    {
                        state.rollback_pending_history_clear(pending);
                        state.sync_process_cache(cx);
                        rolled_back_clear = true;
                    }
                    state.report_save(Err(error.into()), cx);
                } else if clear_succeeded {
                    if let Some(total) = total_after {
                        state.apply_committed_history_total(total);
                    }
                    state.history_filters_dirty = true;
                    state.history_filters_gen += 1;
                }

                match delete_result {
                    Ok(true) => {
                        if rolled_back_clear {
                            let _ = state.remove_history_entry(id);
                        }
                        if total_after.is_none() {
                            state.history_count = (state.history_count - 1).max(0);
                            state.history_match_count = (state.history_match_count - 1).max(0);
                        } else if state.has_history_filters() {
                            state.history_match_count = (state.history_match_count - 1).max(0);
                        }
                        state.history_filters_dirty = true;
                        state.history_filters_gen += 1;
                        state.sync_process_cache(cx);
                    }
                    Ok(false) => {
                        if clear_succeeded {
                            state.sync_process_cache(cx);
                        }
                    }
                    Err(error) => {
                        if !rolled_back_clear {
                            if let Some((idx, entry, meta)) = removed {
                                state.restore_history_entry(idx, entry, meta);
                            }
                            state.history_selected = prev_selected;
                            state.history_detail = prev_detail;
                            state.history_detail_error = None;
                            state.history_detail_gen += 1;
                            if let Some(sel) = state.history_selected
                                && state.history_detail.as_ref().is_none_or(|e| e.id != sel)
                            {
                                state.select_history(Some(sel), cx);
                            }
                        }
                        state.report_save(Err(error.into()), cx);
                    }
                }
                cx.notify();
            });
            if updated.is_err() {
                if let Some(error) = clear_err_msg {
                    eprintln!("PromptLens: failed to flush pending history clear: {error}");
                }
                if let Some(total) = total_after {
                    cx.update(|cx| {
                        mutate_cached_snapshot(cx, |snap| {
                            snap.history_count = total;
                        });
                    });
                } else if deleted {
                    cx.update(|cx| {
                        mutate_cached_snapshot(cx, |snap| {
                            snap.history_count = (snap.history_count - 1).max(0);
                        });
                    });
                }
            }
        });
        if had_pending_clear {
            track_history_clear_flush(cx, task);
        } else {
            task.detach();
        }
        cx.notify();
    }

    pub(super) fn stage_history_clear(&mut self) -> Option<u64> {
        let query = self.current_history_query();
        if query.pinned_only {
            return None;
        }
        let scoped = query.has_filters();
        let scoped_count = self.scoped_history_count();
        let pinned_in_view = self.history.iter().filter(|e| e.pinned).count() as i64;
        let affected_count = (scoped_count - pinned_in_view).max(0);
        if affected_count <= 0 {
            return None;
        }
        let max_id = self
            .backend
            .as_ref()
            .and_then(|b| b.storage.cached_history())
            .and_then(|h| h.max_id_watermark())
            .or_else(|| self.history.iter().map(|e| e.id).max());
        self.history_clear_gen = self.history_clear_gen.wrapping_add(1);
        let clear_id = self.history_clear_gen;
        self.history_gen = self.history_gen.wrapping_add(1);
        let prev_history = std::mem::take(&mut self.history);
        let prev_rows = std::mem::take(&mut self.history_rows);
        let prev_selected = self.history_selected.take();
        let prev_has_more = self.history_has_more;
        let prev_detail = self.history_detail.take();
        self.history_detail_error = None;
        self.history_detail_gen += 1;
        let prev_count = self.history_count;
        let prev_match_count = self.history_match_count;

        let mut kept_history = Vec::new();
        let mut kept_rows = Vec::new();
        for (i, entry) in prev_history.iter().enumerate() {
            if entry.pinned {
                kept_history.push(entry.clone());
                if let Some(meta) = prev_rows.get(i) {
                    kept_rows.push(meta.clone());
                }
            }
        }
        if let Some(sel) = prev_selected
            && kept_history.iter().any(|e| e.id == sel)
        {
            self.history_selected = Some(sel);
            self.history_detail = prev_detail.clone();
        } else {
            self.history_selected = kept_history.first().map(|e| e.id);
        }
        self.history = kept_history;
        self.history_rows = kept_rows;
        self.history_has_more = false;
        self.history_list
            .reset_with_uniform_height(self.history_list_item_count(), px(HISTORY_ROW_HEIGHT_HINT));
        self.history_loading_more = false;
        self.history_error = None;
        self.history_count = (prev_count - affected_count).max(0);
        self.history_match_count = pinned_in_view;
        self.pending_history_clear = Some(PendingHistoryClear {
            id: clear_id,
            query,
            max_id,
            scoped,
            affected_count,
            prev_history,
            prev_rows,
            prev_selected,
            prev_detail,
            prev_has_more,
            prev_count,
            prev_match_count,
            prev_query: self.history_query.clone(),
            prev_project: self.history_project.clone(),
            prev_model: self.history_model.clone(),
            prev_style: self.history_style.clone(),
            prev_pinned_only: self.history_pinned_only,
        });
        Some(clear_id)
    }

    pub(super) fn restore_pending_history_clear(&mut self) -> Option<String> {
        let pending = self.pending_history_clear.take()?;
        self.history_gen = self.history_gen.wrapping_add(1);
        self.history = pending.prev_history;
        self.history_rows = pending.prev_rows;
        self.history_selected = pending.prev_selected;
        self.history_detail = pending.prev_detail;
        self.history_detail_error = None;
        self.history_detail_gen += 1;
        self.history_has_more = pending.prev_has_more;
        self.history_list
            .reset_with_uniform_height(self.history_list_item_count(), px(HISTORY_ROW_HEIGHT_HINT));
        self.history_loading_more = false;
        self.history_count = pending.prev_count;
        self.history_match_count = pending.prev_match_count;
        self.history_query = pending.prev_query;
        self.history_project = pending.prev_project;
        self.history_model = pending.prev_model;
        self.history_style = pending.prev_style;
        self.history_pinned_only = pending.prev_pinned_only;
        self.history_error = None;
        Some(self.history_query.clone())
    }

    pub fn undo_pending_history_clear(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let restored = self.restore_pending_history_clear();
        if restored.is_some() {
            self.sync_process_cache(cx);
            if let Some(id) = self.history_selected
                && self.history_detail.as_ref().is_none_or(|e| e.id != id)
            {
                self.select_history(Some(id), cx);
            } else {
                cx.notify();
            }
        }
        restored
    }

    pub(super) fn rollback_pending_history_clear(&mut self, pending: PendingHistoryClear) {
        self.restore_failed_history_clear(pending);
    }

    pub(super) fn apply_committed_history_total(&mut self, total: i64) {
        if let Some(pending) = &mut self.pending_history_clear {
            pending.prev_count = total;
            self.history_count = (total - pending.affected_count).max(0);
        } else {
            self.history_count = total;
            if !self.has_history_filters() {
                self.history_match_count = total;
            }
        }
    }

    pub(super) fn commit_pending_history_clear(&mut self, clear_id: u64, cx: &mut Context<Self>) {
        if self
            .pending_history_clear
            .as_ref()
            .is_none_or(|p| p.id != clear_id)
        {
            return;
        }
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
    }

    /// Confirma no SQLite qualquer limpeza adiada ainda pendente fora da thread de UI.
    /// Retorna `None` se não houver limpeza pendente ou backend carregado.
    pub fn flush_pending_history_clear_async(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let pending = self.pending_history_clear.take()?;
        self.start_pending_history_clear_commit(pending, true, cx)
    }

    pub(super) fn flush_pending_history_clear_with(
        &mut self,
        history: &History,
    ) -> Result<usize, StorageError> {
        let Some(pending) = self.pending_history_clear.take() else {
            return Ok(0);
        };
        match history.clear_matching_up_to(&pending.query, pending.max_id) {
            Ok(deleted) => {
                if let Ok(total) = history.count() {
                    let _ = self.apply_committed_history_clear(&pending, deleted, total);
                } else {
                    self.history_filters_dirty = true;
                    self.history_filters_gen += 1;
                }
                Ok(deleted)
            }
            Err(error) => {
                self.restore_failed_history_clear(pending);
                Err(error)
            }
        }
    }

    // ------------------------------------------------------------------------------------
    // Regras e estruturas
}
