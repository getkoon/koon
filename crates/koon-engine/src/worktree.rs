//! Safe Parallel: a second agent in a folder already in use gets its own Git worktree,
//! next to the repository, on a new branch. The command is shown before it runs.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Result, bail};

/// Where the worktree goes and on which branch: `../<repo>-<slug>`, branch `koon/<slug>`,
/// with a number added until both are free.
pub fn plan(root: &Path, label: &str, taken: &dyn Fn(&Path, &str) -> bool) -> (PathBuf, String) {
    let repo = root
        .file_name()
        .map_or_else(|| "repo".to_string(), |n| n.to_string_lossy().into_owned());
    let base = slug(label);
    let parent = root.parent().unwrap_or(root);
    (1..)
        .map(|n| {
            let name = if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            };
            (
                parent.join(format!("{repo}-{name}")),
                format!("koon/{name}"),
            )
        })
        .find(|(path, branch)| !taken(path, branch))
        .unwrap_or_else(|| {
            (
                parent.join(format!("{repo}-{base}")),
                format!("koon/{base}"),
            )
        })
}

/// Lowercase words joined by dashes, at most 30 characters.
fn slug(text: &str) -> String {
    let words: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let joined = words.join("-");
    let cut: String = joined.chars().take(30).collect();
    let cut = cut.trim_end_matches('-').to_string();
    if cut.is_empty() {
        "parallel".to_string()
    } else {
        cut
    }
}

/// The command as the person would type it.
pub fn command(path: &Path, branch: &str) -> String {
    format!("git worktree add {} -b {branch}", path.display())
}

/// A path or branch already in use.
pub fn taken(root: &Path) -> impl Fn(&Path, &str) -> bool + '_ {
    move |path: &Path, branch: &str| {
        path.exists()
            || Command::new("git")
                .args([
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("refs/heads/{branch}"),
                ])
                .current_dir(root)
                .output()
                .is_ok_and(|o| o.status.success())
    }
}

/// The folders of the repository's worktrees (the main one included); none when Git
/// cannot say.
pub fn paths(root: &Path) -> Vec<PathBuf> {
    Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(root)
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| l.strip_prefix("worktree "))
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Runs `git worktree add`; git's own message is the error.
pub fn add(root: &Path, path: &Path, branch: &str) -> Result<()> {
    let out = Command::new("git")
        .args(["worktree", "add"])
        .arg(path)
        .args(["-b", branch])
        .current_dir(root)
        .output()?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;

    use super::{add, command, plan, taken};

    #[test]
    fn the_worktree_sits_next_to_the_repo_on_a_free_branch() {
        let never = |_: &Path, _: &str| false;
        let (path, branch) = plan(Path::new("/code/work"), "Refactor navigation!", &never);
        assert_eq!(path, Path::new("/code/work-refactor-navigation"));
        assert_eq!(branch, "koon/refactor-navigation");
        let first_taken = |p: &Path, _: &str| p == Path::new("/code/work-refactor-navigation");
        let (path, branch) = plan(Path::new("/code/work"), "Refactor navigation", &first_taken);
        assert_eq!(branch, "koon/refactor-navigation-2");
        assert!(
            command(&path, &branch)
                .starts_with("git worktree add /code/work-refactor-navigation-2 -b")
        );
    }

    #[test]
    fn git_creates_it_and_reports_its_own_errors() -> anyhow::Result<()> {
        let parent = tempfile::tempdir()?;
        let root = parent.path().join("repo");
        std::fs::create_dir(&root)?;
        let git = |args: &[&str]| Command::new("git").args(args).current_dir(&root).output();
        git(&["init", "-q", "-b", "main"])?;
        git(&[
            "-c",
            "user.email=t@t",
            "-c",
            "user.name=t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ])?;
        let (path, branch) = plan(&root, "Scratch · repo", &taken(&root));
        add(&root, &path, &branch)?;
        assert!(path.join(".git").exists());
        let again = add(&root, &path, &branch);
        assert!(again.is_err_and(|e| e.to_string().contains("already")));
        Ok(())
    }
}
