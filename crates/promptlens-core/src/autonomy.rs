/// Autonomy mode for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutonomyMode {
    /// Requires explicit user confirmation for every tool/action.
    #[default]
    Supervised,
    /// Automates only `ReadAuthorized`; all other actions require approval.
    Moderate,
    /// Automates `ReadAuthorized` and `ReversibleLocalTask`; `WriteFile`,
    /// `ExternalSend`, and `ExecuteCommand` always require one-shot approval.
    Advanced,
}

#[cfg(test)]
mod tests {
    use super::AutonomyMode;

    #[test]
    fn default_mode_is_supervised() {
        assert_eq!(AutonomyMode::default(), AutonomyMode::Supervised);
    }

    #[test]
    fn variants_are_distinct_and_copy() {
        let supervised = AutonomyMode::Supervised;
        let moderate = AutonomyMode::Moderate;
        let advanced = AutonomyMode::Advanced;
        let copied = moderate;

        assert_eq!(copied, AutonomyMode::Moderate);
        assert_ne!(supervised, moderate);
        assert_ne!(moderate, advanced);
        assert_ne!(supervised, advanced);
    }
}
