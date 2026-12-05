//! Workspace Isolation: two agents in two worktrees, one Compose stack each — a Compose
//! project name per worktree (its own containers, network and named volumes) and its
//! published ports moved by an offset, through an override file koon writes there.
//! Optional, and explained before it runs.

use std::path::Path;

use anyhow::{Context as _, Result};

use super::Environment;

/// The override koon writes in an isolated worktree (kept out of Git).
pub const OVERRIDE: &str = "compose.koon.yaml";

/// The first line of the override, read back to label the environment.
const MARK: &str = "# koon isolation:";

/// What isolating a worktree changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Isolation {
    /// `COMPOSE_PROJECT_NAME`: `shop-refactor-nav`.
    pub project: String,
    /// Added to every published port.
    pub offset: u16,
    /// The project's Compose file the override applies to.
    pub compose_file: String,
    /// `(service, host port, isolated port)`.
    pub ports: Vec<(String, u16, u16)>,
}

/// The isolation of a worktree named `name`, when the project runs a Compose stack.
pub fn plan(env: &Environment, name: &str, offset: u16) -> Option<Isolation> {
    let compose = env
        .services
        .iter()
        .find(|s| s.runner == super::Runner::Compose)?;
    let ports = env
        .services
        .iter()
        .filter(|s| s.source == compose.source)
        .flat_map(|s| {
            s.ports
                .iter()
                .map(|p| (s.name.clone(), *p, p.saturating_add(offset)))
        })
        .collect();
    Some(Isolation {
        project: name.to_string(),
        offset,
        compose_file: compose.source.clone(),
        ports,
    })
}

impl Isolation {
    /// One line for the offer: what changes, before anything does.
    pub fn explain(&self) -> String {
        let moved: Vec<String> = self
            .ports
            .iter()
            .take(3)
            .map(|(_, from, to)| format!("{from}→{to}"))
            .collect();
        let ports = if moved.is_empty() {
            "no published port".to_string()
        } else {
            format!("ports +{} ({})", self.offset, moved.join(", "))
        };
        format!(
            "Compose project {} · {ports} · own containers and volumes · writes {OVERRIDE} and .env there",
            self.project
        )
    }

    /// The override: each service's published ports, moved.
    pub fn override_text(&self) -> String {
        let mut out = format!(
            "{MARK} project {}, ports +{}\n# Written by koon for this worktree; delete it to share the main stack.\nservices:\n",
            self.project, self.offset
        );
        let mut services: Vec<&str> = self.ports.iter().map(|(s, _, _)| s.as_str()).collect();
        services.dedup();
        for service in services {
            out.push_str(&format!("  {service}:\n    ports: !override\n"));
            for (_, from, to) in self.ports.iter().filter(|(s, _, _)| s == service) {
                out.push_str(&format!("      - \"{to}:{from}\"\n"));
            }
        }
        if self.ports.is_empty() {
            out.push_str("  {}\n");
        }
        out
    }

