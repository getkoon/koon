//! Preparing an agent launch (plan, resume card, title, existing session), and running
//! one from the command line (`work session new`), where the agent gets the terminal.

use std::io::Write;
use std::process::Command;

use anyhow::{Context as _, Result};

use super::banner::{banner_lines, marks};
use crate::app::{Data, LaunchRequest};
use crate::context::Context;
use koon_adapters::agents::{self, AgentKind, LaunchPlan, find_in_path, launch_plan, resume_plan};
use koon_engine::store::NewSession;
use koon_engine::time;

/// What happened to a launched agent session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub session_id: i64,
    pub exit_code: Option<i64>,
    pub seconds: i64,
    pub task_id: Option<i64>,
}

/// What to run and how to record it.
pub struct Prepared {
    pub kind: AgentKind,
    pub plan: LaunchPlan,
    pub task_id: Option<i64>,
    /// The session `koon` already recorded, when continuing one.
    pub existing: Option<i64>,
    pub title: String,
}

pub fn prepare(ctx: &Context, data: &Data, request: &LaunchRequest) -> Result<Prepared> {
    match request {
        LaunchRequest::New {
            agent,
            task_id,
            prompt,
        } => {
            let title = task_id
                .and_then(|id| data.task(id))
                .map_or_else(|| data.name.clone(), |t| t.title.clone());
            // The task's resume card goes with the new session when there is memory to pass.
            let card = match task_id {
                Some(id) if data.has_memory(*id) => {
                    Some(ctx.resume_card(&koon_engine::store::Scope::Task(*id))?)
                }
                _ => None,
            };
            let plan = launch_plan(
                *agent,
                &title,
                prompt.as_deref(),
                &ctx.workspace.root,
                card.as_deref(),
            );
            Ok(Prepared {
                kind: *agent,
                plan,
                task_id: *task_id,
                existing: None,
                title,
            })
        }
        LaunchRequest::Recipe(recipe) => Ok(Prepared {
            kind: recipe.agent,
            plan: koon_adapters::recipes::plan(recipe, &ctx.workspace.root),
            task_id: None,
            existing: None,
            title: recipe.name.clone(),
        }),
        LaunchRequest::Review {
            agent,
            task_id,
            prompt,
        } => {
            let task = data
                .task(*task_id)
                .map_or_else(|| data.name.clone(), |t| t.title.clone());
            let title = format!("Independent review · {task} (declared)");
            // Fresh eyes: no resume card, only the diff and the task.
            let plan = launch_plan(*agent, &title, Some(prompt), &ctx.workspace.root, None);
            Ok(Prepared {
                kind: *agent,
                plan,
                task_id: Some(*task_id),
                existing: None,
                title,
            })
        }
        LaunchRequest::Fork {
            agent, id, title, ..
        } => {
            let title = format!("Fork · {title}");
            let new_id = uuid::Uuid::new_v4().to_string();
            let plan = agents::fork_plan(*agent, id, &new_id, &title)
                .with_context(|| format!("{} cannot fork a session", agent.name()))?;
            Ok(Prepared {
                kind: *agent,
                plan,
                task_id: None,
                existing: None,
                title,
            })
        }
        LaunchRequest::Found {
            agent, id, title, ..
        } => {
            // Already recorded here (launched from work before)? Then continue that one.
            let existing =
                ctx.store.list_sessions(true)?.into_iter().find(|s| {
                    s.agent == agent.id() && s.native_ref.as_deref() == Some(id.as_str())
                });
            Ok(Prepared {
                kind: *agent,
                plan: resume_plan(*agent, id),
                task_id: existing.as_ref().and_then(|s| s.task_id),
                existing: existing.map(|s| s.id),
                title: title.clone(),
            })
        }
        LaunchRequest::Resume { session_id } => {
            let session = ctx
                .store
                .get_session(*session_id)?
                .with_context(|| format!("S-{session_id} no longer exists"))?;
            let kind = AgentKind::parse(&session.agent)
                .with_context(|| format!("unknown agent {}", session.agent))?;
            let native = session
                .native_ref
                .as_deref()
                .with_context(|| format!("S-{session_id} cannot be resumed: its id is unknown"))?;
            Ok(Prepared {
                kind,
                plan: resume_plan(kind, native),
                task_id: session.task_id,
                existing: Some(session.id),
                title: session.title,
            })
        }
    }
}

/// Runs the agent in this terminal and records the session (command line only).
pub fn run_agent(ctx: &Context, data: &Data, request: &LaunchRequest) -> Result<Outcome> {
    let prepared = prepare(ctx, data, request)?;
    let program = find_in_path(&prepared.plan.program).with_context(|| {
        format!(
            "{} — not found in PATH. Choose another agent or install it.",
            prepared.plan.program
        )
    })?;
    run_suspended(ctx, data, &prepared, &program)
}

fn run_suspended(
    ctx: &Context,
    data: &Data,
    prepared: &Prepared,
    program: &std::path::Path,
) -> Result<Outcome> {
    if ctx.settings.banner {
        let lines = banner_lines(data, prepared.task_id, &marks(ctx.settings.symbols));
        let mut out = std::io::stdout();
        for line in &lines {
            writeln!(out, "{line}")?;
        }
        if !lines.is_empty() {
            writeln!(out)?;
        }
    }
    let started_at = time::now();
    let mut child = Command::new(program)
        .args(&prepared.plan.args)
        .current_dir(&ctx.workspace.root)
        .spawn()
        .with_context(|| format!("cannot start {}", prepared.plan.display()))?;
    let pid = Some(i64::from(child.id()));
    let session_id = match prepared.existing {
        Some(id) => {
            ctx.store.resume_session(id, pid)?;
            id
        }
        None => {
            let new = NewSession {
                agent: prepared.kind.id(),
                title: &prepared.title,
                task_id: prepared.task_id,
                pid,
                native_ref: prepared.plan.native_ref.as_deref(),
            };
            ctx.store.create_session(&new)?.id
        }
    };
    let status = child.wait();
    let exit_code = status
        .as_ref()
        .ok()
        .and_then(std::process::ExitStatus::code)
        .map(i64::from);
    let native = match prepared.plan.native_ref {
        Some(_) => None,
        None => agents::find_native_ref(prepared.kind, &ctx.workspace.root, started_at),
    };
    ctx.store
        .finish_session(session_id, exit_code, native.as_deref())?;
    status.context("the agent process could not be waited for")?;
    Ok(Outcome {
        session_id,
        exit_code,
        seconds: time::now() - started_at,
        task_id: prepared.task_id,
    })
}

#[cfg(test)]
mod fork_tests {
    use super::prepare;
    use crate::app::{Data, LaunchRequest};
    use crate::context::Context;
    use koon_adapters::agents::AgentKind;

    #[test]
    fn a_fork_resumes_the_parent_as_a_new_session_whose_id_we_choose() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let ctx = Context::in_memory(dir.path())?;
        let request = LaunchRequest::Fork {
            agent: AgentKind::Claude,
            id: "parent-1".into(),
            cwd: dir.path().to_path_buf(),
            title: "Refactor".into(),
        };
        let prepared = prepare(&ctx, &Data::default(), &request)?;
        let args = prepared.plan.args.join(" ");
        assert!(
            args.contains("--resume parent-1 --fork-session --session-id"),
            "{args}"
        );
        assert_eq!(prepared.title, "Fork · Refactor");
        let new_id = prepared.plan.native_ref.unwrap_or_default();
        assert!(args.contains(&new_id) && new_id != "parent-1");
        Ok(())
    }
}
