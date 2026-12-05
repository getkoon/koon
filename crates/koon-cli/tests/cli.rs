//! The CLI on a real temporary Git repository, with isolated data and config.

use std::path::Path;
use std::process::{Command, Output};

fn work(dir: &Path, data: &Path, args: &[&str]) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_koon"))
        .args(args)
        .current_dir(dir)
        .env("KOON_DATA_DIR", data)
        .env("KOON_CONFIG_DIR", data)
        .output();
    match output {
        Ok(o) => o,
        Err(err) => Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: err.to_string().into_bytes(),
        },
    }
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn tasks_and_plan_through_the_cli_with_json() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let created = work(
        repo.path(),
        data.path(),
        &[
            "task",
            "new",
            "Parse Oracle types",
            "--description",
            "NUMBER(p,s)",
        ],
    );
    assert!(
        created.status.success() && text(&created).contains("T-1 created"),
        "{created:?}"
    );
    let list = work(repo.path(), data.path(), &["task", "list", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&text(&list))?;
    assert_eq!(json[0]["title"], "Parse Oracle types");
    assert_eq!(json[0]["status"], "todo");
    let show = work(repo.path(), data.path(), &["task", "show", "T-1", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&text(&show))?;
    assert_eq!(json["key"], "T-1");
    assert_eq!(json["id"], 1);
    assert_eq!(json["description"], "NUMBER(p,s)");
    assert!(
        json["plan"].as_array().is_some_and(Vec::is_empty),
        "a task without plan is normal"
    );
    Ok(())
}

#[test]
fn changes_are_read_only_and_listed_with_kinds() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    assert!(git(repo.path(), &["init", "-q", "-b", "main"]));
    assert!(git(
        repo.path(),
        &[
            "-c",
            "user.email=t@t",
            "-c",
            "user.name=t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init"
        ]
    ));
    std::fs::write(repo.path().join("tracked.txt"), "one\n")?;
    assert!(git(repo.path(), &["add", "tracked.txt"]));
    assert!(git(
        repo.path(),
        &[
            "-c",
            "user.email=t@t",
            "-c",
            "user.name=t",
            "commit",
            "-q",
            "-m",
            "add"
        ]
    ));
    std::fs::write(repo.path().join("tracked.txt"), "one\ntwo\n")?;
    std::fs::write(repo.path().join("new.txt"), "fresh\n")?;
    let head_before = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo.path())
        .output()?
        .stdout;

    let out = work(repo.path(), data.path(), &["changes", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&text(&out))?;
    let files = json["files"].as_array().cloned().unwrap_or_default();
    let kind = |path: &str| {
        files
            .iter()
            .find(|f| f["path"] == path)
            .map(|f| f["kind"].clone())
    };
    assert_eq!(kind("tracked.txt"), Some(serde_json::json!("modified")));
    assert_eq!(kind("new.txt"), Some(serde_json::json!("untracked")));
    assert_eq!(
        files
            .iter()
            .find(|f| f["path"] == "tracked.txt")
            .map(|f| f["added"].clone()),
        Some(serde_json::json!(1))
    );

    let diff = koon::git::diff(
        repo.path(),
        &koon::git::FileChange {
            path: "tracked.txt".into(),
            kind: koon::git::ChangeKind::Modified,
            added: None,
            removed: None,
        },
    )?;
    assert!(diff.contains("+two"), "{diff}");
    let head_after = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo.path())
        .output()?
        .stdout;
    assert_eq!(head_before, head_after, "nothing was committed");
    Ok(())
}

#[test]
fn outside_git_changes_says_so_and_status_still_works() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let out = work(dir.path(), data.path(), &["changes"]);
    assert!(
        !out.status.success()
            && String::from_utf8_lossy(&out.stderr).contains("not a Git repository")
    );
    let status = work(dir.path(), data.path(), &["status"]);
    assert!(
        status.status.success() && text(&status).contains("no Git"),
        "{status:?}"
    );
    Ok(())
}

