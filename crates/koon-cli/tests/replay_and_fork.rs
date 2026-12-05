//! Replay and fork through the real binary, on the same store as every other command.

use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn koon(dir: &Path, data: &Path, args: &[&str]) -> anyhow::Result<(bool, String)> {
    let out = Command::new(env!("CARGO_BIN_EXE_koon"))
        .args(args)
        .current_dir(dir)
        .env("KOON_DATA_DIR", data)
        .env("KOON_CONFIG_DIR", data)
        .output()?;
    Ok((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    ))
}

#[test]
fn replay_reads_the_tasks_every_other_command_writes() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    assert!(git(dir.path(), &["init", "-q"]));
    let (ok, _) = koon(dir.path(), data.path(), &["task", "new", "Parser"])?;
    assert!(ok, "{dir:?}");
    let (ok, out) = koon(dir.path(), data.path(), &["replay", "T-1"])?;
    assert!(
        ok && out.starts_with("T-1 · 0 step(s)"),
        "the same store: {out}"
    );
    Ok(())
}

#[test]
fn a_fork_in_a_new_worktree_is_one_step() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let parent = tempfile::tempdir()?;
    let repo = parent.path().join("app");
    std::fs::create_dir_all(&repo)?;
    assert!(git(&repo, &["init", "-q"]));
    assert!(git(
        &repo,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init"
        ]
    ));
    let repo = repo.canonicalize()?;
    let sessions = home.path().join(".claude/projects/app");
    std::fs::create_dir_all(&sessions)?;
    std::fs::write(
        sessions.join("abcdef12-0000-0000-0000-000000000000.jsonl"),
        format!(
            "{{\"type\":\"user\",\"cwd\":\"{}\",\"message\":{{\"content\":\"Parse the dates\"}}}}\n",
            repo.display()
        ),
    )?;
    // A stand-in for Claude Code: it writes where it ran and with what.
    let bin = home.path().join("bin");
    std::fs::create_dir_all(&bin)?;
    let seen = home.path().join("seen");
    std::fs::write(
        bin.join("claude"),
        format!("#!/bin/sh\npwd > {0}\necho \"$@\" >> {0}\n", seen.display()),
    )?;
    std::process::Command::new("chmod")
        .arg("+x")
        .arg(bin.join("claude"))
        .status()?;
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new(env!("CARGO_BIN_EXE_koon"))
        .args(["fork", "abcdef12", "--worktree"])
        .current_dir(&repo)
        .env("HOME", home.path())
        .env("PATH", path)
        .env("KOON_DATA_DIR", data.path())
        .env("KOON_CONFIG_DIR", data.path())
        .output()?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let seen = std::fs::read_to_string(&seen)?;
    let mut lines = seen.lines();
    let ran_in = lines.next().unwrap_or_default();
    assert!(
        ran_in.starts_with(&format!("{}-fork", repo.display())),
        "a new worktree next to the repo: {seen}"
    );
    assert!(
        seen.contains("--resume abcdef12-0000-0000-0000-000000000000 --fork-session --session-id"),
        "{seen}"
    );
    Ok(())
}
