//! Claude Code integration through the real binary: hooks, MCP, status line, init.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn work(
    dir: &Path,
    data: &Path,
    args: &[&str],
    stdin: &str,
) -> anyhow::Result<(bool, String, String)> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_koon"))
        .args(args)
        .current_dir(dir)
        .env("KOON_DATA_DIR", data)
        .env("KOON_CONFIG_DIR", data)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut input) = child.stdin.take() {
        input.write_all(stdin.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    Ok((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

fn repo(branch: &str) -> anyhow::Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .output()
    };
    git(&["init", "-q", "-b", branch])?;
    std::fs::write(dir.path().join("main.rs"), "fn main() {}\n")?;
    git(&["add", "."])?;
    git(&[
        "-c",
        "user.email=t@t",
        "-c",
        "user.name=t",
        "commit",
        "-q",
        "-m",
        "init",
    ])?;
    Ok(dir)
}

#[test]
fn session_start_hands_the_card_and_registers_the_session() -> anyhow::Result<()> {
    let repo = repo("feat/T-1-parser")?;
    let data = tempfile::tempdir()?;
    work(repo.path(), data.path(), &["task", "new", "Parser"], "")?;
    work(
        repo.path(),
        data.path(),
        &["remember", "Resolve NUMBER", "--kind", "next"],
        "",
    )?;
    let input = format!(
        r#"{{"session_id":"abc-123","cwd":"{}","hook_event_name":"SessionStart","source":"startup"}}"#,
        repo.path().display()
    );
    let (ok, out, _) = work(repo.path(), data.path(), &["hook", "session-start"], &input)?;
    assert!(ok);
    let json: serde_json::Value = serde_json::from_str(&out)?;
    assert_eq!(json["hookSpecificOutput"]["hookEventName"], "SessionStart");
    assert_eq!(json["hookSpecificOutput"]["sessionTitle"], "T-1 Parser");
    assert!(
        json["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap_or_default()
            .contains("Next       Resolve NUMBER")
    );
    let (_, list, _) = work(repo.path(), data.path(), &["session", "list", "--json"], "")?;
    let sessions: serde_json::Value = serde_json::from_str(&list)?;
    assert_eq!(sessions[0]["native_ref"], "abc-123");
    assert_eq!(
        sessions[0]["state"], "unknown",
        "no process of ours: never 'running'"
    );
    Ok(())
}

#[test]
fn stop_asks_once_when_code_changed_and_nothing_was_remembered() -> anyhow::Result<()> {
    let repo = repo("feat/T-1-parser")?;
    let data = tempfile::tempdir()?;
    work(repo.path(), data.path(), &["task", "new", "Parser"], "")?;
    let start = format!(
        r#"{{"session_id":"s1","cwd":"{}","source":"startup"}}"#,
        repo.path().display()
    );
    work(repo.path(), data.path(), &["hook", "session-start"], &start)?;
    let stop = format!(
        r#"{{"session_id":"s1","cwd":"{}","stop_hook_active":false}}"#,
        repo.path().display()
    );
    let (_, unchanged, _) = work(repo.path(), data.path(), &["hook", "stop"], &stop)?;
    assert!(
        unchanged.trim().is_empty(),
        "no change, no nudge: {unchanged}"
    );
    std::fs::write(repo.path().join("main.rs"), "// changed\nfn main() {}\n")?;
    let (_, first, _) = work(repo.path(), data.path(), &["hook", "stop"], &stop)?;
    let json: serde_json::Value = serde_json::from_str(&first)?;
    assert_eq!(json["decision"], "block");
    let (_, second, _) = work(repo.path(), data.path(), &["hook", "stop"], &stop)?;
    assert!(second.trim().is_empty(), "only once: {second}");
    Ok(())
}

#[test]
fn successful_test_commands_become_observed_evidence() -> anyhow::Result<()> {
    let repo = repo("feat/T-1-parser")?;
    let data = tempfile::tempdir()?;
    work(repo.path(), data.path(), &["task", "new", "Parser"], "")?;
    let input = format!(
        r#"{{"cwd":"{}","tool_name":"Bash","tool_input":{{"command":"cargo test --all"}},"tool_response":{{"stdout":"ok","stderr":"","interrupted":false}}}}"#,
        repo.path().display()
    );
    work(repo.path(), data.path(), &["hook", "post-tool-use"], &input)?;
    let other = input.replace("cargo test --all", "ls -la");
    work(repo.path(), data.path(), &["hook", "post-tool-use"], &other)?;
    let (_, card, _) = work(repo.path(), data.path(), &["resume"], "")?;
    assert!(
        card.contains("cargo test --all passed")
            && card.contains("(current)")
            && !card.contains("ls -la"),
        "{card}"
    );
    Ok(())
}

#[test]
fn a_claim_of_done_is_kept_as_declared_never_verified() -> anyhow::Result<()> {
    let repo = repo("feat/T-1-parser")?;
    let data = tempfile::tempdir()?;
    work(repo.path(), data.path(), &["task", "new", "Parser"], "")?;
    let start = format!(
        r#"{{"session_id":"s1","cwd":"{}","source":"startup"}}"#,
        repo.path().display()
    );
    work(repo.path(), data.path(), &["hook", "session-start"], &start)?;
    let transcript = data.path().join("s1.jsonl");
    std::fs::write(
        &transcript,
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Refactored the parser. All tests pass."}]}}"#,
    )?;
    let stop = format!(
        r#"{{"session_id":"s1","cwd":"{}","stop_hook_active":true,"transcript_path":"{}"}}"#,
        repo.path().display(),
        transcript.display()
    );
    // stop_hook_active: the second stop of a turn records nothing.
    work(repo.path(), data.path(), &["hook", "stop"], &stop)?;
    let stop = stop.replace("\"stop_hook_active\":true", "\"stop_hook_active\":false");
    work(repo.path(), data.path(), &["hook", "stop"], &stop)?;
    work(repo.path(), data.path(), &["hook", "stop"], &stop)?;
    let (_, card, _) = work(repo.path(), data.path(), &["resume"], "")?;
    assert_eq!(
        card.matches("Claude says: Refactored the parser").count()
            + card.matches("Claude says: All tests pass").count(),
        1,
        "once: {card}"
    );
    Ok(())
}

#[test]
fn project_notes_come_from_the_cli_and_the_mcp_tool() -> anyhow::Result<()> {
    let repo = repo("main")?;
    let data = tempfile::tempdir()?;
    work(
        repo.path(),
        data.path(),
        &[
            "remember",
            "SQLite is the source of truth",
            "--kind",
            "decision",
            "--project",
            "--actor",
            "me",
        ],
        "",
    )?;
    let calls = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"koon_remember","arguments":{"text":"A full Git client was rejected","kind":"dead_end","project":true}}}"#,
    ]
    .join("\n");
    work(repo.path(), data.path(), &["mcp"], &calls)?;
    let (_, list, _) = work(repo.path(), data.path(), &["memory", "@project"], "")?;
    assert!(
        list.contains("SQLite is the source of truth")
            && list.contains("A full Git client was rejected"),
        "{list}"
    );
    Ok(())
}

