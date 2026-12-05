//! `work hook <event>`, called by the plugin's hooks with Claude Code's JSON on stdin.
//! Payload fields were checked on a real session (2026-12-02): SessionStart gives
//! `session_id`, `cwd`, `source`; Stop gives `session_id`, `cwd`, `stop_hook_active`;
//! PostToolUse (only on success) gives `tool_name`, `tool_input.command`.
//! Notification gives `message` and `notification_type` (permission_prompt, idle_prompt,
//! elicitation_dialog, agent_needs_input…); PermissionRequest fires as soon as a
//! permission is asked (the notification only ~6 s later) — code.claude.com/docs/en/hooks.

use anyhow::Result;
use serde_json::{Value, json};

use super::{dir_from, test_command};
use crate::context::Context;
use koon_engine::store::{NewSession, Reason, Scope};

/// Runs a hook and prints its answer. Errors never block Claude Code.
pub fn run(event: &str, input: &Value) -> Result<()> {
    // Fired around every tool call or prompt: only the database is opened.
    let is_bash = input.get("tool_name").and_then(Value::as_str) == Some("Bash");
    if event == "user-prompt-submit" || (event == "post-tool-use" && !is_bash) {
        let store = crate::context::open_store(&dir_from(input))?;
        return resumed(&store, input);
    }
    let ctx = Context::open(&dir_from(input))?;
    let answer = match event {
        "session-start" => session_start(&ctx, input)?,
        "post-tool-use" => {
            resumed(&ctx.store, input)?;
            post_tool_use(&ctx, input)?;
            None
        }
        "notification" => {
            notification(&ctx, input)?;
            None
        }
        "permission-request" => {
            waits(&ctx, input, Reason::Permission)?;
            None
        }
        "pre-compact" => Some(Value::String(PRE_COMPACT.to_string())),
        "stop" => {
            resumed(&ctx.store, input)?;
            stop(&ctx, input)?
        }
        other => anyhow::bail!("unknown hook event '{other}'"),
    };
    match answer {
        Some(Value::String(text)) => println!("{text}"),
        Some(value) => println!("{value}"),
        None => {}
    }
    Ok(())
}

const PRE_COMPACT: &str = "When compacting, keep every decision, every dead end (what was tried and failed, and why) and the next step. They are also stored in the Koon memory (`koon resume`).";

fn task_title(ctx: &Context, scope: &Scope) -> Result<Option<String>> {
    Ok(match scope {
        Scope::Task(id) => ctx
            .store
            .get_task(*id)?
            .map(|t| format!("{} {}", t.key(), t.title)),
        Scope::Branch(_) | Scope::Project => None,
    })
}

/// The session work knows for this Claude Code session id, registered when it is new
/// (state `unknown`: no process of ours).
fn ensure_session(ctx: &Context, native: &str) -> Result<i64> {
    if let Some(s) = ctx.store.session_by_native_ref(native)? {
        ctx.store.touch_session(s.id)?;
        return Ok(s.id);
    }
    let scope = ctx.default_scope()?;
    let title = task_title(ctx, &scope)?;
    let task_id = match scope {
        Scope::Task(id) => Some(id),
        Scope::Branch(_) | Scope::Project => None,
    };
    let name = title.unwrap_or_else(|| ctx.workspace.name.clone());
    let new = NewSession {
        agent: "claude",
        title: &name,
        task_id,
        pid: None,
        native_ref: Some(native),
    };
    Ok(ctx.store.create_session(&new)?.id)
}

/// Why the agent waits, from Claude Code's notification type. Types that ask nothing
/// of the person (auth_success, quota…) give `None`.
fn reason_of(notification_type: &str) -> Option<Reason> {
    match notification_type {
        "permission_prompt" => Some(Reason::Permission),
        "idle_prompt" => Some(Reason::Idle),
        "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input" => {
            Some(Reason::Question)
        }
        _ => None,
    }
}

fn notification(ctx: &Context, input: &Value) -> Result<()> {
    let kind = input
        .get("notification_type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match reason_of(kind) {
        Some(reason) => waits(ctx, input, reason),
        None => Ok(()),
    }
}

/// Records that the session waits for the person, with the agent's message.
fn waits(ctx: &Context, input: &Value, reason: Reason) -> Result<()> {
    let Some(native) = input.get("session_id").and_then(Value::as_str) else {
        return Ok(());
    };
    let id = ensure_session(ctx, native)?;
    let message: Option<String> = input
        .get("message")
        .and_then(Value::as_str)
        .map(|m| m.chars().take(200).collect());
    ctx.store.set_attention(id, reason, message.as_deref())
}

/// The agent works again (a prompt, a tool that ran, the end of its turn): it no
/// longer waits for the person.
fn resumed(store: &koon_engine::store::Store, input: &Value) -> Result<()> {
    let Some(native) = input.get("session_id").and_then(Value::as_str) else {
        return Ok(());
    };
    match store.session_by_native_ref(native)? {
        Some(session) => store.clear_attention(session.id),
        None => Ok(()),
    }
}

