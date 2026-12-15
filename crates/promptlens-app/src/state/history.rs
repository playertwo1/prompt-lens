use super::*;
use crate::cache::{mutate_cached_snapshot, track_history_clear_flush};
use crate::i18n::L;
use gpui::{Context, SharedString, Task, px};
use promptlens_core::storage::StorageError;
use promptlens_core::storage::history::{Entry, EntrySummary, History, Query};
use std::time::Duration;

impl AppState {
    // ------------------------------------------------------------------------------------
    // Histórico
    // ------------------------------------------------------------------------------------

    pub const HISTORY_PAGE_SIZE: usize = 100;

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
            (self.history.last().map(|e| (e.created_ms, e.id)), 0)
        };
        Query {
            text,
            project: self.history_project.clone(),
            model: self.history_model.clone(),
            before,
            limit: Self::HISTORY_PAGE_SIZE + 1,
            offset,
        }
    }

    pub(super) fn apply_history_detail_for_gen(&mut self, generation: u64, entry: Entry) -> bool {
        if self.history_detail_gen != generation || self.history_selected != Some(entry.id) {
            return false;
        }
        self.history_detail = Some(entry);
        true
    }

    pub(super) fn load_history_detail(
        &mut self,
        id: i64,
        reuse_in_composer: bool,
        cx: &mut Context<Self>,
    ) {
        self.history_selected = Some(id);
        self.history_detail_gen += 1;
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
        cx.notify();
        self.run_bg(
            cx,
            move |b| {
                b.storage
                    .history()
                    .and_then(|h| h.get(id))
                    .map_err(|e| e.to_string())
            },
            move |state, result, cx| {
                if let Ok(entry) = result {
                    let text = reuse_in_composer.then(|| entry.original.clone());
                    if state.apply_history_detail_for_gen(generation, entry)
                        && let Some(text) = text
                    {
                        state.tab = Tab::Improve;
                        cx.emit(StateEvent::SetComposer(text));
                    }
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
                if let Some((projects, models)) = page.filters {
                    self.history_projects = projects;
                    self.history_models = models;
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
                    self.history_detail_gen += 1;
                }
            }
            Err(error) => {
                self.replace_history_page(Vec::new(), false);
                self.history_selected = None;
                self.history_detail = None;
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
        self.history_gen += 1;
        let generation = self.history_gen;
        self.spawn_history_search(generation, None, cx);
    }

    pub fn search_history_debounced(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn spawn_history_search(
        &mut self,
        generation: u64,
        delay: Option<Duration>,
        cx: &mut Context<Self>,
    ) {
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
                    let history = backend.storage.history().map_err(|e| e.to_string())?;
                    let list = history
                        .search_summaries(&query)
                        .map_err(|e| e.to_string())?;
                    let total = history.count().map_err(|e| e.to_string())?;
                    let matched = if query.has_filters() {
                        history.count_matching(&query).map_err(|e| e.to_string())?
                    } else {
                        total
                    };
                    let filters = if fetch_filters {
                        let projects = history.projects().unwrap_or_default();
                        let models = history.models().unwrap_or_default();
                        Some((projects, models))
                    } else {
                        None
                    };
                    Ok::<_, String>(HistorySearchPage {
                        entries: list,
                        total_count: total,
                        matched_count: matched,
                        filters,
                    })
                })
                .await;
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
        if self.history_loading_more || !self.history_has_more {
            return;
        }
        let generation = self.history_gen;
        self.history_loading_more = true;
        let query = self.next_history_page_query();
        cx.notify();
        self.run_bg(
            cx,
            move |b| {
                let history = b.storage.history().map_err(|e| e.to_string())?;
                history.search_summaries(&query).map_err(|e| e.to_string())
            },
            move |state, result, cx| {
                if state.apply_history_load_more_result(generation, result) {
                    cx.notify();
                }
            },
        );
    }

    pub fn delete_history(&mut self, id: i64, cx: &mut Context<Self>) {
        let pending_clear = self.pending_history_clear.take();
        let pending_query = pending_clear.as_ref().map(|p| p.query.clone());
        let had_pending_clear = pending_clear.is_some();
        let removed = self.remove_history_entry(id);
        let prev_selected = self.history_selected;
        let prev_detail = self.history_detail.clone();
        if self.history_selected == Some(id) {
            let next = self.history.first().map(|e| e.id);
            self.select_history(next, cx);
        } else if self.history_detail.as_ref().is_some_and(|e| e.id == id) {
            self.history_detail = None;
            self.history_detail_gen += 1;
        }
        let Some(backend) = self.backend.clone() else {
            cx.notify();
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            let (clear_result, delete_result, total_after) = cx
                .background_executor()
                .spawn(async move {
                    let history = match backend.storage.history() {
                        Ok(h) => h,
                        Err(error) => {
                            let clear_err = pending_query.map(|_| {
                                Err(StorageError::Io(std::io::Error::other(error.to_string())))
                            });
                            return (clear_err, Err(error), None);
                        }
                    };
                    let clear_result =
                        pending_query.map(|query| history.clear_matching(&query).map(|_| ()));
                    let delete_result = history.delete(id);
                    let total_after = if clear_result.as_ref().is_some_and(Result::is_ok) {
                        history.count().ok()
                    } else {
                        None
                    };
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
        let scoped = query.has_filters();
        let affected_count = self.scoped_history_count();
        if affected_count <= 0 {
            return None;
        }
        self.history_clear_gen = self.history_clear_gen.wrapping_add(1);
        let clear_id = self.history_clear_gen;
        self.history_gen = self.history_gen.wrapping_add(1);
        let prev_history = std::mem::take(&mut self.history);
        let prev_rows = std::mem::take(&mut self.history_rows);
        let prev_selected = self.history_selected.take();
        let prev_has_more = self.history_has_more;
        let prev_detail = self.history_detail.take();
        self.history_detail_gen += 1;
        let prev_count = self.history_count;
        let prev_match_count = self.history_match_count;
        self.history_has_more = false;
        self.history_list
            .reset_with_uniform_height(0, px(HISTORY_ROW_HEIGHT_HINT));
        self.history_loading_more = false;
        self.history_error = None;
        self.history_count = (prev_count - affected_count).max(0);
        self.history_match_count = 0;
        self.pending_history_clear = Some(PendingHistoryClear {
            id: clear_id,
            query,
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
        self.history_error = None;
        Some(self.history_query.clone())
    }

    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
        let Some(clear_id) = self.stage_history_clear() else {
            cx.notify();
            return;
        };
        self.sync_process_cache(cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(HISTORY_CLEAR_UNDO_SECS))
                .await;
            let _ = this.update(cx, |state, cx| {
                state.commit_pending_history_clear(clear_id, cx);
            });
        })
        .detach();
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
        self.history = pending.prev_history;
        self.history_rows = pending.prev_rows;
        self.history_selected = pending.prev_selected;
        self.history_detail = pending.prev_detail;
        self.history_detail_gen += 1;
        self.history_has_more = pending.prev_has_more;
        self.history_list
            .reset_with_uniform_height(self.history_list_item_count(), px(HISTORY_ROW_HEIGHT_HINT));
        self.history_count = pending.prev_count;
        self.history_match_count = pending.prev_match_count;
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
        let Some(backend) = self.backend.clone() else {
            cx.notify();
            return None;
        };
        let query = pending.query.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let h = backend.storage.history()?;
                    let deleted = h.clear_matching(&query)?;
                    let total = h.count()?;
                    Ok::<_, StorageError>((deleted, total))
                })
                .await;
            let committed_total = result.as_ref().ok().map(|(_, total)| *total);
            let error_msg = result.as_ref().err().map(ToString::to_string);
            let updated = this.update(cx, |state, cx| {
                match result {
                    Ok((_, total)) => {
                        state.apply_committed_history_total(total);
                        state.history_filters_dirty = true;
                        state.history_filters_gen += 1;
                        state.sync_process_cache(cx);
                    }
                    Err(error) => {
                        if state.pending_history_clear.is_none() {
                            state.rollback_pending_history_clear(pending);
                            state.sync_process_cache(cx);
                        }
                        state.report_save(Err(error.into()), cx);
                    }
                }
                cx.notify();
            });
            if updated.is_err() {
                if let Some(total) = committed_total {
                    cx.update(|cx| {
                        mutate_cached_snapshot(cx, |snap| {
                            snap.history_count = total;
                        });
                    });
                } else if let Some(error) = error_msg {
                    eprintln!("PromptLens: failed to flush pending history clear: {error}");
                }
            }
        });
        cx.notify();
        Some(task)
    }

    /// Confirma no SQLite qualquer limpeza adiada ainda pendente (idempotente).
    pub fn flush_pending_history_clear(&mut self) -> Result<usize, StorageError> {
        if self.pending_history_clear.is_none() {
            return Ok(0);
        }
        let Some(backend) = self.backend.clone() else {
            self.pending_history_clear = None;
            return Ok(0);
        };
        let history = backend.storage.history()?;
        self.flush_pending_history_clear_with(&history)
    }

    pub(super) fn flush_pending_history_clear_with(
        &mut self,
        history: &History,
    ) -> Result<usize, StorageError> {
        let Some(pending) = self.pending_history_clear.take() else {
            return Ok(0);
        };
        match history.clear_matching(&pending.query) {
            Ok(deleted) => {
                if let Ok(total) = history.count() {
                    self.history_count = total;
                    if !self.has_history_filters() {
                        self.history_match_count = total;
                    }
                }
                self.history_filters_dirty = true;
                self.history_filters_gen += 1;
                Ok(deleted)
            }
            Err(error) => {
                self.rollback_pending_history_clear(pending);
                Err(error)
            }
        }
    }
}
