//! Backlog.md compatibility through the real binary, on a copy of a backlog folder.

use std::path::Path;
use std::process::Command;

fn work(dir: &Path, data: &Path, args: &[&str]) -> anyhow::Result<String> {
    let out = Command::new(env!("CARGO_BIN_EXE_koon"))
        .args(args)
        .current_dir(dir)
        .env("KOON_DATA_DIR", data)
        .env("KOON_CONFIG_DIR", data)
        .output()?;
    anyhow::ensure!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn backlog_repo() -> anyhow::Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    let tasks = dir.path().join("backlog").join("tasks");
    std::fs::create_dir_all(&tasks)?;
    std::fs::write(
        dir.path().join("backlog").join("config.yml"),
        "project_name: \"T\"\nstatuses: [\"To Do\", \"In Progress\", \"Done\"]\n",
    )?;
    std::fs::write(
        tasks.join("task-1 - Parse-types.md"),
        "---\nid: TASK-1\ntitle: Parse types\nstatus: In Progress\npriority: high\nlabels:\n  - parser\n---\n\n## Description\n",
    )?;
    std::fs::write(
        tasks.join("task-2 - Docs.md"),
        "---\nid: TASK-2\ntitle: Docs\nstatus: To Do\n---\n",
    )?;
    Ok(dir)
}

#[test]
fn backlog_tasks_are_work_tasks_with_their_ids() -> anyhow::Result<()> {
    let repo = backlog_repo()?;
    let data = tempfile::tempdir()?;
    let list = work(repo.path(), data.path(), &["task", "list"])?;
    assert!(
        list.contains("TASK-1") && list.contains("In progress") && list.contains("Parse types"),
        "{list}"
    );
    assert!(list.contains("TASK-2") && list.contains("Todo"), "{list}");
    let shown = work(
        repo.path(),
        data.path(),
        &["task", "show", "TASK-1", "--json"],
    )?;
    let json: serde_json::Value = serde_json::from_str(&shown)?;
    assert_eq!(json["title"], "Parse types");
    assert_eq!(json["source"], "backlog");
    work(
        repo.path(),
        data.path(),
        &[
            "remember",
            "Keep the parser pure",
            "--kind",
            "decision",
            "--task",
            "TASK-1",
        ],
    )?;
    assert!(
        work(repo.path(), data.path(), &["resume", "TASK-1"])?.contains("Keep the parser pure")
    );
    Ok(())
}

#[test]
fn edits_in_the_files_are_reflected_without_duplicates() -> anyhow::Result<()> {
    let repo = backlog_repo()?;
    let data = tempfile::tempdir()?;
    work(repo.path(), data.path(), &["task", "list"])?;
    let file = repo
        .path()
        .join("backlog")
        .join("tasks")
        .join("task-2 - Docs.md");
    std::fs::write(
        &file,
        "---\nid: TASK-2\ntitle: Write the docs\nstatus: Done\n---\n",
    )?;
    let list = work(repo.path(), data.path(), &["task", "list", "--json"])?;
    let tasks: serde_json::Value = serde_json::from_str(&list)?;
    let all = tasks.as_array().cloned().unwrap_or_default();
    assert_eq!(all.len(), 2, "no duplicate after a re-read");
    let docs = all.iter().find(|t| t["title"] == "Write the docs");
    assert_eq!(
        docs.map(|t| t["status"].clone()),
        Some(serde_json::json!("done"))
    );
    Ok(())
}

#[test]
fn backlog_acceptance_criteria_are_proved_by_a_check_or_a_person() -> anyhow::Result<()> {
    let repo = backlog_repo()?;
    std::fs::write(
        repo.path()
            .join("backlog")
            .join("tasks")
            .join("task-1 - Parse-types.md"),
        "---\nid: TASK-1\ntitle: Parse types\nstatus: In Progress\n---\n\n## Acceptance Criteria\n\
         <!-- AC:BEGIN -->\n- [x] #1 NUMBER maps to decimal\n- [ ] #2 Scale is kept\n- [ ] #3 Docs updated\n<!-- AC:END -->\n",
    )?;
    let data = tempfile::tempdir()?;
    work(
        repo.path(),
        data.path(),
        &["checks", "add", "Unit tests", "true"],
    )?;
    let list = work(repo.path(), data.path(), &["criteria", "--task", "TASK-1"])?;
    assert!(
        list.contains("1. NUMBER maps to decimal — checked in its ticket"),
        "{list}"
    );
    work(
        repo.path(),
        data.path(),
        &["criteria", "--task", "TASK-1", "link", "2", "Unit tests"],
    )?;
    work(
        repo.path(),
        data.path(),
        &["criteria", "--task", "TASK-1", "verify", "3"],
    )?;
    let list = work(repo.path(), data.path(), &["criteria", "--task", "TASK-1"])?;
    assert!(
        list.contains("2. Scale is kept — Unit tests not run"),
        "{list}"
    );
    assert!(list.contains("3. Docs updated — verified by"), "{list}");
    Ok(())
}

#[test]
fn a_dependency_shows_as_a_blocker_wherever_the_task_appears() -> anyhow::Result<()> {
    let repo = backlog_repo()?;
    std::fs::write(
        repo.path().join("backlog/tasks/task-2 - Docs.md"),
        "---\nid: TASK-2\ntitle: Docs\nstatus: To Do\ndependencies:\n  - TASK-1\n---\n",
    )?;
    let data = tempfile::tempdir()?;
    let list = work(repo.path(), data.path(), &["task", "list"])?;
    let docs = list
        .lines()
        .find(|l| l.contains("Docs"))
        .unwrap_or_default();
    assert!(
        docs.contains("blocked by TASK-1 Parse types (backlog)"),
        "{list}"
    );
    let shown = work(repo.path(), data.path(), &["task", "show", "TASK-2"])?;
    assert!(shown.contains("Blocked by TASK-1"), "{shown}");
    let card = work(repo.path(), data.path(), &["resume", "TASK-2"])?;
    assert!(
        card.contains("Blocked by") && card.contains("TASK-1"),
        "{card}"
    );
    let parse = list
        .lines()
        .find(|l| l.contains("Parse types"))
        .unwrap_or_default();
    assert!(!parse.contains("blocked"), "{list}");
    Ok(())
}
