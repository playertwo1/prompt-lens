//! Erro compartilhado por provedores HTTP, CLIs e a cadeia de fallback.

use std::fmt;

/// Códigos do fork (`LlmError.code`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    Timeout,
    Unavailable,
    RateLimited,
    InvalidParams,
    ActionFailed,
    Cancelled,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::Timeout => "timeout",
            ErrorCode::Unavailable => "unavailable",
            ErrorCode::RateLimited => "rate_limited",
            ErrorCode::InvalidParams => "invalid_params",
            ErrorCode::ActionFailed => "action_failed",
            ErrorCode::Cancelled => "cancelled",
        }
    }
}

/// `message` é uma chave i18n (`error.*`); `detail` carrega o texto do provedor/CLI.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmError {
    pub code: ErrorCode,
    pub message: String,
    pub detail: Option<String>,
    pub status: Option<u16>,
    pub retry_after_secs: Option<u64>,
}

impl LlmError {
    pub fn new(code: ErrorCode, message: &str) -> Self {
        Self {
            code,
            message: message.to_string(),
            detail: None,
            status: None,
            retry_after_secs: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        let d = detail.into();
        self.detail = (!d.is_empty()).then_some(d);
        self
    }

    pub fn with_status(mut self, status: u16) -> Self {
        self.status = Some(status);
        self
    }

    pub fn with_retry_after_secs(mut self, secs: u64) -> Self {
        self.retry_after_secs = (secs > 0).then_some(secs);
        self
    }

    /// Transitório = vale tentar o próximo modelo da cadeia (`isTransient` do fork).
    pub fn is_transient(&self) -> bool {
        matches!(
            self.code,
            ErrorCode::Timeout | ErrorCode::Unavailable | ErrorCode::RateLimited
        ) || self.status.is_some_and(|s| s >= 500 || s == 408)
    }
}

impl fmt::Display for LlmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Some(d) => write!(f, "{}: {d}", self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

impl std::error::Error for LlmError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_classification_matches_fork() {
        for code in [
            ErrorCode::Timeout,
            ErrorCode::Unavailable,
            ErrorCode::RateLimited,
        ] {
            assert!(LlmError::new(code, "x").is_transient(), "{code:?}");
        }
        assert!(!LlmError::new(ErrorCode::ActionFailed, "x").is_transient());
        assert!(!LlmError::new(ErrorCode::InvalidParams, "x").is_transient());
        assert!(
            LlmError::new(ErrorCode::ActionFailed, "x")
                .with_status(503)
                .is_transient()
        );
        assert!(
            LlmError::new(ErrorCode::ActionFailed, "x")
                .with_status(408)
                .is_transient()
        );
        assert!(
            !LlmError::new(ErrorCode::ActionFailed, "x")
                .with_status(401)
                .is_transient()
        );
    }

    #[test]
    fn display_includes_detail() {
        let e = LlmError::new(ErrorCode::ActionFailed, "error.cli_failed").with_detail("boom");
        assert_eq!(e.to_string(), "error.cli_failed: boom");
    }
}