#[test]
fn hooks_never_fail_loudly_outside_a_repository() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let (ok, out, _) = work(dir.path(), data.path(), &["hook", "stop"], "not json")?;
    assert!(ok && out.trim().is_empty());
    let (ok, _, _) = work(dir.path(), data.path(), &["statusline"], "{}")?;
    assert!(ok);
    Ok(())
}

#[test]
fn mcp_server_lists_and_calls_tools() -> anyhow::Result<()> {
    let repo = repo("feat/T-1-parser")?;
    let data = tempfile::tempdir()?;
    work(repo.path(), data.path(), &["task", "new", "Parser"], "")?;
    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"koon_remember","arguments":{"text":"Keep the JDBC layer","kind":"decision"}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"koon_resume","arguments":{}}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"nope"}"#,
    ];
    let (ok, out, err) = work(
        repo.path(),
        data.path(),
        &["mcp"],
        &(requests.join("\n") + "\n"),
    )?;
    assert!(ok, "{err}");
    let replies: Vec<serde_json::Value> = out
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    assert_eq!(replies.len(), 5, "the notification gets no reply");
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "koon");
    let names: Vec<&str> = replies[1]["result"]["tools"]
        .as_array()
        .map(|t| t.iter().filter_map(|x| x["name"].as_str()).collect())
        .unwrap_or_default();
    assert_eq!(names, ["koon_remember", "koon_resume", "koon_evidence"]);
    assert!(
        replies[2]["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .starts_with("Remembered #1")
    );
    assert!(
        replies[3]["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .contains("Decided    Keep the JDBC layer")
    );
    assert_eq!(replies[4]["error"]["code"], -32601);
    Ok(())
}

#[test]
fn statusline_shows_task_next_and_counts_and_keeps_an_existing_line() -> anyhow::Result<()> {
    let repo = repo("feat/T-1-parser")?;
    let data = tempfile::tempdir()?;
    work(repo.path(), data.path(), &["task", "new", "Parser"], "")?;
    work(
        repo.path(),
        data.path(),
        &["remember", "Resolve NUMBER", "--kind", "next"],
        "",
    )?;
    work(
        repo.path(),
        data.path(),
        &["remember", "TypeMap fails", "--kind", "dead-end"],
        "",
    )?;
    let input = format!(
        r#"{{"cwd":"{}","workspace":{{"current_dir":"{}"}}}}"#,
        repo.path().display(),
        repo.path().display()
    );
    let (_, out, _) = work(
        repo.path(),
        data.path(),
        &["statusline", "--then", "echo previous line"],
        &input,
    )?;
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.first().copied(), Some("previous line"));
    let ours = lines.get(1).copied().unwrap_or_default();
    assert!(
        ours.contains("T-1 Parser") && ours.contains("next: Resolve NUMBER") && ours.contains("✕1"),
        "{ours}"
    );
    Ok(())
}