#[test]
fn doctor_prints_one_line_per_check() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let out = text(&work(dir.path(), data.path(), &["doctor"]));
    for check in ["storage", "settings", "git", "claude", "codex", "opencode"] {
        assert!(
            out.lines().any(|l| l.contains(check)),
            "missing {check}:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn workspaces_are_remembered_separately() -> anyhow::Result<()> {
    let a = tempfile::tempdir()?;
    let b = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    assert!(
        work(a.path(), data.path(), &["task", "new", "Only in A"])
            .status
            .success()
    );
    let in_b = text(&work(b.path(), data.path(), &["task", "list"]));
    assert!(in_b.contains("No task yet"), "{in_b}");
    let list = text(&work(a.path(), data.path(), &["workspace", "list"]));
    assert_eq!(list.lines().count(), 2, "{list}");
    Ok(())
}

/// A fake agent: records its arguments, prints them, exits with the given code.
fn fake_agent(bin: &Path, name: &str, exit: i32) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let path = bin.join(name);
    std::fs::write(
        &path,
        format!("#!/bin/sh\necho \"FAKE {name} $*\" >> \"$FAKE_LOG\"\nexit {exit}\n"),
    )?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}

fn work_with_path(dir: &Path, data: &Path, bin: &Path, log: &Path, args: &[&str]) -> Output {
    let path = format!("{}:/usr/bin:/bin", bin.display());
    Command::new(env!("CARGO_BIN_EXE_koon"))
        .args(args)
        .current_dir(dir)
        .env("KOON_DATA_DIR", data)
        .env("KOON_CONFIG_DIR", data)
        .env("PATH", path)
        .env("FAKE_LOG", log)
        .output()
        .unwrap_or_else(|err| Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: err.to_string().into_bytes(),
        })
}

#[test]
fn session_new_prints_the_banner_records_the_session_and_resumes_it() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let bin = tempfile::tempdir()?;
    let log = bin.path().join("log");
    fake_agent(bin.path(), "claude", 0)?;
    assert!(
        work(
            repo.path(),
            data.path(),
            &[
                "task",
                "new",
                "Banner task",
                "--description",
                "Shown before the agent"
            ]
        )
        .status
        .success()
    );

    let out = work_with_path(
        repo.path(),
        data.path(),
        bin.path(),
        &log,
        &[
            "session", "new", "--agent", "claude", "--task", "T-1", "--prompt", "go",
        ],
    );
    let stdout = text(&out);
    assert!(out.status.success(), "{out:?}");
    assert!(
        stdout.contains("T-1")
            && stdout.contains("Banner task")
            && stdout.contains("Shown before the agent"),
        "banner: {stdout}"
    );
    assert!(stdout.contains("S-1 ended · exit 0"), "{stdout}");

    let list = work(repo.path(), data.path(), &["session", "list", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&text(&list))?;
    let id = json[0]["native_ref"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(json[0]["state"], "exited");
    assert_eq!(json[0]["task_id"], 1);
    assert_eq!(
        json[0]["resume"],
        serde_json::json!(["claude", "--resume", id])
    );

    assert!(
        work_with_path(
            repo.path(),
            data.path(),
            bin.path(),
            &log,
            &["session", "resume", "S-1"]
        )
        .status
        .success()
    );
    let calls = std::fs::read_to_string(&log)?;
    assert!(
        calls.contains(&format!("FAKE claude --session-id {id} -n Banner task go")),
        "{calls}"
    );
    assert!(
        calls.contains(&format!("FAKE claude --resume {id}")),
        "{calls}"
    );
    Ok(())
}

#[test]
fn banner_off_and_unknown_ids_are_respected() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let bin = tempfile::tempdir()?;
    let log = bin.path().join("log");
    fake_agent(bin.path(), "codex", 3)?;
    std::fs::write(data.path().join("config.toml"), "banner = false\n")?;
    assert!(
        work(repo.path(), data.path(), &["task", "new", "Quiet"])
            .status
            .success()
    );
    let out = work_with_path(
        repo.path(),
        data.path(),
        bin.path(),
        &log,
        &["session", "new", "--agent", "codex", "--task", "T-1"],
    );
    let stdout = text(&out);
    assert!(!stdout.contains("Quiet"), "banner = off: {stdout}");
    assert!(stdout.contains("exit 3"), "{stdout}");
    let resume = work_with_path(
        repo.path(),
        data.path(),
        bin.path(),
        &log,
        &["session", "resume", "S-1"],
    );
    assert!(
        !resume.status.success()
            && String::from_utf8_lossy(&resume.stderr).contains("cannot be resumed"),
        "{resume:?}"
    );
    Ok(())
}