    /// The two `.env` keys that make Compose use this isolation.
    fn keys(&self) -> [(&'static str, String); 2] {
        [
            ("COMPOSE_PROJECT_NAME", self.project.clone()),
            ("COMPOSE_FILE", format!("{}:{OVERRIDE}", self.compose_file)),
        ]
    }

    /// Writes the override and the `.env` keys in `worktree`, and keeps what koon wrote
    /// out of Git. A `.env` that already names another project or file is left as it
    /// is, and said: the worktree would not be isolated. Running it twice changes nothing.
    pub fn apply(&self, worktree: &Path) -> Result<()> {
        let env_path = worktree.join(".env");
        let existing = std::fs::read_to_string(&env_path).ok();
        let text = existing.clone().unwrap_or_default();
        let mut missing = String::new();
        for (key, value) in self.keys() {
            match env_value(&text, key) {
                Some(found) if found == value => {}
                Some(found) => anyhow::bail!(
                    ".env already sets {key}={found}: not isolated (remove it, or isolate by hand)"
                ),
                None => missing.push_str(&format!("{key}={value}\n")),
            }
        }
        std::fs::write(worktree.join(OVERRIDE), self.override_text())
            .with_context(|| format!("{OVERRIDE} not written"))?;
        if !missing.is_empty() {
            let separator = if text.is_empty() || text.ends_with('\n') {
                ""
            } else {
                "\n"
            };
            let block =
                format!("{text}{separator}# koon isolation (Workspace Isolation)\n{missing}");
            std::fs::write(&env_path, block).context(".env not written")?;
        }
        exclude(worktree, OVERRIDE)?;
        // A .env koon created must not be committed by an agent's `git add -A`.
        if existing.is_none() {
            exclude(worktree, ".env")?;
        }
        Ok(())
    }

    /// Whether this isolation is what Compose uses in `worktree` now.
    fn in_effect(&self, worktree: &Path) -> bool {
        let text = std::fs::read_to_string(worktree.join(".env")).unwrap_or_default();
        worktree.join(OVERRIDE).is_file()
            && self
                .keys()
                .iter()
                .all(|(key, value)| env_value(&text, key).as_deref() == Some(value.as_str()))
    }
}

/// The value a `.env` sets for `key` (the last one wins, as in Compose).
fn env_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .rev()
        .filter_map(|l| l.trim().trim_start_matches("export ").split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().trim_matches(['"', '\'']).to_string())
}

/// `pattern` in the repository's shared `info/exclude`, once.
fn exclude(worktree: &Path, pattern: &str) -> Result<()> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--git-common-dir"])
        .current_dir(worktree)
        .output()?;
    let dir = String::from_utf8_lossy(&out.stdout).trim().to_string();
    anyhow::ensure!(
        out.status.success() && !dir.is_empty(),
        "not a Git worktree"
    );
    let info = worktree.join(dir).join("info");
    std::fs::create_dir_all(&info)?;
    let path = info.join("exclude");
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    if !text.lines().any(|l| l.trim() == pattern) {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(pattern);
        text.push('\n');
        std::fs::write(&path, text)?;
    }
    Ok(())
}

/// The environment a folder uses: `isolated: shop-refactor-nav, ports +100`, `shared
/// Compose stack`, or `None` when it runs no Compose stack.
pub fn label(root: &Path, env: &Environment) -> Option<String> {
    if let Some(found) = read_mark(root).filter(|i| i.in_effect(root)) {
        return Some(format!(
            "isolated: {}, ports +{}",
            found.project, found.offset
        ));
    }
    env.services
        .iter()
        .any(|s| s.runner == super::Runner::Compose)
        .then(|| "shared Compose stack".to_string())
}

/// The isolation a worktree's override declares (`# koon isolation: project p, ports +n`),
/// with the Compose file its `.env` names.
fn read_mark(worktree: &Path) -> Option<Isolation> {
    let text = std::fs::read_to_string(worktree.join(OVERRIDE)).ok()?;
    let mark = text.lines().next()?.strip_prefix(MARK)?.trim();
    let (project, ports) = mark.strip_prefix("project ")?.split_once(", ports +")?;
    let env = std::fs::read_to_string(worktree.join(".env")).unwrap_or_default();
    let compose_file = env_value(&env, "COMPOSE_FILE")
        .and_then(|f| f.split(':').next().map(str::to_string))
        .unwrap_or_default();
    Some(Isolation {
        project: project.to_string(),
        offset: ports.parse().ok()?,
        compose_file,
        ports: Vec::new(),
    })
}

/// The first offset (100, 200…) no worktree of the repository at `root` uses now.
pub fn free_offset(root: &Path) -> u16 {
    first_free(&koon_engine::worktree::paths(root))
}

/// The first offset none of these worktrees' overrides uses.
fn first_free(worktrees: &[std::path::PathBuf]) -> u16 {
    let used: Vec<u16> = worktrees
        .iter()
        .filter_map(|p| read_mark(p).map(|i| i.offset))
        .collect();
    (1..=600)
        .map(|n| n * 100)
        .find(|o| !used.contains(o))
        .unwrap_or(100)
}

#[cfg(test)]
mod tests;
