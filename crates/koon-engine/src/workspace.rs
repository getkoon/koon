//! Detects the workspace from a directory: its canonical root (the Git top level when
//! inside a repository) and its current branch. No Git is a normal case.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub root: PathBuf,
    pub name: String,
    pub git: Option<GitInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitInfo {
    /// `None` when HEAD is detached.
    pub branch: Option<String>,
}

impl Workspace {
    pub fn detect(dir: &Path) -> Result<Self> {
        let dir = dir
            .canonicalize()
            .with_context(|| format!("cannot open {}", dir.display()))?;
        anyhow::ensure!(dir.is_dir(), "{} is not a directory", dir.display());
        let (root, git) = match probe(&dir) {
            Some((top, branch)) => (top, Some(GitInfo { branch })),
            None => (dir.clone(), None),
        };
        let name = root.file_name().map_or_else(
            || root.to_string_lossy().into_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        Ok(Self { root, name, git })
    }

    pub fn branch(&self) -> Option<&str> {
        self.git.as_ref().and_then(|g| g.branch.as_deref())
    }
}

/// One `git` call (each costs ~30 ms) for the top level and the branch:
/// `rev-parse --show-toplevel --symbolic-full-name HEAD`. A new repository without
/// commits makes it fail after printing the top level; `symbolic-ref` then names the branch.
fn probe(dir: &Path) -> Option<(PathBuf, Option<String>)> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "rev-parse",
            "--show-toplevel",
            "--symbolic-full-name",
            "HEAD",
        ])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    let top = PathBuf::from(lines.next().filter(|l| l.starts_with('/'))?);
    let branch = if output.status.success() {
        lines
            .next()
            .and_then(|r| r.strip_prefix("refs/heads/"))
            .map(str::to_string)
    } else {
        git_output(&top, &["symbolic-ref", "--quiet", "--short", "HEAD"])
    };
    Some((top, branch))
}

/// Runs `git` in `dir` and returns trimmed stdout, or `None` on any failure
/// (no git binary, not a repository, detached HEAD for symbolic-ref…).
pub fn git_output(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::Workspace;

    #[test]
    fn a_plain_folder_is_a_workspace_without_git() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let ws = Workspace::detect(dir.path())?;
        assert!(ws.git.is_none());
        assert_eq!(ws.root, dir.path().canonicalize()?);
        Ok(())
    }

    #[test]
    fn a_subfolder_of_a_repo_resolves_to_its_root_and_branch() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let git = |args: &[&str]| {
            Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .status()
        };
        assert!(git(&["init", "-q", "-b", "feat/T-1-x"])?.success());
        std::fs::create_dir(dir.path().join("src"))?;
        let unborn = Workspace::detect(&dir.path().join("src"))?;
        assert_eq!(unborn.root, dir.path().canonicalize()?);
        assert_eq!(unborn.branch(), Some("feat/T-1-x"), "no commit yet");
        assert!(
            git(&[
                "-c",
                "user.email=t@t",
                "-c",
                "user.name=t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "i"
            ])?
            .success()
        );
        assert_eq!(Workspace::detect(dir.path())?.branch(), Some("feat/T-1-x"));
        assert!(git(&["checkout", "-q", "--detach"])?.success());
        let detached = Workspace::detect(dir.path())?;
        assert!(detached.git.is_some() && detached.branch().is_none());
        Ok(())
    }
}
