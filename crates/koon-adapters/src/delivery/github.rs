//! Reading pull requests with the GitHub CLI, on a thread. Read-only: `gh pr list`, no
//! command that writes. Without `gh`, or offline, koon keeps what it last read.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use super::PullRequest;

/// The pull requests read, at most: the person's recent ones.
const LIMIT: &str = "40";

/// The fields read for each pull request.
const FIELDS: &str = "number,title,state,isDraft,url,headRefName,headRefOid,createdAt,mergedAt,mergeCommit,reviewDecision,mergeStateStatus,statusCheckRollup";

/// The only command run: a list, read-only (no write to GitHub, ever).
pub const ARGS: [&str; 10] = [
    "pr", "list", "--author", "@me", "--state", "all", "--limit", LIMIT, "--json", FIELDS,
];

/// Why pull requests could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// `gh` is not installed: delivery is simply not shown.
    NoGh,
    /// `gh` failed (offline, not logged in…): its message.
    Failed(String),
}

/// Reads the person's pull requests of the repository at `root` on a thread.
/// What a read gives: the pull requests, or why there are none.
pub type Read = Result<Fetched, Unread>;

/// What one read gives: the pull requests, and the unresolved review threads of the open
/// ones (by pull request URL; a pull request whose threads could not be read is absent).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fetched {
    pub prs: Vec<PullRequest>,
    pub threads: Vec<(String, Vec<super::review::Thread>)>,
}

pub fn spawn(root: PathBuf) -> Receiver<Read> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _delivered = tx.send(read(&root));
    });
    rx
}

fn read(root: &Path) -> Read {
    if crate::agents::find_in_path("gh").is_none() {
        return Err(Unread::NoGh);
    }
    let output = std::process::Command::new("gh")
        .args([
            "pr", "list", "--author", "@me", "--state", "all", "--limit", LIMIT, "--json", FIELDS,
        ])
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|err| Unread::Failed(format!("cannot run gh: {err}")))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(Unread::Failed(koon_engine::fit::line(&message, 200)));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let prs = super::parse(&text, koon_engine::time::now())
        .map_err(|err| Unread::Failed(format!("unexpected gh output: {err}")))?;
    let threads = prs
        .iter()
        .filter(|p| matches!(p.state, super::PrState::Open | super::PrState::Draft))
        .filter_map(|p| match threads(root, p) {
            Ok(list) => Some((p.url.clone(), list)),
            Err(err) => {
                koon_engine::errlog::record(
                    "Review threads not read",
                    &format!("{}: {err:#}", p.url),
                );
                None
            }
        })
        .collect();
    Ok(Fetched { prs, threads })
}

/// The unresolved review threads of one pull request (a GraphQL query: a read).
fn threads(root: &Path, pr: &PullRequest) -> anyhow::Result<Vec<super::review::Thread>> {
    let (owner, name) = super::review::repository(&pr.url)
        .ok_or_else(|| anyhow::anyhow!("not a GitHub pull request URL"))?;
    let output = std::process::Command::new("gh")
        .args(["api", "graphql", "-f"])
        .arg(format!("query={}", super::review::QUERY))
        .args([
            "-F",
            &format!("owner={owner}"),
            "-F",
            &format!("name={name}"),
        ])
        .args(["-F", &format!("number={}", pr.number)])
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .output()?;
    anyhow::ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    super::review::parse(&pr.url, &String::from_utf8_lossy(&output.stdout))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_only_github_command_is_a_read() {
        assert_eq!(&super::ARGS[..2], ["pr", "list"]);
        let writes = [
            "create", "edit", "merge", "close", "comment", "review", "api",
        ];
        assert!(super::ARGS.iter().all(|a| !writes.contains(a)));
        let query = super::super::review::QUERY;
        assert!(
            query.starts_with("query(") && !query.contains("mutation"),
            "a read only"
        );
    }
}