#[test]
fn attach_and_status_json() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let bin = tempfile::tempdir()?;
    let log = bin.path().join("log");
    fake_agent(bin.path(), "claude", 0)?;
    assert!(
        work_with_path(
            repo.path(),
            data.path(),
            bin.path(),
            &log,
            &["session", "new"]
        )
        .status
        .success()
    );
    assert!(
        work(repo.path(), data.path(), &["task", "new", "Later"])
            .status
            .success()
    );
    let attach = work(repo.path(), data.path(), &["task", "attach", "S-1", "T-1"]);
    assert!(text(&attach).contains("attached to T-1"), "{attach:?}");
    let status: serde_json::Value = serde_json::from_str(&text(&work(
        repo.path(),
        data.path(),
        &["status", "--json"],
    )))?;
    assert_eq!(status["last_session"]["key"], "S-1");
    assert_eq!(status["last_session"]["task_id"], 1);
    assert_eq!(status["tasks_todo"], 1);
    Ok(())
}

#[test]
fn resuming_with_an_uninstalled_agent_says_what_to_do() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let bin = tempfile::tempdir()?;
    let empty_bin = tempfile::tempdir()?;
    let log = bin.path().join("log");
    fake_agent(bin.path(), "claude", 0)?;
    assert!(
        work_with_path(
            repo.path(),
            data.path(),
            bin.path(),
            &log,
            &["session", "new"]
        )
        .status
        .success()
    );
    let out = work_with_path(
        repo.path(),
        data.path(),
        empty_bin.path(),
        &log,
        &["session", "resume", "S-1"],
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success()
            && stderr.contains("claude — not found in PATH. Choose another agent or install it."),
        "{stderr}"
    );
    Ok(())
}

#[test]
fn switching_agent_hands_the_resume_card_over() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let bin = tempfile::tempdir()?;
    let log = bin.path().join("log");
    fake_agent(bin.path(), "claude", 0)?;
    fake_agent(bin.path(), "codex", 0)?;
    assert!(git(repo.path(), &["init", "-q", "-b", "feat/T-1-jdbc"]));
    assert!(
        work(repo.path(), data.path(), &["task", "new", "JDBC types"])
            .status
            .success()
    );
    assert!(
        work_with_path(
            repo.path(),
            data.path(),
            bin.path(),
            &log,
            &["session", "new", "--agent", "claude", "--task", "T-1"]
        )
        .status
        .success()
    );
    let remembered = work(
        repo.path(),
        data.path(),
        &[
            "remember",
            "sqlx offline breaks CI",
            "--kind",
            "dead-end",
            "--actor",
            "claude",
        ],
    );
    assert!(
        text(&remembered).contains("on T-1"),
        "branch T-1 resolves the task: {remembered:?}"
    );
    assert!(
        work_with_path(
            repo.path(),
            data.path(),
            bin.path(),
            &log,
            &["session", "new", "--agent", "codex", "--task", "T-1"]
        )
        .status
        .success()
    );
    let calls = std::fs::read_to_string(&log)?;
    let codex_call = calls
        .lines()
        .find(|l| l.starts_with("FAKE codex"))
        .unwrap_or_default();
    assert!(
        codex_call.contains("Resume card from previous sessions"),
        "{calls}"
    );
    let card = text(&work(repo.path(), data.path(), &["resume"]));
    assert!(
        card.contains("Don't redo sqlx offline breaks CI")
            && card.contains("2 session(s): claude → codex"),
        "{card}"
    );
    Ok(())
}

