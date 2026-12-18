use std::fmt;
use std::sync::Mutex;

/// Supported model/account providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderKind {
    Codex,
    ClaudeCli,
    AgyCli,
    ApiKey,
    LocalModel,
}

/// Lifecycle and availability status of a registered account profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccountStatus {
    Ready,
    Revoked,
    Paused,
    UnverifiedCli,
}

/// A provider account profile without storing raw CLI tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountProfile {
    pub id: String,
    pub provider: ProviderKind,
    pub alias: String,
    pub verified_identity: Option<String>,
    pub organization_id: Option<String>,
    pub status: AccountStatus,
    pub is_cli: bool,
}

/// Errors returned by [`AccountRegistry`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountError {
    NotFound(String),
    Revoked(String),
    Paused(String),
    UnverifiedCliSwitch(String),
    LockPoisoned,
}

impl fmt::Display for AccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "account not found: {id}"),
            Self::Revoked(id) => write!(f, "account is revoked: {id}"),
            Self::Paused(id) => write!(f, "account is paused: {id}"),
            Self::UnverifiedCliSwitch(id) => {
                write!(
                    f,
                    "cannot switch to CLI account without verified identity: {id}"
                )
            }
            Self::LockPoisoned => write!(f, "account registry lock poisoned"),
        }
    }
}

impl std::error::Error for AccountError {}

/// Thread-safe registry for managing multiple account profiles per provider.
#[derive(Debug, Default)]
pub struct AccountRegistry {
    profiles: Mutex<Vec<AccountProfile>>,
}

