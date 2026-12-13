//! Política portável de captura de seleção (UI Automation primeiro, fallback `Ctrl+C` limitado).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Resultado da consulta de seleção via Windows UI Automation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiaSelectionOutcome {
    /// O controle focado suporta seleção de texto e retornou texto selecionado.
    Selected(String),
    /// O controle focado suporta seleção de texto e confirmou que não há nada selecionado.
    Empty,
    /// UI Automation não conseguiu determinar a seleção (padrão ausente, erro COM ou controle legado).
    Unsupported,
}

/// Normaliza texto selecionado: descarta strings vazias ou só com espaços.
pub fn normalize_selected_text(text: &str) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.to_string())
}

/// Decide o resultado da captura a partir do retorno da UI Automation e só aciona o fallback
/// (`Ctrl+C`) quando a UIA não suporta o controle.
///
/// Quando `query_uia` confirma `UiaSelectionOutcome::Empty`, retorna `None` imediatamente sem
/// invocar `run_fallback` nem dormir.
pub fn capture_selection_with_fallback<FUia, FFallback>(
    cancelled: &AtomicBool,
    query_uia: FUia,
    run_fallback: FFallback,
) -> Option<String>
where
    FUia: FnOnce() -> UiaSelectionOutcome,
    FFallback: FnOnce(&AtomicBool) -> Option<String>,
{
    if cancelled.load(Ordering::Relaxed) {
        return None;
    }
    let outcome = query_uia();
    if cancelled.load(Ordering::Relaxed) {
        return None;
    }
    match outcome {
        UiaSelectionOutcome::Selected(text) => normalize_selected_text(&text),
        UiaSelectionOutcome::Empty => None,
        UiaSelectionOutcome::Unsupported => run_fallback(cancelled),
    }
}

/// Aguarda `condition` ficar verdadeira dentro de `timeout`, interrompendo imediatamente se
/// `cancelled` for sinalizado.
pub fn poll_until_or_cancel(
    timeout: Duration,
    interval: Duration,
    cancelled: &AtomicBool,
    mut condition: impl FnMut() -> bool,
    mut sleep: impl FnMut(Duration),
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return false;
        }
        if condition() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        sleep(interval);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_uia_selection_returns_none_without_running_fallback_or_sleeping() {
        let cancel = AtomicBool::new(false);
        let mut fallback_called = false;
        let started = Instant::now();

        let result = capture_selection_with_fallback(
            &cancel,
            || UiaSelectionOutcome::Empty,
            |_| {
                fallback_called = true;
                std::thread::sleep(Duration::from_millis(350));
                Some("unexpected".into())
            },
        );

        assert_eq!(result, None);
        assert!(
            !fallback_called,
            "empty UIA selection must not fall through to Ctrl+C fallback"
        );
        assert!(
            started.elapsed() < Duration::from_millis(50),
            "empty UIA selection must return immediately without sleeping"
        );
    }

    #[test]
    fn non_empty_uia_selection_returns_text_without_running_fallback() {
        let cancel = AtomicBool::new(false);
        let mut fallback_called = false;

        let result = capture_selection_with_fallback(
            &cancel,
            || UiaSelectionOutcome::Selected("hello prompt".into()),
            |_| {
                fallback_called = true;
                Some("fallback".into())
            },
        );

        assert_eq!(result.as_deref(), Some("hello prompt"));
        assert!(!fallback_called);
    }

    #[test]
    fn whitespace_only_uia_selection_returns_none_without_fallback() {
        let cancel = AtomicBool::new(false);
        let mut fallback_called = false;

        let result = capture_selection_with_fallback(
            &cancel,
            || UiaSelectionOutcome::Selected("   \r\n\t ".into()),
            |_| {
                fallback_called = true;
                Some("fallback".into())
            },
        );

        assert_eq!(result, None);
        assert!(!fallback_called);
    }

    #[test]
    fn unsupported_uia_runs_bounded_fallback() {
        let cancel = AtomicBool::new(false);
        let mut fallback_called = false;

        let result = capture_selection_with_fallback(
            &cancel,
            || UiaSelectionOutcome::Unsupported,
            |_| {
                fallback_called = true;
                Some("from ctrl+c".into())
            },
        );

        assert!(fallback_called);
        assert_eq!(result.as_deref(), Some("from ctrl+c"));
    }

    #[test]
    fn cancelled_before_or_after_uia_skips_fallback() {
        let cancel = AtomicBool::new(true);
        let mut uia_called = false;
        let mut fallback_called = false;

        let result = capture_selection_with_fallback(
            &cancel,
            || {
                uia_called = true;
                UiaSelectionOutcome::Unsupported
            },
            |_| {
                fallback_called = true;
                Some("should not run".into())
            },
        );

        assert_eq!(result, None);
        assert!(!uia_called);
        assert!(!fallback_called);

        let cancel_mid = AtomicBool::new(false);
        let mut fallback_mid = false;
        let result_mid = capture_selection_with_fallback(
            &cancel_mid,
            || {
                cancel_mid.store(true, Ordering::Relaxed);
                UiaSelectionOutcome::Unsupported
            },
            |_| {
                fallback_mid = true;
                Some("should not run".into())
            },
        );

        assert_eq!(result_mid, None);
        assert!(!fallback_mid);
    }

    #[test]
    fn poll_until_or_cancel_aborts_immediately_on_cancel() {
        let cancel = AtomicBool::new(false);
        let mut sleeps = 0;

        let ok = poll_until_or_cancel(
            Duration::from_millis(350),
            Duration::from_millis(10),
            &cancel,
            || false,
            |_| {
                sleeps += 1;
                if sleeps == 2 {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
        );

        assert!(!ok);
        assert_eq!(sleeps, 2);
    }

    #[test]
    fn poll_until_or_cancel_returns_true_when_condition_met() {
        let cancel = AtomicBool::new(false);
        let mut checks = 0;
        let mut sleeps = 0;

        let ok = poll_until_or_cancel(
            Duration::from_millis(350),
            Duration::from_millis(10),
            &cancel,
            || {
                checks += 1;
                checks >= 3
            },
            |_| sleeps += 1,
        );

        assert!(ok);
        assert_eq!(checks, 3);
        assert_eq!(sleeps, 2);
    }
}