#[test]
fn koon_recipe_names_the_recipes_when_one_is_missing() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    std::fs::create_dir(dir.path().join(".koon"))?;
    std::fs::write(
        dir.path().join(".koon/recipes.toml"),
        "[[recipe]]\nname = \"Plan\"\nagent = \"claude\"\n",
    )?;
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_koon"))
        .args(["recipe", "Nope"])
        .current_dir(dir.path())
        .env("KOON_DATA_DIR", data.path())
        .env("KOON_CONFIG_DIR", data.path())
        .output()?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(
        stderr.contains("No recipe named 'Nope'") && stderr.contains("Plan"),
        "{stderr}"
    );
    Ok(())
}

#[test]
fn health_says_when_a_check_fails_on_this_code_and_where_to_look() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let dir = repo.path();
    assert!(git(dir, &["init", "-q"]));
    std::fs::create_dir_all(dir.join(".koon"))?;
    std::fs::write(
        dir.join(".koon/checks.toml"),
        "[[check]]\nname = \"lint\"\ncommand = \"false\"\nkind = \"lint\"\n",
    )?;
    std::fs::write(dir.join(".gitignore"), ".koon/\n")?;
    assert!(git(dir, &["add", "."]));
    assert!(git(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "init"
        ]
    ));
    // Without a task, the run is recorded on the branch.
    work(dir, data.path(), &["verify"]);
    let after = text(&work(dir, data.path(), &["health"]));
    assert!(
        after.contains("✗ checks 1 failing") && after.contains("→ koon verify"),
        "{after}"
    );
    Ok(())
}

#[test]
fn a_promoted_bookmark_becomes_a_note_pointing_to_its_message() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let registry = koon::store::Registry::open(&koon::paths::registry_db(data.path()))?;
    registry.add_bookmark(
        "claude",
        "sess-1",
        "/t/sess-1.jsonl",
        "Keep the JDBC pool at 20",
    )?;
    let id = registry.bookmarks()?.first().map_or(0, |b| b.id);
    let out = work(
        repo.path(),
        data.path(),
        &["bookmark", "promote", &id.to_string(), "--kind", "decision"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let notes: serde_json::Value = serde_json::from_str(&text(&work(
        repo.path(),
        data.path(),
        &["memory", "@project", "--json"],
    )))?;
    let note = &notes[0];
    assert_eq!(note["kind"], "decision");
    assert_eq!(note["text"], "Keep the JDBC pool at 20");
    assert_eq!(note["origin"]["session"], "sess-1");
    assert_eq!(note["origin"]["file"], "/t/sess-1.jsonl");
    Ok(())
}

#[test]
fn trackers_say_how_to_connect_and_keep_this_workspace_filter() -> anyhow::Result<()> {
    let repo = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let status = work(repo.path(), data.path(), &["tracker", "status"]);
    let out = text(&status);
    assert!(status.status.success(), "{status:?}");
    assert!(
        out.contains("linear   not connected · koon tracker connect linear"),
        "{out}"
    );
    assert!(
        out.contains("jira     not connected · koon tracker connect jira"),
        "{out}"
    );
    // A filter is kept per workspace even before the tracker is connected; no sync runs.
    let filtered = work(
        repo.path(),
        data.path(),
        &["tracker", "filter", "jira", "orb"],
    );
    assert!(
        text(&filtered).contains("Jira here: ORB only"),
        "{filtered:?}"
    );
    let config = std::fs::read_to_string(data.path().join("config.toml"))?;
    assert!(config.contains("jira-project = \"ORB\""), "{config}");
    let unknown = work(repo.path(), data.path(), &["tracker", "filter", "trello"]);
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("linear or jira"));
    Ok(())
}

#[test]
fn a_sync_with_no_tracker_and_no_git_says_there_is_nothing() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let synced = work(dir.path(), data.path(), &["tracker", "sync"]);
    assert!(synced.status.success(), "{synced:?}");
    assert_eq!(text(&synced).trim(), "0 issues · 0 pull requests");
    Ok(())
}