impl AccountRegistry {
    /// Creates an empty [`AccountRegistry`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            profiles: Mutex::new(Vec::new()),
        }
    }

    /// Registers an account profile without extracting CLI tokens.
    ///
    /// If another profile for the same provider already has the same
    /// `verified_identity` (`Some(...)`), that profile is updated in place
    /// instead of creating a duplicate entry.
    pub fn register(&self, mut profile: AccountProfile) -> Result<AccountProfile, AccountError> {
        if profile.is_cli && profile.verified_identity.is_none() {
            profile.status = AccountStatus::UnverifiedCli;
        }

        let mut profiles = self
            .profiles
            .lock()
            .map_err(|_| AccountError::LockPoisoned)?;

        if let Some(identity) = profile.verified_identity.as_deref()
            && let Some(existing) = profiles.iter_mut().find(|existing| {
                existing.provider == profile.provider
                    && existing.verified_identity.as_deref() == Some(identity)
            })
        {
            existing.alias = profile.alias;
            existing.organization_id = profile.organization_id;
            existing.status = profile.status;
            existing.is_cli = profile.is_cli;
            return Ok(existing.clone());
        }

        if let Some(existing) = profiles
            .iter_mut()
            .find(|existing| existing.id == profile.id)
        {
            *existing = profile.clone();
            return Ok(profile);
        }

        profiles.push(profile.clone());
        Ok(profile)
    }

    /// Marks only `account_id` as [`AccountStatus::Revoked`], leaving all other accounts intact.
    pub fn revoke(&self, account_id: &str) -> Result<(), AccountError> {
        let mut profiles = self
            .profiles
            .lock()
            .map_err(|_| AccountError::LockPoisoned)?;
        let Some(profile) = profiles.iter_mut().find(|profile| profile.id == account_id) else {
            return Err(AccountError::NotFound(account_id.to_owned()));
        };
        profile.status = AccountStatus::Revoked;
        Ok(())
    }

    /// Switches from `from_id` to `to_id`, blocking revoked, paused, or unverified CLI targets.
    pub fn switch_account(
        &self,
        from_id: &str,
        to_id: &str,
    ) -> Result<AccountProfile, AccountError> {
        let profiles = self
            .profiles
            .lock()
            .map_err(|_| AccountError::LockPoisoned)?;

        if !profiles.iter().any(|profile| profile.id == from_id) {
            return Err(AccountError::NotFound(from_id.to_owned()));
        }

        let Some(target) = profiles.iter().find(|profile| profile.id == to_id) else {
            return Err(AccountError::NotFound(to_id.to_owned()));
        };

        if target.status == AccountStatus::Revoked {
            return Err(AccountError::Revoked(target.id.clone()));
        }

        if target.status == AccountStatus::Paused {
            return Err(AccountError::Paused(target.id.clone()));
        }

        if target.is_cli
            && (target.verified_identity.is_none() || target.status == AccountStatus::UnverifiedCli)
        {
            return Err(AccountError::UnverifiedCliSwitch(target.id.clone()));
        }

        Ok(target.clone())
    }

    /// Returns a cloned profile by `account_id`, if present.
    pub fn get(&self, account_id: &str) -> Result<Option<AccountProfile>, AccountError> {
        let profiles = self
            .profiles
            .lock()
            .map_err(|_| AccountError::LockPoisoned)?;
        Ok(profiles
            .iter()
            .find(|profile| profile.id == account_id)
            .cloned())
    }

    /// Lists all profiles registered for `provider`.
    pub fn list_by_provider(
        &self,
        provider: ProviderKind,
    ) -> Result<Vec<AccountProfile>, AccountError> {
        let profiles = self
            .profiles
            .lock()
            .map_err(|_| AccountError::LockPoisoned)?;
        Ok(profiles
            .iter()
            .filter(|profile| profile.provider == provider)
            .cloned()
            .collect())
    }

    /// Lists only [`AccountStatus::Ready`] profiles for `provider`.
    pub fn available_for_provider(
        &self,
        provider: ProviderKind,
    ) -> Result<Vec<AccountProfile>, AccountError> {
        let profiles = self
            .profiles
            .lock()
            .map_err(|_| AccountError::LockPoisoned)?;
        Ok(profiles
            .iter()
            .filter(|profile| {
                profile.provider == provider && profile.status == AccountStatus::Ready
            })
            .cloned()
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli_profile(
        id: &str,
        provider: ProviderKind,
        alias: &str,
        verified_identity: Option<&str>,
    ) -> AccountProfile {
        AccountProfile {
            id: id.to_owned(),
            provider,
            alias: alias.to_owned(),
            verified_identity: verified_identity.map(str::to_owned),
            organization_id: None,
            status: AccountStatus::Ready,
            is_cli: true,
        }
    }

    #[test]
    fn c1_rw2_1_switch_same_provider_and_revoke_one_keeps_other_available() {
        let registry = AccountRegistry::new();
        registry
            .register(cli_profile(
                "claude-work",
                ProviderKind::ClaudeCli,
                "Work",
                Some("work@example.com"),
            ))
            .expect("register work account");
        registry
            .register(cli_profile(
                "claude-personal",
                ProviderKind::ClaudeCli,
                "Personal",
                Some("personal@example.com"),
            ))
            .expect("register personal account");

        let switched = registry
            .switch_account("claude-work", "claude-personal")
            .expect("switch between verified accounts of same provider");
        assert_eq!(switched.id, "claude-personal");

        registry.revoke("claude-work").expect("revoke work account");

        let err = registry
            .switch_account("claude-personal", "claude-work")
            .expect_err("revoked account must be rejected");
        assert_eq!(err, AccountError::Revoked("claude-work".to_owned()));

        let available = registry
            .available_for_provider(ProviderKind::ClaudeCli)
            .expect("list available accounts");
        assert_eq!(available.len(), 1);
        assert_eq!(available[0].id, "claude-personal");
    }

    #[test]
    fn c1_rw2_1_cli_without_verified_identity_cannot_switch() {
        let registry = AccountRegistry::new();
        registry
            .register(cli_profile(
                "codex-verified",
                ProviderKind::Codex,
                "Verified",
                Some("user@example.com"),
            ))
            .expect("register verified codex");
        let unverified = registry
            .register(cli_profile(
                "codex-unverified",
                ProviderKind::Codex,
                "Unverified",
                None,
            ))
            .expect("register unverified codex");
        assert_eq!(unverified.status, AccountStatus::UnverifiedCli);

        let err = registry
            .switch_account("codex-verified", "codex-unverified")
            .expect_err("unverified CLI account must not be switched to");
        assert_eq!(
            err,
            AccountError::UnverifiedCliSwitch("codex-unverified".to_owned())
        );
    }

    #[test]
    fn same_verified_identity_on_same_provider_updates_without_duplicating() {
        let registry = AccountRegistry::new();
        registry
            .register(cli_profile(
                "agy-1",
                ProviderKind::AgyCli,
                "Old Alias",
                Some("same@example.com"),
            ))
            .expect("initial register");

        let mut updated = cli_profile(
            "agy-2",
            ProviderKind::AgyCli,
            "New Alias",
            Some("same@example.com"),
        );
        updated.organization_id = Some("org-123".to_owned());
        registry.register(updated).expect("update register");

        let profiles = registry
            .list_by_provider(ProviderKind::AgyCli)
            .expect("list agy profiles");
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].alias, "New Alias");
        assert_eq!(profiles[0].organization_id.as_deref(), Some("org-123"));
    }
}
