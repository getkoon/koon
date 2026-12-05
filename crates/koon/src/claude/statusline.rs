//! `koon statusline`: one line under Claude Code's prompt — the task, the next step,
//! dead ends and decisions, test freshness. `--then <cmd>` keeps an existing status line.

use anyhow::Result;
use serde_json::Value;

use super::dir_from;
use crate::context::Context;
use koon_engine::store::{NoteKind, Scope};

const DIM: &str = "\x1b[2m";
const BLUE: &str = "\x1b[34m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const RESET: &str = "\x1b[0m";

pub fn run(input: &Value, then: Option<&str>) -> Result<()> {
    if let Some(command) = then {
        let output = std::process::Command::new("sh")
            .args(["-c", command])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                if let Some(mut stdin) = child.stdin.take() {
                    std::io::Write::write_all(&mut stdin, input.to_string().as_bytes())?;
                }
                child.wait_with_output()
            });
        if let Ok(out) = output {
            print!("{}", String::from_utf8_lossy(&out.stdout));
        }
    }
    let ctx = Context::open(&dir_from(input))?;
    if let Some(line) = line(&ctx)? {
        println!("{line}");
    }
    Ok(())
}

pub fn line(ctx: &Context) -> Result<Option<String>> {
    let Ok(scope) = ctx.default_scope() else {
        return Ok(None);
    };
    let label = match &scope {
        Scope::Task(id) => match ctx.store.get_task(*id)? {
            Some(task) => {
                let issue = ctx
                    .store
                    .issues()?
                    .into_iter()
                    .find(|i| i.task_id == Some(*id));
                issue.map_or_else(
                    || format!("{} {}", task.key(), task.title),
                    |i| format!("{} {}", i.key, i.title),
                )
            }
            None => return Ok(None),
        },
        Scope::Branch(b) => b.clone(),
        Scope::Project => "project".to_string(),
    };
    let notes = ctx.store.notes(&scope)?;
    let live = |kind: NoteKind| {
        notes
            .iter()
            .filter(move |n| n.kind == kind && n.superseded_at.is_none())
    };
    let mut parts = vec![format!("{BLUE}●{RESET} {label}")];
    if let Some(next) = live(NoteKind::Next).next() {
        let short = koon_engine::fit::start(&next.text, 40);
        parts.push(format!("next: {short}"));
    }
    let (dead, decided) = (
        live(NoteKind::DeadEnd).count(),
        live(NoteKind::Decision).count(),
    );
    if dead + decided > 0 {
        parts.push(format!("{RED}✕{dead}{RESET} {BLUE}◆{decided}{RESET}"));
    }
    if let Some(e) = ctx.store.evidence(&scope)?.first() {
        let code = koon_engine::git::code_state(&ctx.workspace.root);
        let fresh =
            koon_engine::memory::is_fresh(e, code.as_ref().map(|(a, b)| (a.as_str(), b.as_str())));
        let (mark, color) = if e.passed {
            ("✓", GREEN)
        } else {
            ("✕", RED)
        };
        let state = if fresh {
            format!("{DIM}current{RESET}")
        } else {
            format!("{YELLOW}stale{RESET}")
        };
        parts.push(format!("{color}{mark}{RESET} tests {state}"));
    }
    Ok(Some(parts.join(&format!(" {DIM}·{RESET} "))))
}