/// Registers the session, records the code state, and hands Claude the resume card plus
/// a session title.
fn session_start(ctx: &Context, input: &Value) -> Result<Option<Value>> {
    let session_id = input.get("session_id").and_then(Value::as_str);
    let Ok(scope) = ctx.default_scope() else {
        return Ok(None);
    };
    let title = task_title(ctx, &scope)?;
    if let Some(native) = session_id {
        let id = ensure_session(ctx, native)?;
        let code = koon_engine::git::code_state(&ctx.workspace.root)
            .map(|(sha, fp)| format!("{sha}:{fp}"));
        ctx.store.set_start_fingerprint(id, code.as_deref())?;
    }
    let card = ctx.resume_card(&scope)?;
    let has_memory = card.lines().count() > 1;
    if title.is_none() && !has_memory {
        return Ok(None);
    }
    let mut output = json!({ "hookEventName": "SessionStart", "additionalContext": format!("{card}\n\nRecord decisions, dead ends and the next step with the koon_remember tool (or `koon remember`).") });
    if let (Some(title), Some(map)) = (title, output.as_object_mut()) {
        map.insert("sessionTitle".into(), Value::String(title));
    }
    Ok(Some(json!({ "hookSpecificOutput": output })))
}

/// A successful test command becomes observed evidence on the current task or branch.
fn post_tool_use(ctx: &Context, input: &Value) -> Result<()> {
    let is_bash = input.get("tool_name").and_then(Value::as_str) == Some("Bash");
    let command = input
        .pointer("/tool_input/command")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Some(run) = test_command(command).filter(|_| is_bash) else {
        return Ok(());
    };
    let scope = ctx.default_scope()?;
    let (sha, fingerprint) = koon_engine::git::code_state(&ctx.workspace.root).unwrap_or_default();
    let label: String = run.chars().take(80).collect();
    let code = Some((sha.as_str(), fingerprint.as_str())).filter(|(s, _)| !s.is_empty());
    // The hook saw the agent run a test command: observed, not run by koon.
    ctx.store.add_evidence(&koon_engine::store::NewEvidence {
        source: koon_engine::store::NoteSource::Observed,
        ..koon_engine::store::NewEvidence::declared(&scope, &label, true, code)
    })?;
    Ok(())
}

/// When Claude's last message says the work is done or the tests pass, keeps that as
/// declared evidence (once per state of the code): the task becomes Claimed, not
/// Verified — only evidence koon ran or saw verifies.
fn record_claim(ctx: &Context, input: &Value) -> Result<()> {
    let Some(path) = input.get("transcript_path").and_then(Value::as_str) else {
        return Ok(());
    };
    let last = koon_adapters::history::peek(
        koon_adapters::agents::AgentKind::Claude,
        std::path::Path::new(path),
        4,
    )
    .into_iter()
    .rev()
    .find(|e| e.speaker == koon_adapters::history::Speaker::Agent);
    let Some(said) = last.and_then(|e| super::claims::claim(&e.text)) else {
        return Ok(());
    };
    let label = format!("Claude says: {said}");
    let scope = ctx.default_scope()?;
    let code = koon_engine::git::code_state(&ctx.workspace.root);
    let fingerprint = code.as_ref().map(|(_, fp)| fp.as_str());
    let already = ctx
        .store
        .evidence(&scope)?
        .iter()
        .any(|e| e.label == label && e.fingerprint.as_deref() == fingerprint);
    if !already {
        let code = code.as_ref().map(|(sha, fp)| (sha.as_str(), fp.as_str()));
        ctx.store
            .add_evidence(&koon_engine::store::NewEvidence::declared(
                &scope, &label, true, code,
            ))?;
    }
    Ok(())
}

/// Asks Claude once to record its decisions when the code changed during the session
/// and nothing was remembered since it started.
fn stop(ctx: &Context, input: &Value) -> Result<Option<Value>> {
    if input.get("stop_hook_active").and_then(Value::as_bool) == Some(true) {
        return Ok(None);
    }
    let Some(native) = input.get("session_id").and_then(Value::as_str) else {
        return Ok(None);
    };
    let Some(session) = ctx.store.session_by_native_ref(native)? else {
        return Ok(None);
    };
    let (start, nudged) = ctx.store.session_marks(session.id)?;
    ctx.store.touch_session(session.id)?;
    let transcript = input
        .get("transcript_path")
        .and_then(Value::as_str)
        .map(std::path::Path::new);
    super::checkpoint::record(ctx, &session, transcript)?;
    record_claim(ctx, input)?;
    let now =
        koon_engine::git::code_state(&ctx.workspace.root).map(|(sha, fp)| format!("{sha}:{fp}"));
    let changed = start.is_some() && now != start;
    let scope = ctx.default_scope()?;
    let remembered = ctx
        .store
        .notes(&scope)?
        .iter()
        .any(|n| n.at >= session.created_at);
    if nudged || !changed || remembered {
        return Ok(None);
    }
    ctx.store.mark_nudged(session.id)?;
    Ok(Some(json!({
        "decision": "block",
        "reason": "Before stopping: record what matters for the next session with the koon_remember tool (or `koon remember \"…\" --kind decision|dead-end|next`): decisions taken, approaches that failed and why, and the next step. Then stop."
    })))
}
