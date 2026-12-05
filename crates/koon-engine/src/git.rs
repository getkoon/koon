//! Read-only view of the working tree, through the `git` binary.
//! Nothing here commits, pushes, resets or checks out: the person keeps control of Git.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

impl ChangeKind {
    /// One-letter code shown next to the file, like `git status --short`.
    pub fn letter(self) -> char {
        match self {
            Self::Modified => 'M',
            Self::Added => 'A',
            Self::Deleted => 'D',
            Self::Renamed => 'R',
            Self::Untracked => '?',
            Self::Conflicted => 'U',
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileChange {
    pub path: String,
    pub kind: ChangeKind,
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Changes {
    pub branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<FileChange>,
}

impl Changes {
    pub fn count(&self, kind: ChangeKind) -> usize {
        self.files.iter().filter(|f| f.kind == kind).count()
    }
}

/// Reads `git status` and line counts for the repository at `root`.
pub fn status(root: &Path) -> Result<Changes> {
    // Both git calls run at once: each costs ~30 ms, mostly process start.
    let numstat_root = root.to_path_buf();
    let numstat = std::thread::spawn(move || {
        run(&numstat_root, &["diff", "HEAD", "--numstat"]).unwrap_or_default()
    });
    let raw = run(root, &["status", "--porcelain=v2", "--branch", "-z"])?;
    let numstat = numstat.join().unwrap_or_default();
    Ok(with_numstat(parse_status(&raw), &numstat))
}

/// Diff of one file against HEAD; untracked files are shown as entirely added.
/// The remote branch the current one is pushed to, when it has one (`@{u}`).
pub fn upstream(root: &Path) -> Option<String> {
    run(
        root,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    )
    .ok()
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
}

/// The branch pull requests go into: the remote's default (`origin/HEAD`), else `main`.
pub fn default_base(root: &Path) -> String {
    run(
        root,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .ok()
    .and_then(|s| s.trim().strip_prefix("origin/").map(str::to_string))
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| "main".to_string())
}

/// Commits on HEAD that `origin/<base>` does not have, oldest first: (short sha, subject).
pub fn commits_since(root: &Path, base: &str) -> Vec<(String, String)> {
    let range = format!("origin/{base}..HEAD");
    run(root, &["log", "--reverse", "--format=%h%x09%s", &range])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(sha, subject)| (sha.to_string(), subject.to_string()))
        .collect()
}

/// The first tag (oldest) that contains `sha`: the release it shipped in.
pub fn release_of(root: &Path, sha: &str) -> Option<String> {
    run(root, &["tag", "--contains", sha, "--sort=creatordate"])
        .ok()?
        .lines()
        .map(str::trim)
        .find(|t| !t.is_empty())
        .map(str::to_string)
}

/// Commits on HEAD that `origin/<base>` does not have, with their time: (sha, at, subject).
/// The last `limit` commits of HEAD: `(short sha, subject)`.
pub fn subjects(root: &Path, limit: usize) -> Vec<(String, String)> {
    run(root, &["log", &format!("-{limit}"), "--format=%h%x09%s"])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            l.split_once('\t')
                .map(|(a, b)| (a.to_string(), b.to_string()))
        })
        .collect()
}

pub fn commits_dated(root: &Path, base: &str) -> Vec<(String, i64, String)> {
    let range = format!("origin/{base}..HEAD");
    run(root, &["log", "--format=%h%x09%ct%x09%s", &range])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut parts = l.splitn(3, '\t');
            let (sha, at, subject) = (parts.next()?, parts.next()?, parts.next()?);
            Some((sha.to_string(), at.parse().ok()?, subject.to_string()))
        })
        .collect()
}

