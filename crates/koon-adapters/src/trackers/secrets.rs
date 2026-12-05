//! Tracker tokens live in the OS keychain (macOS Keychain, Secret Service on Linux),
//! never in project files or `config.toml`.
//! `KOON_LINEAR_API_KEY` / `KOON_JIRA_API_TOKEN` override it (CI, tests); the old
//! `WORK_…` names and keychain entries are still read.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use keyring_core::{CredentialStore, Entry, Error};

use super::Provider;

const SERVICE: &str = "koon tracker tokens";
/// Where tokens were kept when the product was called `work`.
const LEGACY_SERVICE: &str = "work tracker tokens";

fn env_vars(provider: Provider) -> [&'static str; 2] {
    match provider {
        Provider::Linear => ["KOON_LINEAR_API_KEY", "WORK_LINEAR_API_KEY"],
        Provider::Jira => ["KOON_JIRA_API_TOKEN", "WORK_JIRA_API_TOKEN"],
    }
}

/// The keychain account: one per provider (and per Jira site and e-mail).
pub fn account(provider: Provider, detail: &str) -> String {
    if detail.is_empty() {
        provider.id().to_string()
    } else {
        format!("{}:{detail}", provider.id())
    }
}

pub fn get(provider: Provider, detail: &str) -> Result<Option<String>> {
    if let Some(value) = env_vars(provider).iter().find_map(std::env::var_os) {
        return Ok(Some(value.to_string_lossy().into_owned()));
    }
    let account = account(provider, detail);
    match entry(SERVICE, &account)?.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(Error::NoEntry) => match entry(LEGACY_SERVICE, &account)?.get_password() {
            // Moved to the new name the first time it is read.
            Ok(secret) => {
                entry(SERVICE, &account)?
                    .set_password(&secret)
                    .context("cannot write to the keychain")?;
                Ok(Some(secret))
            }
            Err(Error::NoEntry) => Ok(None),
            Err(err) => Err(err).context("cannot read the keychain"),
        },
        Err(err) => Err(err).context("cannot read the keychain"),
    }
}

pub fn set(provider: Provider, detail: &str, secret: &str) -> Result<()> {
    entry(SERVICE, &account(provider, detail))?
        .set_password(secret.trim())
        .context("cannot write to the keychain")
}

pub fn delete(provider: Provider, detail: &str) -> Result<()> {
    let account = account(provider, detail);
    if let Ok(legacy) = entry(LEGACY_SERVICE, &account) {
        let _gone = legacy.delete_credential();
    }
    match entry(SERVICE, &account)?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(err) => Err(err).context("cannot remove the token from the keychain"),
    }
}

fn entry(service: &str, account: &str) -> Result<Entry> {
    Entry::new_in_store(&system_store()?, service, account).context("keychain entry")
}

#[cfg(target_os = "macos")]
fn system_store() -> Result<Arc<CredentialStore>> {
    let store: Arc<CredentialStore> =
        apple_native_keyring_store::keychain::Store::new().context("no macOS keychain")?;
    Ok(store)
}

#[cfg(target_os = "linux")]
fn system_store() -> Result<Arc<CredentialStore>> {
    let store: Arc<CredentialStore> =
        zbus_secret_service_keyring_store::Store::new().context("no Secret Service")?;
    Ok(store)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn system_store() -> Result<Arc<CredentialStore>> {
    anyhow::bail!(
        "no keychain support on this system: set KOON_LINEAR_API_KEY or KOON_JIRA_API_TOKEN"
    )
}

#[cfg(test)]
mod tests {
    use super::{Provider, account};

    #[test]
    fn accounts_are_per_provider_and_site() {
        assert_eq!(account(Provider::Linear, ""), "linear");
        assert_eq!(
            account(Provider::Jira, "acme.atlassian.net:me@acme.io"),
            "jira:acme.atlassian.net:me@acme.io"
        );
    }
}