#[test]
fn init_composes_with_an_existing_status_line_and_keeps_a_backup() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let settings = dir.path().join("settings.json");
    std::fs::write(
        &settings,
        r#"{"model":"opus","statusLine":{"type":"command","command":"~/bin/line.sh"}}"#,
    )?;
    let (ok, out, err) = work(
        dir.path(),
        dir.path(),
        &["init", "--settings", &settings.to_string_lossy(), "--yes"],
        "",
    )?;
    assert!(ok, "{err}");
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&settings)?)?;
    assert_eq!(
        json["statusLine"]["command"],
        "koon statusline --then '~/bin/line.sh'"
    );
    assert_eq!(json["model"], "opus");
    assert!(
        dir.path().join("settings.json.before-koon-init").exists()
            && out.contains("claude plugin install koon@koon-local")
    );
    let (_, again, _) = work(
        dir.path(),
        dir.path(),
        &["init", "--settings", &settings.to_string_lossy(), "--yes"],
        "",
    )?;
    assert!(again.contains("already set"));
    let (_, refused, _) = work(
        dir.path(),
        dir.path(),
        &[
            "init",
            "--settings",
            &dir.path().join("new.json").to_string_lossy(),
        ],
        "n\n",
    )?;
    assert!(
        refused.contains("Nothing changed") && !dir.path().join("new.json").exists(),
        "asks first"
    );
    Ok(())
}

fn hook(repo: &Path, data: &Path, event: &str, json: &str) -> anyhow::Result<()> {
    let (ok, _, err) = work(repo, data, &["hook", event], json)?;
    assert!(ok, "koon hook {event} failed: {err}");
    Ok(())
}

fn attention_of(repo: &Path, data: &Path) -> anyhow::Result<serde_json::Value> {
    let (_, out, _) = work(repo, data, &["session", "list", "--json"], "")?;
    let list: serde_json::Value = serde_json::from_str(&out)?;
    Ok(list[0]["attention"].clone())
}

