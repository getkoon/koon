//! `koon mcp`: a minimal MCP server over stdio (one JSON-RPC message per line) with
//! three tools for agents: koon_remember, koon_resume, koon_evidence.
//! Tool names use `_` (MCP clients reject dots in names).

use std::io::{BufRead, Write};

use anyhow::Result;
use serde_json::{Value, json};

use crate::context::Context;
use koon_engine::store::{NewNote, NoteKind, NoteSource, Scope};

const PROTOCOL: &str = "2025-06-18";

pub fn serve(dir: &std::path::Path) -> Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = handle(dir, &line) {
            writeln!(stdout, "{response}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

/// Answers one message; notifications get no answer.
pub fn handle(dir: &std::path::Path, line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(error(Value::Null, -32700, "parse error"));
    };
    let id = message.get("id").cloned()?;
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "koon", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Koon memory of this repository: call koon_resume at the start of a task, and koon_remember for each decision, dead end, finding or next step."
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => call(dir, &params),
        _ => return Some(error(id, -32601, &format!("method not found: {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn tools() -> Value {
    let task = json!({ "type": "string", "description": "Task like T-3; default: from the branch name, else the branch" });
    json!([
        {
            "name": "koon_remember",
            "description": "Remember a decision, a dead end (an approach that failed, and why), a finding or the next step, for the next session of any agent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": { "type": "string" },
                    "kind": { "type": "string", "enum": ["decision", "dead_end", "finding", "next", "note"] },
                    "task": task,
                    "project": { "type": "boolean", "description": "Knowledge of the whole project, not of one task" },
                    "replaces": { "type": "integer", "description": "Id of a note this one replaces (kept, dated)" }
                },
                "required": ["text", "kind"]
            }
        },
        {
            "name": "koon_resume",
            "description": "The resume card of the current task: where it was left, decisions, dead ends, evidence (current or stale).",
            "inputSchema": { "type": "object", "properties": { "task": task } }
        },
        {
            "name": "koon_evidence",
            "description": "Record a check (tests, build, CI) and whether it passed, tied to the exact state of the code.",
            "inputSchema": {
                "type": "object",
                "properties": { "label": { "type": "string" }, "passed": { "type": "boolean" }, "task": task },
                "required": ["label", "passed"]
            }
        }
    ])
}

fn call(dir: &std::path::Path, params: &Value) -> Value {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let outcome = Context::open(dir).and_then(|ctx| match name {
        "koon_remember" => remember(&ctx, &args),
        "koon_resume" => scope(&ctx, &args).and_then(|s| ctx.resume_card(&s)),
        "koon_evidence" => evidence(&ctx, &args),
        other => anyhow::bail!("unknown tool {other}"),
    });
    match outcome {
        Ok(text) => json!({ "content": [{ "type": "text", "text": text }] }),
        Err(err) => {
            json!({ "content": [{ "type": "text", "text": format!("{err:#}") }], "isError": true })
        }
    }
}

fn scope(ctx: &Context, args: &Value) -> Result<Scope> {
    if args.get("project").and_then(Value::as_bool) == Some(true) {
        return Ok(Scope::Project);
    }
    match args.get("task").and_then(Value::as_str) {
        Some(task) => Ok(Scope::Task(ctx.resolve_task(task)?)),
        None => ctx.default_scope(),
    }
}

fn remember(ctx: &Context, args: &Value) -> Result<String> {
    let text = args.get("text").and_then(Value::as_str).unwrap_or_default();
    let kind_text = args.get("kind").and_then(Value::as_str).unwrap_or("note");
    let kind =
        NoteKind::parse(kind_text).ok_or_else(|| anyhow::anyhow!("unknown kind {kind_text}"))?;
    let scope = scope(ctx, args)?;
    let replaces = args.get("replaces").and_then(Value::as_i64);
    let note = ctx.store.remember(&NewNote {
        scope: &scope,
        kind,
        source: NoteSource::Declared,
        text,
        actor: Some("agent"),
        session_id: None,
        replaces,
        origin: None,
    })?;
    Ok(format!("Remembered #{} ({})", note.id, kind.as_str()))
}

fn evidence(ctx: &Context, args: &Value) -> Result<String> {
    let label = args
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let passed = args.get("passed").and_then(Value::as_bool).unwrap_or(false);
    let scope = scope(ctx, args)?;
    let (sha, fp) = koon_engine::git::code_state(&ctx.workspace.root)
        .ok_or_else(|| anyhow::anyhow!("evidence needs a Git repository with a commit"))?;
    ctx.store
        .add_evidence(&koon_engine::store::NewEvidence::declared(
            &scope,
            label,
            passed,
            Some((&sha, &fp)),
        ))?;
    Ok(format!(
        "Evidence recorded: {label} {} @ {}",
        if passed { "passed" } else { "failed" },
        sha.get(..7).unwrap_or(&sha)
    ))
}
