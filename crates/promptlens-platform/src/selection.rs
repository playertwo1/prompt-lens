//! Política portável de captura de seleção (UI Automation primeiro, fallback `Ctrl+C` limitado).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Orçamento máximo de tempo de parede para captura de seleção no caminho de abertura da barra
/// flutuante (mantendo a abertura total abaixo do orçamento de 150 ms).
pub const SELECTION_CAPTURE_OPEN_BUDGET: Duration = Duration::from_millis(85);

/// Intervalo de polling usado pelo fallback `Ctrl+C` para detectar liberação de teclas e atualização
/// da área de transferência sem desperdiçar ticks de sleep.
pub const FALLBACK_POLL_INTERVAL: Duration = Duration::from_millis(3);

/// Orçamento mínimo restante necessário antes de disparar `SendInput` (`Ctrl+C`) para que haja
/// tempo seguro de observar e restaurar a área de transferência.
pub const FALLBACK_MIN_SEND_INPUT_BUDGET: Duration = Duration::from_millis(35);

/// Janela curta de limpeza em background para restaurar o snapshot do clipboard caso o prazo de
/// abertura expire depois que `SendInput` já foi enviado.
pub const FALLBACK_CLIPBOARD_RESTORE_GRACE: Duration = Duration::from_millis(200);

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

/// Retorna o tempo restante até `deadline`, ou `Duration::ZERO` se o prazo já expirou.
pub fn remaining_budget(now: Instant, deadline: Instant) -> Duration {
    deadline.saturating_duration_since(now)
}

/// Retorna `true` quando há orçamento suficiente antes de `deadline` para disparar `SendInput`
/// e observar/restaurar a área de transferência com segurança.
pub fn has_send_input_budget(now: Instant, deadline: Instant) -> bool {
    remaining_budget(now, deadline) >= FALLBACK_MIN_SEND_INPUT_BUDGET
}

/// Decide o resultado da captura a partir do retorno da UI Automation e só aciona o fallback
/// (`Ctrl+C`) quando a UIA não suporta o controle e ainda há orçamento antes de `deadline`.
///
/// Quando `query_uia` confirma `UiaSelectionOutcome::Empty`, retorna `None` imediatamente sem
/// invocar `run_fallback` nem dormir.
pub fn capture_selection_with_fallback<FUia, FFallback>(
    cancelled: &AtomicBool,
    deadline: Instant,
    query_uia: FUia,
    run_fallback: FFallback,
) -> Option<String>
where
    FUia: FnOnce() -> UiaSelectionOutcome,
    FFallback: FnOnce(&AtomicBool, Instant) -> Option<String>,
{
    if cancelled.load(Ordering::Relaxed) || Instant::now() >= deadline {
        return None;
    }
    let outcome = query_uia();
    if cancelled.load(Ordering::Relaxed) {
        return None;
    }
    match outcome {
        UiaSelectionOutcome::Selected(text) => normalize_selected_text(&text),
        UiaSelectionOutcome::Empty => None,
        UiaSelectionOutcome::Unsupported => {
            if Instant::now() >= deadline {
                return None;
            }
            run_fallback(cancelled, deadline)
        }
    }
}

/// Aguarda `condition` ficar verdadeira até `deadline`, interrompendo imediatamente se
/// `cancelled` for sinalizado ou se o prazo expirar. Limita cada espera ao tempo restante.
pub fn poll_until_or_cancel_before(
    deadline: Instant,
    interval: Duration,
    cancelled: &AtomicBool,
    mut condition: impl FnMut() -> bool,
    mut sleep: impl FnMut(Duration),
) -> bool {
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return false;
        }
        if condition() {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        let remaining = deadline.saturating_duration_since(now);
        sleep(interval.min(remaining));
    }
}