/// `git diff --stat`'s summary line against `origin/<base>`.
pub fn diff_stat(root: &Path, base: &str) -> String {
    let range = format!("origin/{base}...HEAD");
    run(root, &["diff", "--stat", &range])
        .unwrap_or_default()
        .lines()
        .last()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// When each of `paths` was last committed to, as Unix seconds, in one `git log`
/// (newest commits first: the first time a path appears is its last commit). A path
/// with no commit in the last `HISTORY` commits is absent.
pub fn last_commits(root: &Path, paths: &[String]) -> std::collections::BTreeMap<String, i64> {
    const HISTORY: &str = "--max-count=5000";
    let mut out = std::collections::BTreeMap::new();
    if paths.is_empty() {
        return out;
    }
    let mut args = vec!["log", HISTORY, "--format=%x00%ct", "--name-only", "--"];
    args.extend(paths.iter().map(String::as_str));
    let Ok(text) = run(root, &args) else {
        return out;
    };
    let mut at = None;
    for line in text.lines() {
        match line.strip_prefix('\0') {
            Some(time) => at = time.trim().parse::<i64>().ok(),
            None if !line.is_empty() => {
                if let Some(at) = at {
                    out.entry(line.to_string()).or_insert(at);
                }
            }
            None => {}
        }
    }
    out
}

/// What is not committed yet, in one line: the tracked changes (`git diff --stat HEAD`)
/// and the new files Git does not track yet. `None` when Git cannot say.
pub fn working_stat(root: &Path) -> Option<String> {
    let status = run(root, &["status", "--porcelain"]).ok()?;
    let untracked = status.lines().filter(|l| l.starts_with("??")).count();
    let tracked = run(root, &["diff", "--stat", "HEAD"]).ok()?;
    let tracked = tracked
        .lines()
        .last()
        .unwrap_or_default()
        .trim()
        .to_string();
    Some(match (tracked.is_empty(), untracked) {
        (true, 0) => "no uncommitted change".to_string(),
        (true, n) => format!("{n} new file(s) not tracked yet"),
        (false, 0) => tracked,
        (false, n) => format!("{tracked}, and {n} new file(s) not tracked yet"),
    })
}

/// Everything not committed yet, against HEAD (`git diff HEAD`).
pub fn working_diff(root: &Path) -> Result<String> {
    run(root, &["diff", "HEAD"])
}

pub fn diff(root: &Path, file: &FileChange) -> Result<String> {
    if file.kind == ChangeKind::Untracked {
        return untracked_as_diff(&root.join(&file.path));
    }
    run(root, &["diff", "HEAD", "--", &file.path])
        .or_else(|_| run(root, &["diff", "--", &file.path]))
}

/// The exact state of the code: HEAD commit and a fingerprint of the uncommitted
/// changes. Evidence recorded on one state is stale on any other.
pub fn code_state(root: &Path) -> Option<(String, String)> {
    let sha = run(root, &["rev-parse", "HEAD"]).ok()?.trim().to_string();
    let diff = run(root, &["diff", "HEAD"]).unwrap_or_default();
    let untracked = run(root, &["ls-files", "--others", "--exclude-standard"]).unwrap_or_default();
    let fingerprint = crate::paths::fingerprint(format!("{diff}\0{untracked}").as_bytes());
    Some((sha, format!("{fingerprint:016x}")))
}

fn untracked_as_diff(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    if bytes.contains(&0) {
        return Ok("Binary file, not shown".to_string());
    }
    let text = String::from_utf8_lossy(&bytes);
    Ok(text
        .lines()
        .take(2_000)
        .map(|l| format!("+{l}\n"))
        .collect())
}

fn run(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .context("cannot run git")?;
    anyhow::ensure!(
        output.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Parses `git status --porcelain=v2 --branch -z`.
pub fn parse_status(raw: &str) -> Changes {
    let mut entries = raw.split('\0').filter(|e| !e.is_empty());
    let mut changes = Changes::default();
    while let Some(entry) = entries.next() {
        if let Some(header) = entry.strip_prefix("# ") {
            changes = apply_header(changes, header);
            continue;
        }
        let file = match entry.chars().next() {
            Some('1') => tracked(entry, 9),
            Some('2') => {
                let _original_path = entries.next();
                tracked(entry, 10)
            }
            Some('u') => entry
                .splitn(11, ' ')
                .nth(10)
                .map(|p| change(p, ChangeKind::Conflicted)),
            Some('?') => entry.get(2..).map(|p| change(p, ChangeKind::Untracked)),
            _ => None,
        };
        changes.files.extend(file);
    }
    changes
}

fn apply_header(changes: Changes, header: &str) -> Changes {
    if let Some(head) = header.strip_prefix("branch.head ") {
        let branch = (head != "(detached)").then(|| head.to_string());
        return Changes { branch, ..changes };
    }
    if let Some(ab) = header.strip_prefix("branch.ab ") {
        let mut parts = ab.split(' ');
        let ahead = parts
            .next()
            .and_then(|a| a.trim_start_matches('+').parse().ok())
            .unwrap_or(0);
        let behind = parts
            .next()
            .and_then(|b| b.trim_start_matches('-').parse().ok())
            .unwrap_or(0);
        return Changes {
            ahead,
            behind,
            ..changes
        };
    }
    changes
}

fn tracked(entry: &str, fields: usize) -> Option<FileChange> {
    let mut parts = entry.splitn(fields, ' ');
    let xy = parts.nth(1)?;
    let path = parts.last()?;
    let kind = if xy.contains('R') || xy.contains('C') {
        ChangeKind::Renamed
    } else if xy.contains('A') {
        ChangeKind::Added
    } else if xy.contains('D') {
        ChangeKind::Deleted
    } else {
        ChangeKind::Modified
    };
    Some(change(path, kind))
}

fn change(path: &str, kind: ChangeKind) -> FileChange {
    FileChange {
        path: path.to_string(),
        kind,
        added: None,
        removed: None,
    }
}

/// Adds `+added -removed` counts from `git diff --numstat` to matching files.
pub fn with_numstat(changes: Changes, numstat: &str) -> Changes {
    let counts: Vec<(&str, Option<u32>, Option<u32>)> = numstat
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let added = parts.next()?.parse().ok();
            let removed = parts.next()?.parse().ok();
            Some((parts.next()?, added, removed))
        })
        .collect();
    let files = changes
        .files
        .into_iter()
        .map(
            |file| match counts.iter().find(|(p, _, _)| *p == file.path) {
                Some((_, added, removed)) => FileChange {
                    added: *added,
                    removed: *removed,
                    ..file
                },
                None => file,
            },
        )
        .collect();
    Changes { files, ..changes }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_pushed_branch_has_its_base_commits_and_stat() -> anyhow::Result<()> {
        let sh = |dir: &std::path::Path, args: &[&str]| -> anyhow::Result<()> {
            let ok = std::process::Command::new("git")
                .args(args)
                .current_dir(dir)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@e")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@e")
                .output()?
                .status
                .success();
            anyhow::ensure!(ok, "git {args:?}");
            Ok(())
        };
        let (remote, work) = (tempfile::tempdir()?, tempfile::tempdir()?);
        sh(remote.path(), &["init", "-q", "--bare", "-b", "main"])?;
        let dir = work.path();
        sh(dir, &["init", "-q", "-b", "main"])?;
        sh(
            dir,
            &[
                "remote",
                "add",
                "origin",
                &remote.path().display().to_string(),
            ],
        )?;
        std::fs::write(dir.join("a.txt"), "a\n")?;
        sh(dir, &["add", "."])?;
        sh(dir, &["commit", "-qm", "start"])?;
        sh(dir, &["push", "-q", "-u", "origin", "main"])?;
        sh(dir, &["remote", "set-head", "origin", "main"])?;
        sh(dir, &["checkout", "-qb", "feat/x"])?;
        assert_eq!(super::upstream(dir), None, "not pushed yet");
        std::fs::write(dir.join("b.txt"), "b\n")?;
        sh(dir, &["add", "."])?;
        sh(dir, &["commit", "-qm", "feat: add b"])?;
        sh(dir, &["push", "-q", "-u", "origin", "feat/x"])?;
        assert_eq!(super::upstream(dir).as_deref(), Some("origin/feat/x"));
        assert_eq!(super::default_base(dir), "main");
        let commits = super::commits_since(dir, "main");
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].1, "feat: add b");
        assert!(
            super::diff_stat(dir, "main").contains("1 file changed"),
            "{}",
            super::diff_stat(dir, "main")
        );
        Ok(())
    }

    use super::{ChangeKind, parse_status, with_numstat};

    const STATUS: &str = "# branch.oid abc\0# branch.head feat/T-3-jdbc\0# branch.upstream origin/feat\0# branch.ab +2 -1\0\
1 .M N... 100644 100644 100644 aaa bbb src/resolver/oracle.rs\0\
1 A. N... 000000 100644 100644 000 ccc src/number.rs\0\
1 D. N... 100644 000000 000000 ddd 000 old.rs\0\
2 R. N... 100644 100644 100644 eee eee R100 src/new name.rs\0src/old name.rs\0\
? notes/scale.md\0";

    #[test]
    fn porcelain_v2_is_parsed_with_branch_and_kinds() {
        let changes = parse_status(STATUS);
        assert_eq!(changes.branch.as_deref(), Some("feat/T-3-jdbc"));
        assert_eq!((changes.ahead, changes.behind), (2, 1));
        let kinds: Vec<(ChangeKind, &str)> = changes
            .files
            .iter()
            .map(|f| (f.kind, f.path.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                (ChangeKind::Modified, "src/resolver/oracle.rs"),
                (ChangeKind::Added, "src/number.rs"),
                (ChangeKind::Deleted, "old.rs"),
                (ChangeKind::Renamed, "src/new name.rs"),
                (ChangeKind::Untracked, "notes/scale.md"),
            ]
        );
    }

    #[test]
    fn detached_head_has_no_branch() {
        assert_eq!(parse_status("# branch.head (detached)\0").branch, None);
    }

    #[test]
    fn numstat_counts_are_attached_to_files() {
        let changes = with_numstat(
            parse_status(STATUS),
            "38\t6\tsrc/resolver/oracle.rs\n-\t-\tlogo.png\n",
        );
        let oracle = changes
            .files
            .iter()
            .find(|f| f.path == "src/resolver/oracle.rs");
        assert!(oracle.is_some_and(|f| f.added == Some(38) && f.removed == Some(6)));
    }
}
