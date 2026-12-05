//! The checks of a project: how it builds, tests and lints. Discovered from its files
//! (never by running anything), then kept and edited in `.koon/checks.toml`.

mod discover;

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

pub use discover::discover;

/// What a check proves, in the order they are shown and run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Build,
    Test,
    Lint,
    Types,
    Other,
}

impl Kind {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text.to_lowercase().as_str() {
            "build" => Self::Build,
            "test" => Self::Test,
            "lint" => Self::Lint,
            "types" | "typecheck" => Self::Types,
            "other" => Self::Other,
            _ => return None,
        })
    }
}

/// One check: its name as shown, the shell command that runs it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub command: String,
    pub kind: Kind,
}

impl Check {
    pub fn new(name: &str, command: &str, kind: Kind) -> Self {
        Self {
            name: name.to_string(),
            command: command.to_string(),
            kind,
        }
    }
}

/// Where a project's checks come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Read from the project's files, not saved yet.
    Discovered,
    /// Saved (and maybe edited) in `.koon/checks.toml`.
    Saved,
}

#[derive(Default, Deserialize, Serialize)]
struct File {
    #[serde(default)]
    check: Vec<Check>,
}

/// The file that keeps a project's checks.
pub fn path(root: &Path) -> PathBuf {
    root.join(".koon").join("checks.toml")
}

/// The checks of the project at `root`: the saved ones, else the discovered ones.
pub fn load(root: &Path) -> Result<(Vec<Check>, Origin)> {
    let path = path(root);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let file: File = toml::from_str(&text)
                .with_context(|| format!("{} is not a valid checks file", path.display()))?;
            Ok((file.check, Origin::Saved))
        }
        Err(_) => Ok((discover(root), Origin::Discovered)),
    }
}

/// Saves the checks of the project at `root`.
pub fn save(root: &Path, checks: &[Check]) -> Result<()> {
    let path = path(root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let file = File {
        check: checks.to_vec(),
    };
    let text = format!("{HEADER}{}", toml::to_string(&file)?);
    std::fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))
}

const HEADER: &str = "# The checks koon runs to verify work here (koon checks --help).\n\
# Each one: a name, the shell command, and its kind (build, test, lint, types, other).\n\n";

/// `checks` with `check` added, or replacing the one of the same name.
pub fn with(checks: &[Check], check: Check) -> Vec<Check> {
    let mut out: Vec<Check> = checks
        .iter()
        .filter(|c| c.name != check.name)
        .cloned()
        .collect();
    out.push(check);
    out.sort_by_key(|c| c.kind);
    out
}

/// `checks` without the one named `name`; `None` when there is none.
pub fn without(checks: &[Check], name: &str) -> Option<Vec<Check>> {
    checks
        .iter()
        .any(|c| c.name == name)
        .then(|| checks.iter().filter(|c| c.name != name).cloned().collect())
}

#[cfg(test)]
mod tests {
    use super::{Check, Kind, Origin, load, save, with, without};

    #[test]
    fn saved_checks_replace_the_discovered_ones() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"x\"\n")?;
        let (found, origin) = load(dir.path())?;
        assert_eq!(origin, Origin::Discovered);
        let edited = with(
            &found,
            Check::new("Unit tests", "cargo test --lib", Kind::Test),
        );
        let edited = without(&edited, "Lint").ok_or_else(|| anyhow::anyhow!("no Lint"))?;
        save(dir.path(), &edited)?;
        let (saved, origin) = load(dir.path())?;
        assert_eq!(origin, Origin::Saved);
        assert_eq!(saved, edited);
        assert!(saved.iter().any(|c| c.command == "cargo test --lib"));
        assert!(!saved.iter().any(|c| c.name == "Lint"));
        Ok(())
    }

    #[test]
    fn removing_an_unknown_check_says_so() {
        assert!(without(&[], "Lint").is_none());
    }
}