#[test]
fn notifications_record_why_a_session_waits_and_work_clears_it() -> anyhow::Result<()> {
    let repo = repo("main")?;
    let data = tempfile::tempdir()?;
    let cwd = repo.path().display();
    let base = |event: &str, extra: &str| {
        format!(r#"{{"session_id":"s-1","cwd":"{cwd}","hook_event_name":"{event}"{extra}}}"#)
    };
    // A notification for a session work never saw registers it.
    hook(
        repo.path(),
        data.path(),
        "notification",
        &base(
            "Notification",
            r#","message":"Claude needs your permission to use Bash","notification_type":"permission_prompt""#,
        ),
    )?;
    let attention = attention_of(repo.path(), data.path())?;
    assert_eq!(attention["reason"], "permission");
    assert_eq!(
        attention["message"],
        "Claude needs your permission to use Bash"
    );

    // The person answers: the next prompt clears it.
    hook(
        repo.path(),
        data.path(),
        "user-prompt-submit",
        &base("UserPromptSubmit", r#","prompt":"yes""#),
    )?;
    assert!(attention_of(repo.path(), data.path())?.is_null());

    // A permission request is recorded at once (the notification comes ~6 s later).
    hook(
        repo.path(),
        data.path(),
        "permission-request",
        &base("PermissionRequest", r#","tool_name":"Bash""#),
    )?;
    assert_eq!(
        attention_of(repo.path(), data.path())?["reason"],
        "permission"
    );
    // A tool that ran means the agent works again: cleared.
    hook(
        repo.path(),
        data.path(),
        "post-tool-use",
        &base("PostToolUse", r#","tool_name":"Read""#),
    )?;
    assert!(attention_of(repo.path(), data.path())?.is_null());

    for (kind, reason) in [
        ("idle_prompt", "idle"),
        ("elicitation_dialog", "question"),
        ("agent_needs_input", "question"),
    ] {
        let extra = format!(r#","message":"m","notification_type":"{kind}""#);
        hook(
            repo.path(),
            data.path(),
            "notification",
            &base("Notification", &extra),
        )?;
        assert_eq!(
            attention_of(repo.path(), data.path())?["reason"],
            reason,
            "{kind}"
        );
    }
    // Notifications that ask nothing of the person change nothing.
    hook(
        repo.path(),
        data.path(),
        "user-prompt-submit",
        &base("UserPromptSubmit", r#","prompt":"go""#),
    )?;
    hook(
        repo.path(),
        data.path(),
        "notification",
        &base(
            "Notification",
            r#","message":"ok","notification_type":"auth_success""#,
        ),
    )?;
    assert!(attention_of(repo.path(), data.path())?.is_null());
    Ok(())
}

#[test]
fn each_finished_turn_leaves_a_checkpoint_in_the_timeline_and_the_card() -> anyhow::Result<()> {
    let repo = repo("feat/T-1-parser")?;
    let data = tempfile::tempdir()?;
    work(repo.path(), data.path(), &["task", "new", "Parser"], "")?;
    let start = format!(
        r#"{{"session_id":"s1","cwd":"{}","source":"startup"}}"#,
        repo.path().display()
    );
    work(repo.path(), data.path(), &["hook", "session-start"], &start)?;
    let transcript = repo.path().join("t.jsonl");
    let late = "2999-01-01T00:00:00Z";
    std::fs::write(
        &transcript,
        format!(
            r#"{{"type":"assistant","timestamp":"{late}","message":{{"id":"m","content":[{{"type":"tool_use","name":"Edit","input":{{"file_path":"src/parser.rs"}}}}]}}}}
{{"type":"user","timestamp":"{late}","message":{{"content":[{{"type":"tool_result","is_error":true,"content":"boom"}}]}}}}
"#
        ),
    )?;
    let stop = format!(
        r#"{{"session_id":"s1","cwd":"{}","stop_hook_active":false,"transcript_path":"{}"}}"#,
        repo.path().display(),
        transcript.display()
    );
    work(repo.path(), data.path(), &["hook", "stop"], &stop)?;
    let (_, show, _) = work(repo.path(), data.path(), &["task", "show", "T-1"], "")?;
    assert!(
        show.contains("Timeline") && show.contains("src/parser.rs") && show.contains("1 error(s)"),
        "{show}"
    );
    let (_, card, _) = work(repo.path(), data.path(), &["resume"], "")?;
    assert!(
        card.contains("Last turn") && card.contains("parser.rs"),
        "{card}"
    );
    Ok(())
}

/// The keys of a real Claude Code `Notification` payload, captured on 2026-12-04
/// (docs/agent-data.md); paths and ids replaced.
#[test]
fn a_captured_idle_notification_is_read_as_it_comes() -> anyhow::Result<()> {
    let repo = repo("main")?;
    let data = tempfile::tempdir()?;
    let payload = format!(
        r#"{{"session_id":"7f0c","transcript_path":"/h/.claude/projects/x/7f0c.jsonl","cwd":"{}","scratchpad_dir":"/tmp/s","prompt_id":"p-1","hook_event_name":"Notification","message":"Claude is waiting for your input","notification_type":"idle_prompt"}}"#,
        repo.path().display()
    );
    hook(repo.path(), data.path(), "notification", &payload)?;
    let attention = attention_of(repo.path(), data.path())?;
    assert_eq!(attention["reason"], "idle");
    assert_eq!(attention["message"], "Claude is waiting for your input");
    Ok(())
}
