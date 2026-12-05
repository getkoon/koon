use super::{Step, Tokens, parse};
use crate::agents::AgentKind;

fn lines(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines().map(str::to_string)
}

#[test]
fn claude_code_counts_each_response_once_and_names_files_commands_errors() {
    let transcript = r#"{"type":"user","timestamp":"2026-12-04T09:00:00Z","message":{"role":"user","content":"Fix the pool"}}
{"type":"assistant","timestamp":"2026-12-04T09:00:05Z","message":{"id":"m1","model":"claude-opus-5-5","usage":{"input_tokens":100,"output_tokens":20,"cache_read_input_tokens":1000,"cache_creation_input_tokens":50},"content":[{"type":"tool_use","name":"Bash","input":{"command":"cargo test"}}]}}
{"type":"assistant","timestamp":"2026-12-04T09:00:06Z","message":{"id":"m1","model":"claude-opus-5-5","usage":{"input_tokens":100,"output_tokens":20,"cache_read_input_tokens":1000,"cache_creation_input_tokens":50},"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"src/pool.rs"}}]}}
{"type":"user","timestamp":"2026-12-04T09:00:09Z","message":{"role":"user","content":[{"type":"tool_result","is_error":true,"content":"error[E0425]: cannot find value"}]}}
not json"#;
    let a = parse(AgentKind::Claude, lines(transcript));
    assert_eq!(
        a.tokens,
        Tokens {
            input: 100,
            output: 20,
            cache_read: 1000,
            cache_write: 50,
            reasoning: 0
        },
        "one response written on two lines counts once"
    );
    assert_eq!(a.models, ["claude-opus-5-5"]);
    assert_eq!(a.files, ["src/pool.rs"]);
    assert_eq!(a.commands(), ["cargo test"]);
    assert_eq!(a.errors(), 1);
    assert_eq!(a.events.first().map(|e| e.step.clone()), Some(Step::Prompt));
    let at = koon_engine::time::parse_iso("2026-12-04T09:00:06Z").unwrap_or(0);
    let turn = a.since(at);
    assert_eq!(
        turn.files,
        ["src/pool.rs"],
        "only what happened from then on"
    );
    assert_eq!((turn.commands, turn.errors), (0, 1));
}

#[test]
fn codex_keeps_the_last_running_total_and_reads_patches_and_exit_codes() {
    let transcript = r#"{"type":"turn_context","payload":{"model":"gpt-5.5-codex"}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":500,"cached_input_tokens":300,"output_tokens":80,"reasoning_output_tokens":30,"total_tokens":580}}}}
{"type":"response_item","timestamp":"2026-12-04T09:01:00Z","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"cargo\",\"test\"]}"}}
{"type":"response_item","payload":{"type":"function_call_output","output":"Exit code: 101\nerror: test failed"}}
{"type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch\n*** Update File: src/lib.rs\n@@\n*** Add File: src/new.rs\n*** End Patch"}}
{"type":"event_msg","payload":{"type":"task_started"}}
{"type":"event_msg","payload":{"type":"task_complete"}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":900,"cached_input_tokens":600,"output_tokens":120,"reasoning_output_tokens":40,"total_tokens":1020}}}}"#;
    let a = parse(AgentKind::Codex, lines(transcript));
    assert_eq!(
        a.tokens,
        Tokens {
            input: 300,
            output: 80,
            cache_read: 600,
            cache_write: 0,
            reasoning: 40
        },
        "the last total, cached and reasoning tokens apart"
    );
    assert_eq!(a.tokens.total(), 1020);
    assert_eq!(a.models, ["gpt-5.5-codex"]);
    assert_eq!(a.commands(), ["cargo test"]);
    assert_eq!(a.files, ["src/lib.rs", "src/new.rs"]);
    assert_eq!(a.errors(), 1);
    assert_eq!(a.turn_over(), Some(true), "task_complete ends the turn");
}

#[test]
fn opencode_sums_its_messages_tokens_and_cost() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(
        dir.path().join("msg_1.json"),
        r#"{"role":"assistant","modelID":"claude-sonnet","tokens":{"input":10,"output":5,"reasoning":1,"cache":{"read":3,"write":0}},"cost":0.002}"#,
    )?;
    std::fs::write(
        dir.path().join("msg_2.json"),
        r#"{"role":"assistant","time":{"created":2000,"completed":2500},"finish":"stop","modelID":"claude-sonnet","tokens":{"input":20,"output":5,"reasoning":0,"cache":{"read":0,"write":2}},"cost":0.003}"#,
    )?;
    std::fs::write(
        dir.path().join("msg_0.json"),
        r#"{"role":"user","time":{"created":1000}}"#,
    )?;
    let a = super::opencode::read(dir.path()).ok_or_else(|| anyhow::anyhow!("read"))?;
    assert_eq!(a.tokens.total(), 46);
    assert!(a.cost.is_some_and(|c| (c - 0.005).abs() < 1e-9));
    assert_eq!(
        a.turn_over(),
        Some(true),
        "the newest message is a finished answer"
    );
    std::fs::write(
        dir.path().join("msg_3.json"),
        r#"{"role":"user","time":{"created":3000}}"#,
    )?;
    let a = super::opencode::read(dir.path()).ok_or_else(|| anyhow::anyhow!("read"))?;
    assert_eq!(
        a.turn_over(),
        Some(false),
        "a newer prompt means the agent works"
    );
    Ok(())
}

#[test]
fn only_the_end_is_read_for_a_live_session() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("s.jsonl");
    let filler = format!(
        "{{\"type\":\"user\",\"message\":{{\"content\":\"{}\"}}}}\n",
        "x".repeat(1000)
    );
    let mut text = filler.repeat(usize::try_from(super::RECENT / 1000)? + 50);
    text.push_str(r#"{"type":"assistant","message":{"id":"z","content":[{"type":"tool_use","name":"Write","input":{"file_path":"late.rs"}}]}}"#);
    std::fs::write(&file, text)?;
    let a = super::recent(AgentKind::Claude, &file).ok_or_else(|| anyhow::anyhow!("read"))?;
    assert_eq!(a.files, ["late.rs"]);
    Ok(())
}
