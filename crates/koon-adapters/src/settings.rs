//! Minimal settings, in `~/.config/koon/config.toml`. A missing or partial file means
//! defaults; an unreadable file is reported, never fatal.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    /// The symbols printed output draws with (Unicode, or ASCII for terminals that need it).
    pub symbols: SymbolSet,
    /// Print the context banner before launching an agent.
    pub banner: bool,
    /// Where local state lives; empty means `~/.local/share/koon`.
    pub storage: Option<PathBuf>,
    /// Linear is connected (its API key is in the keychain).
    pub linear: bool,
    /// Jira Cloud site (`acme.atlassian.net`) and account e-mail; the token is in the keychain.
    pub jira_site: Option<String>,
    pub jira_email: Option<String>,
    /// Per-workspace filters, keyed by the workspace path.
    pub workspaces: BTreeMap<String, WorkspaceSettings>,
}

/// Which part of each tracker belongs to a workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct WorkspaceSettings {
    /// Linear team key, like `ORB`.
    pub linear_team: Option<String>,
    /// Jira project key, like `DATA`.
    pub jira_project: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            symbols: SymbolSet::default(),
            banner: true,
            storage: None,
            linear: false,
            jira_site: None,
            jira_email: None,
            workspaces: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn path() -> Result<PathBuf> {
        Ok(koon_engine::paths::config_dir()?.join("config.toml"))
    }

    /// Reads settings; returns defaults plus a message when the file is unreadable.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        match std::fs::read_to_string(path) {
            Err(_) => (Self::default(), None),
            Ok(text) => match toml::from_str(&text) {
                Ok(settings) => (settings, None),
                Err(err) => (
                    Self::default(),
                    Some(format!(
                        "Settings ignored, {} is invalid: {err} · fix it or delete it to start again",
                        path.display()
                    )),
                ),
            },
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)?;
        std::fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))
    }

    /// Whether a tracker is connected: the one place this is decided.
    pub fn connected(&self, provider: crate::trackers::Provider) -> bool {
        match provider {
            crate::trackers::Provider::Linear => self.linear,
            crate::trackers::Provider::Jira => self.jira_connected(),
        }
    }

    pub fn jira_connected(&self) -> bool {
        self.jira_site.is_some() && self.jira_email.is_some()
    }

    pub fn workspace(&self, root: &Path) -> WorkspaceSettings {
        self.workspaces
            .get(&root.to_string_lossy().into_owned())
            .cloned()
            .unwrap_or_default()
    }

    pub fn with_workspace(&self, root: &Path, workspace: WorkspaceSettings) -> Self {
        let mut workspaces = self.workspaces.clone();
        workspaces.insert(root.to_string_lossy().into_owned(), workspace);
        Self {
            workspaces,
            ..self.clone()
        }
    }

    /// The data directory: the setting, else `KOON_DATA_DIR`, else `~/.local/share/koon`.
    pub fn data_dir(&self) -> Result<PathBuf> {
        match &self.storage {
            Some(dir) if std::env::var_os(koon_engine::paths::DATA_DIR_ENV).is_none() => {
                Ok(dir.clone())
            }
            _ => koon_engine::paths::data_dir(),
        }
    }
}

/// The symbols printed output draws with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SymbolSet {
    #[default]
    Unicode,
    Ascii,
}

#[cfg(test)]
mod tests {
    use super::{Settings, SymbolSet};

    #[test]
    fn missing_file_gives_defaults() {
        let (settings, notice) = Settings::load(std::path::Path::new("/nonexistent/config.toml"));
        assert_eq!(settings, Settings::default());
        assert!(notice.is_none());
    }

    #[test]
    fn partial_file_keeps_other_defaults_and_round_trips() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        // A key an older version wrote (the screen's theme) is ignored, not an error.
        std::fs::write(
            &path,
            "theme = \"quiet-dark\"\nsymbols = \"ascii\"\nbanner = false\n",
        )?;
        let (settings, notice) = Settings::load(&path);
        assert!(notice.is_none());
        assert_eq!(settings.symbols, SymbolSet::Ascii);
        assert!(!settings.banner);
        assert!(!settings.linear);
        settings.save(&path)?;
        assert_eq!(Settings::load(&path).0, settings);
        Ok(())
    }

    #[test]
    fn invalid_file_is_reported_not_fatal() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "banner = 42")?;
        let (settings, notice) = Settings::load(&path);
        assert_eq!(settings, Settings::default());
        assert!(notice.is_some());
        Ok(())
    }
}
