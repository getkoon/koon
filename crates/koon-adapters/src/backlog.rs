//! Backlog.md compatibility. A workspace with a `backlog/` folder shows its tasks as
//! koon tasks; the Markdown files stay the source of truth. Reading parses the files
//! (fast, no process); every change goes through the `backlog` CLI, as Backlog.md asks
//! ("do not edit task files directly").

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result};

use koon_engine::store::{FetchedIssue, TaskStatus};

/// Provider id used for Backlog.md tasks in the store.
pub const PROVIDER: &str = "backlog";

/// Its name where people read it (and in remote plans).
pub const PROVIDER_NAME: &str = "Backlog.md";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backlog {
    /// The folder holding `tasks/` (`backlog/` or `.backlog/`).
    pub dir: PathBuf,
    /// Configured statuses, in workflow order (first: todo, last: done).
    pub statuses: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BacklogTask {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: Option<String>,
    pub labels: Vec<String>,
    pub milestone: Option<String>,
    pub updated: Option<String>,
    /// The tasks this one depends on (they block it).
    pub dependencies: Vec<String>,
    pub path: PathBuf,
}

/// Finds Backlog.md in a workspace: `backlog/config.yml`, `.backlog/config.yml`, or a
/// root `backlog.config.yml` next to a `backlog/` folder.
pub fn find(root: &Path) -> Option<Backlog> {
    let candidates = [
        (
            root.join("backlog"),
            root.join("backlog").join("config.yml"),
        ),
        (
            root.join(".backlog"),
            root.join(".backlog").join("config.yml"),
        ),
        (root.join("backlog"), root.join("backlog.config.yml")),
    ];
    candidates
        .into_iter()
        .find(|(dir, config)| config.is_file() && dir.join("tasks").is_dir())
        .map(|(dir, config)| {
            let text = std::fs::read_to_string(config).unwrap_or_default();
            let statuses = parse_statuses(&text)
                .unwrap_or_else(|| vec!["To Do".into(), "In Progress".into(), "Done".into()]);
            Backlog { dir, statuses }
        })
}

/// `statuses: ["To Do", "In Progress", "Done"]` → the list.
pub fn parse_statuses(config: &str) -> Option<Vec<String>> {
    let line = config
        .lines()
        .find(|l| l.trim_start().starts_with("statuses:"))?;
    let list = line.split_once('[')?.1.rsplit_once(']')?.0;
    let statuses: Vec<String> = list
        .split(',')
        .map(unquote)
        .filter(|s| !s.is_empty())
        .collect();
    (!statuses.is_empty()).then_some(statuses)
}

fn unquote(text: &str) -> String {
    text.trim().trim_matches('"').trim_matches('\'').to_string()
}

/// Parses the YAML front matter of one task file (the simple subset Backlog.md writes).
pub fn parse(text: &str, path: &Path) -> Option<BacklogTask> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut task = BacklogTask {
        id: String::new(),
        title: String::new(),
        status: String::new(),
        priority: None,
        labels: Vec::new(),
        milestone: None,
        updated: None,
        dependencies: Vec::new(),
        path: path.to_path_buf(),
    };
    let mut list_key = String::new();
    for line in lines.take_while(|l| l.trim() != "---") {
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            match list_key.as_str() {
                "labels" => task.labels.push(unquote(item)),
                "dependencies" => task.dependencies.push(unquote(item)),
                _ => {}
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = unquote(value);
        list_key = key.trim().to_string();
        match key.trim() {
            "id" => task.id = value,
            "title" => task.title = value,
            "status" => task.status = value,
            "priority" if !value.is_empty() => task.priority = Some(value),
            "milestone" if !value.is_empty() => task.milestone = Some(value),
            "updated_date" | "created_date"
                if task.updated.is_none() || key.trim() == "updated_date" =>
            {
                task.updated = Some(value);
            }
            _ => {}
        }
    }
    (!task.id.is_empty()).then_some(task)
}

/// Every task file under `<dir>/tasks/`, sorted by id number.
pub fn read_tasks(backlog: &Backlog) -> Result<Vec<BacklogTask>> {
    let folder = backlog.dir.join("tasks");
    let mut tasks: Vec<BacklogTask> = std::fs::read_dir(&folder)
        .with_context(|| format!("cannot read {}", folder.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .filter_map(|p| parse(&std::fs::read_to_string(&p).ok()?, &p))
        .collect();
    tasks.sort_by_key(|t| number(&t.id));
    Ok(tasks)
}

fn number(id: &str) -> u64 {
    id.rsplit('-')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(u64::MAX)
}

/// First configured status is todo, last is done, anything between is in progress.
pub fn category(status: &str, statuses: &[String]) -> TaskStatus {
    match statuses.iter().position(|s| s.eq_ignore_ascii_case(status)) {
        Some(0) => TaskStatus::Todo,
        Some(i) if i + 1 == statuses.len() => TaskStatus::Done,
        Some(_) => TaskStatus::InProgress,
        None if status.to_lowercase().contains("done") => TaskStatus::Done,
        None => TaskStatus::Todo,
    }
}

/// The Backlog.md status name for a koon status.
pub fn status_name(status: TaskStatus, statuses: &[String]) -> String {
    let pick = match status {
        TaskStatus::Todo => statuses.first(),
        TaskStatus::Done => statuses.last(),
        TaskStatus::InProgress => statuses
            .get(1)
            .filter(|_| statuses.len() > 2)
            .or_else(|| statuses.first()),
    };
    pick.cloned().unwrap_or_else(|| status.label().to_string())
}

pub fn to_fetched(task: &BacklogTask, statuses: &[String]) -> FetchedIssue {
    FetchedIssue {
        key: task.id.clone(),
        title: task.title.clone(),
        status: task.status.clone(),
        category: category(&task.status, statuses),
        priority: task.priority.clone(),
        url: Some(task.path.display().to_string()),
        updated_at: task.updated.clone(),
        blocked_by: task.dependencies.clone(),
    }
}

fn cli(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("backlog")
        .args(args)
        .current_dir(root)
        .output()
        .context("the backlog command is not installed: npm i -g backlog.md")?;
    anyhow::ensure!(
        output.status.success(),
        "backlog {}: {}",
        args.first().copied().unwrap_or_default(),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `backlog task edit <id> -s <status>`.
pub fn set_status(root: &Path, id: &str, status: &str) -> Result<()> {
    cli(root, &["task", "edit", id, "-s", status]).map(|_| ())
}

/// `backlog task edit <id> --append-notes <text>`: a comment, kept in the task's notes.
pub fn append_notes(root: &Path, id: &str, text: &str) -> Result<()> {
    cli(root, &["task", "edit", id, "--append-notes", text]).map(|_| ())
}

/// `backlog decision create <title>` with its sections.
pub fn create_decision(
    root: &Path,
    title: &str,
    context: &str,
    decision: &str,
    consequences: &str,
    alternatives: &str,
) -> Result<()> {
    let args = decision_args(title, context, decision, consequences, alternatives);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    cli(root, &args).map(|_| ())
}

/// `backlog decision create`'s arguments: accepted (koon exports confirmed decisions
/// only), and `--` before the title so a title starting with `-` stays a title.
fn decision_args(
    title: &str,
    context: &str,
    decision: &str,
    consequences: &str,
    alternatives: &str,
) -> Vec<String> {
    [
        "decision",
        "create",
        "--status",
        "accepted",
        "--context",
        context,
        "--decision",
        decision,
        "--consequences",
        consequences,
        "--alternatives",
        alternatives,
        "--",
        title,
    ]
    .map(str::to_string)
    .to_vec()
}

/// `backlog task create <title>`.
pub fn create(root: &Path, title: &str) -> Result<()> {
    cli(root, &["task", "create", title, "--plain"]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{category, parse, parse_statuses, status_name};
    use koon_engine::store::TaskStatus;

    const FILE: &str = "---\nid: TASK-20\ntitle: Retry failed webhooks\nstatus: In Progress\nassignee:\n  - '@claude'\ncreated_date: '2026-12-02T17:37:32Z'\nupdated_date: '2026-12-02T19:08:36Z'\nlabels:\n  - quality\n  - review\nmilestone: m-8\ndependencies:\n  - TASK-13\npriority: high\nordinal: 20000\n---\n\n## Description\n";

    #[test]
    fn front_matter_is_parsed() {
        let task = parse(FILE, Path::new("/b/tasks/task-20.md"));
        let task = task.as_ref();
        assert_eq!(task.map(|t| t.id.as_str()), Some("TASK-20"));
        assert_eq!(
            task.map(|t| t.title.as_str()),
            Some("Retry failed webhooks")
        );
        assert_eq!(task.map(|t| t.status.as_str()), Some("In Progress"));
        assert_eq!(task.and_then(|t| t.priority.as_deref()), Some("high"));
        assert_eq!(
            task.map(|t| t.labels.clone()),
            Some(vec!["quality".to_string(), "review".to_string()])
        );
        assert_eq!(task.and_then(|t| t.milestone.as_deref()), Some("m-8"));
        assert_eq!(
            task.and_then(|t| t.updated.as_deref()),
            Some("2026-12-02T19:08:36Z")
        );
    }

    #[test]
    fn statuses_map_by_position() {
        let statuses =
            parse_statuses("statuses: [\"To Do\", \"In Progress\", \"Review\", \"Done\"]")
                .unwrap_or_default();
        assert_eq!(category("To Do", &statuses), TaskStatus::Todo);
        assert_eq!(category("Review", &statuses), TaskStatus::InProgress);
        assert_eq!(category("done", &statuses), TaskStatus::Done);
        assert_eq!(
            status_name(TaskStatus::InProgress, &statuses),
            "In Progress"
        );
        assert_eq!(status_name(TaskStatus::Done, &statuses), "Done");
    }

    #[test]
    fn files_without_front_matter_are_skipped() {
        assert!(parse("# just markdown", Path::new("x.md")).is_none());
    }
}

#[cfg(test)]
mod decision_tests {
    #[test]
    fn a_decision_is_created_accepted_and_its_title_is_never_read_as_an_option() {
        let args = super::decision_args("--force is banned", "c", "d", "q", "a");
        assert!(
            args.windows(2).any(|w| w == ["--status", "accepted"]),
            "{args:?}"
        );
        let title = args.iter().position(|a| a == "--force is banned");
        assert_eq!(title.map(|i| args[i - 1].as_str()), Some("--"), "{args:?}");
    }
}