/// Aguarda `condition` ficar verdadeira dentro de `timeout`, interrompendo imediatamente se
/// `cancelled` for sinalizado.
pub fn poll_until_or_cancel(
    timeout: Duration,
    interval: Duration,
    cancelled: &AtomicBool,
    condition: impl FnMut() -> bool,
    sleep: impl FnMut(Duration),
) -> bool {
    poll_until_or_cancel_before(
        Instant::now() + timeout,
        interval,
        cancelled,
        condition,
        sleep,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_uia_selection_returns_none_without_running_fallback_or_sleeping() {
        let cancel = AtomicBool::new(false);
        let mut fallback_called = false;
        let started = Instant::now();
        let deadline = started + SELECTION_CAPTURE_OPEN_BUDGET;

        let result = capture_selection_with_fallback(
            &cancel,
            deadline,
            || UiaSelectionOutcome::Empty,
            |_, _| {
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
        let deadline = Instant::now() + SELECTION_CAPTURE_OPEN_BUDGET;

        let result = capture_selection_with_fallback(
            &cancel,
            deadline,
            || UiaSelectionOutcome::Selected("hello prompt".into()),
            |_, _| {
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
        let deadline = Instant::now() + SELECTION_CAPTURE_OPEN_BUDGET;

        let result = capture_selection_with_fallback(
            &cancel,
            deadline,
            || UiaSelectionOutcome::Selected("   \r\n\t ".into()),
            |_, _| {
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
        let deadline = Instant::now() + SELECTION_CAPTURE_OPEN_BUDGET;
        let mut observed_deadline = None;

        let result = capture_selection_with_fallback(
            &cancel,
            deadline,
            || UiaSelectionOutcome::Unsupported,
            |_, dl| {
                fallback_called = true;
                observed_deadline = Some(dl);
                Some("from ctrl+c".into())
            },
        );

        assert!(fallback_called);
        assert_eq!(observed_deadline, Some(deadline));
        assert_eq!(result.as_deref(), Some("from ctrl+c"));
    }

    #[test]
    fn cancelled_before_or_after_uia_skips_fallback() {
        let cancel = AtomicBool::new(true);
        let mut uia_called = false;
        let mut fallback_called = false;
        let deadline = Instant::now() + SELECTION_CAPTURE_OPEN_BUDGET;

        let result = capture_selection_with_fallback(
            &cancel,
            deadline,
            || {
                uia_called = true;
                UiaSelectionOutcome::Unsupported
            },
            |_, _| {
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
            deadline,
            || {
                cancel_mid.store(true, Ordering::Relaxed);
                UiaSelectionOutcome::Unsupported
            },
            |_, _| {
                fallback_mid = true;
                Some("should not run".into())
            },
        );

        assert_eq!(result_mid, None);
        assert!(!fallback_mid);
    }

    #[test]
    fn exhausted_deadline_skips_uia_and_fallback() {
        let cancel = AtomicBool::new(false);
        let mut uia_called = false;
        let mut fallback_called = false;
        let expired = Instant::now() - Duration::from_millis(1);

        let result = capture_selection_with_fallback(
            &cancel,
            expired,
            || {
                uia_called = true;
                UiaSelectionOutcome::Unsupported
            },
            |_, _| {
                fallback_called = true;
                Some("should not run".into())
            },
        );

        assert_eq!(result, None);
        assert!(!uia_called);
        assert!(!fallback_called);
    }

    #[test]
    fn deadline_exhausted_during_uia_skips_fallback_regression() {
        let cancel = AtomicBool::new(false);
        let mut fallback_called = false;
        let started = Instant::now();
        let deadline = started + Duration::from_millis(15);

        let result = capture_selection_with_fallback(
            &cancel,
            deadline,
            || {
                std::thread::sleep(Duration::from_millis(25));
                UiaSelectionOutcome::Unsupported
            },
            |_, _| {
                fallback_called = true;
                std::thread::sleep(Duration::from_millis(350));
                Some("unbounded fallback".into())
            },
        );

        assert_eq!(result, None);
        assert!(
            !fallback_called,
            "fallback must be skipped once the open-path deadline is exhausted"
        );
        assert!(
            started.elapsed() < Duration::from_millis(150),
            "capture must not stall past the open budget when deadline expires"
        );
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

    #[test]
    fn poll_until_or_cancel_stops_at_deadline_and_clamps_sleep() {
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let timeout = Duration::from_millis(25);
        let mut max_sleep = Duration::ZERO;

        let ok = poll_until_or_cancel(
            timeout,
            Duration::from_millis(100),
            &cancel,
            || false,
            |d| {
                max_sleep = max_sleep.max(d);
                std::thread::sleep(d);
            },
        );

        assert!(!ok);
        assert!(
            max_sleep <= timeout,
            "sleep duration ({max_sleep:?}) must be clamped to remaining deadline ({timeout:?})"
        );
        assert!(
            started.elapsed() < Duration::from_millis(100),
            "poll_until_or_cancel must stop once deadline expires"
        );
    }

    #[test]
    fn send_input_budget_guard_requires_minimum_remaining_budget() {
        let now = Instant::now();
        assert!(!has_send_input_budget(
            now,
            now + FALLBACK_MIN_SEND_INPUT_BUDGET - Duration::from_millis(1),
        ));
        assert!(has_send_input_budget(
            now,
            now + FALLBACK_MIN_SEND_INPUT_BUDGET,
        ));
        assert!(has_send_input_budget(
            now,
            now + SELECTION_CAPTURE_OPEN_BUDGET,
        ));
        assert_eq!(
            remaining_budget(now + Duration::from_millis(10), now),
            Duration::ZERO
        );
    }
}
