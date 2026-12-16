use super::*;

impl AppState {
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

    pub(super) fn entry_matches_pending_clear(
        entry: &EntrySummary,
        pending: &PendingHistoryClear,
        prev_ids: &HashSet<i64>,
    ) -> bool {
        if entry.pinned
            || pending.query.pinned_only
            || pending.max_id.is_some_and(|max_id| entry.id > max_id)
        {
            return false;
        }
        if !pending.scoped || prev_ids.contains(&entry.id) {
            return true;
        }
        if pending.query.text.is_some() {
            return false;
        }
        let project_ok = pending
            .query
            .project
            .as_deref()
            .is_none_or(|p| entry.project.as_deref() == Some(p));
        let model_ok = pending
            .query
            .model
            .as_deref()
            .is_none_or(|m| entry.model == m);
        let style_ok = pending
            .query
            .style
            .as_deref()
            .is_none_or(|s| entry.style == s);
        project_ok && model_ok && style_ok
    }

    pub(super) fn apply_committed_history_clear(
        &mut self,
        pending: &PendingHistoryClear,
        deleted: usize,
        total: i64,
    ) -> CommittedHistoryClearEffects {
        self.apply_committed_history_total(total);
        self.history_filters_dirty = true;
        self.history_filters_gen += 1;

        if deleted == 0 || self.history.is_empty() {
            return CommittedHistoryClearEffects {
                needs_refresh: false,
                needs_detail: None,
            };
        }

        let prev_ids: HashSet<i64> = pending.prev_history.iter().map(|e| e.id).collect();
        let prev_selected = self.history_selected;
        let mut kept_entries = Vec::with_capacity(self.history.len());
        let mut kept_rows = Vec::with_capacity(self.history_rows.len());
        let mut removed_count = 0usize;

        for (idx, entry) in std::mem::take(&mut self.history).into_iter().enumerate() {
            let row = self.history_rows.get(idx).cloned();
            if Self::entry_matches_pending_clear(&entry, pending, &prev_ids) {
                removed_count += 1;
            } else {
                kept_entries.push(entry);
                if let Some(meta) = row {
                    kept_rows.push(meta);
                }
            }
        }

        if removed_count > 0 {
            if kept_rows.len() == kept_entries.len() {
                self.history = kept_entries;
                self.history_rows = kept_rows;
                if self.history.is_empty() {
                    self.history_has_more = false;
                }
                self.history_list.reset_with_uniform_height(
                    self.history_list_item_count(),
                    px(HISTORY_ROW_HEIGHT_HINT),
                );
            } else {
                let has_more = !kept_entries.is_empty() && self.history_has_more;
                self.replace_history_page(kept_entries, has_more);
            }
            if self.has_history_filters() {
                self.history_match_count = (self.history_match_count - removed_count as i64).max(0);
            }
        } else {
            self.history = kept_entries;
        }

        let mut selection_changed = false;
        if self
            .history_selected
            .is_some_and(|id| !self.history.iter().any(|e| e.id == id))
        {
            self.history_selected = self.history.first().map(|e| e.id);
            selection_changed = self.history_selected != prev_selected;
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

        let needs_refresh = pending.query.text.is_some() && !self.history.is_empty();
        let needs_detail = if !needs_refresh && selection_changed {
            self.history_selected
                .filter(|&id| self.history_detail.as_ref().is_none_or(|e| e.id != id))
        } else {
            None
        };

        CommittedHistoryClearEffects {
            needs_refresh,
            needs_detail,
        }
    }

    pub(super) fn restore_failed_history_clear(&mut self, pending: PendingHistoryClear) {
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
    }

    pub(super) fn start_pending_history_clear_commit(
        &mut self,
        pending: PendingHistoryClear,
        reconcile_in_memory: bool,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        self.history_filters_dirty = true;
        self.history_filters_gen += 1;
        let Some(backend) = self.backend.clone() else {
            cx.notify();
            return None;
        };
        let prev_barrier = self.inflight_history_clear.clone();
        let barrier = HistoryClearBarrier::new();
        self.inflight_history_clear = Some(barrier.clone());
        let bg_barrier = barrier.clone();
        let query = pending.query.clone();
        let max_id = pending.max_id;
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let guard = HistoryClearGuard::new(bg_barrier);
                    if let Some(prev) = prev_barrier {
                        let _ = prev.wait();
                    }
                    let res = (|| {
                        let h = backend.storage.history()?;
                        let deleted = h.clear_matching_up_to(&query, max_id)?;
                        let total = h.count()?;
                        Ok::<_, StorageError>((deleted, total))
                    })();
                    guard.complete(res.is_ok());
                    res
                })
                .await;
            let committed_total = result.as_ref().ok().map(|(_, total)| *total);
            let error_msg = result.as_ref().err().map(ToString::to_string);
            let updated = this.update(cx, |state, cx| {
                if state
                    .inflight_history_clear
                    .as_ref()
                    .is_some_and(|cur| cur.ptr_eq(&barrier))
                {
                    state.inflight_history_clear = None;
                }
                match result {
                    Ok((deleted, total)) => {
                        if reconcile_in_memory {
                            let effects =
                                state.apply_committed_history_clear(&pending, deleted, total);
                            state.sync_process_cache(cx);
                            if effects.needs_refresh {
                                state.search_history(cx);
                                return;
                            }
                            if let Some(next_id) = effects.needs_detail {
                                state.select_history(Some(next_id), cx);
                                return;
                            }
                        } else {
                            state.apply_committed_history_total(total);
                            state.history_filters_dirty = true;
                            state.history_filters_gen += 1;
                            state.sync_process_cache(cx);
                        }
                    }
                    Err(error) => {
                        if state.pending_history_clear.is_none() {
                            state.restore_failed_history_clear(pending);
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

    pub(super) fn flush_pending_history_clear_and_sync(&mut self, cx: &mut Context<Self>) {
        if self.pending_history_clear.is_none() {
            return;
        }
        match self.flush_pending_history_clear() {
            Ok(_) => {
                self.sync_process_cache(cx);
                cx.notify();
            }
            Err(error) => {
                self.sync_process_cache(cx);
                self.report_save(Err(error.into()), cx);
            }
        }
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
}
