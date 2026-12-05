//! Printing for consultation commands: short text for people, `--json` for agents.

use anyhow::{Context as _, Result};
use serde::Serialize;

use koon::agents::{AgentKind, resume_plan};
use koon::app::Data;
use koon::context::Context;
use koon::store::{Session, SessionState};
use koon::time;

/// Prints a value as pretty JSON (the `--json` of every listing).
pub fn print_json(value: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

/// The command that resumes a session, when its agent id is known.
fn resume_command(session: &Session) -> Option<Vec<String>> {
    let kind = AgentKind::parse(&session.agent)?;
    let plan = resume_plan(kind, session.native_ref.as_deref()?);
    Some(std::iter::once(plan.program).chain(plan.args).collect())
}

fn state_text(session: &Session) -> String {
    match (session.state, session.exit_code) {
        (SessionState::Exited, Some(code)) => format!("exited {code}"),
        (state, _) => state.as_str().to_string(),
    }
}

#[derive(Serialize)]
struct SessionJson<'a> {
    /// Human key such as `S-6`; `id` is the number.
    key: String,
    #[serde(flatten)]
    session: &'a Session,
    resume: Option<Vec<String>>,
    /// Why the session waits for the person (Attention Queue), when it does.
    attention: Option<AttentionJson>,
}

#[derive(Serialize)]
struct AttentionJson {
    reason: &'static str,
    message: Option<String>,
    at: i64,
}

fn attention_json(attentions: &[koon::store::Attention], id: i64) -> Option<AttentionJson> {
    attentions
        .iter()
        .find(|a| a.session_id == id)
        .map(|a| AttentionJson {
            reason: a.reason.as_str(),
            message: a.message.clone(),
            at: a.at,
        })
}

pub fn sessions(ctx: &Context, json: bool, all: bool) -> Result<()> {
    let sessions = ctx.store.list_sessions(all)?;
    let attentions = ctx.store.attentions()?;
    let attention = |id: i64| attention_json(&attentions, id);
    if json {
        let out: Vec<_> = sessions
            .iter()
            .map(|s| SessionJson {
                key: s.key(),
                session: s,
                resume: resume_command(s),
                attention: attention(s.id),
            })
            .collect();
        return print_json(&out);
    }
    if sessions.is_empty() {
        println!("No session yet. Start one with: koon session new");
    }
    let now = time::now();
    for s in &sessions {
        let task = s
            .task_id
            .map_or_else(|| "—".to_string(), |id| format!("T-{id}"));
        let resume = if resume_command(s).is_some() {
            "resumable"
        } else {
            ""
        };
        println!(
            "{:<6}{:<10}{} {:<12}{:<12}{:<6}{resume}",
            s.key(),
            s.agent,
            koon::fit::pad(&koon::fit::line(&s.title, 31), 31),
            time::ago(s.last_seen_at, now),
            state_text(s),
            task
        );
    }
    Ok(())
}

pub fn tasks(ctx: &Context, json: bool) -> Result<()> {
    let tasks = ctx.store.list_tasks()?;
    if json {
        return print_json(&tasks);
    }
    if tasks.is_empty() {
        println!("No task yet. Create one with: koon task new \"Title\"");
    }
    let issues = ctx.store.issues()?;
    for t in &tasks {
        let key = issues
            .iter()
            .find(|i| i.task_id == Some(t.id))
            .map_or_else(|| t.key(), |i| i.key.clone());
        let plan = ctx.store.plan(t.id)?;
        let progress = if plan.is_empty() {
            String::new()
        } else {
            format!(
                "plan {}/{}",
                plan.iter().filter(|s| s.done).count(),
                plan.len()
            )
        };
        let blocked =
            blocked_by(ctx, t.id)?.map_or_else(String::new, |b| format!("  blocked by {b}"));
        println!(
            "{:<10}{:<13}{} {progress}{blocked}",
            key,
            t.status.label(),
            koon::fit::pad(&koon::fit::line(&t.title, 39), 39)
        );
    }
    Ok(())
}

#[derive(Serialize)]
struct TaskJson {
    /// Human key such as `T-3`; `id` is the number.
    key: String,
    #[serde(flatten)]
    task: koon::store::Task,
    plan: Vec<koon::store::PlanStep>,
    sessions: Vec<String>,
}

/// `TASK-1 Parser (backlog), ABC-9 (jira)` when unfinished issues block the task.
pub fn blocked_by(ctx: &Context, task_id: i64) -> Result<Option<String>> {
    let blockers = ctx.store.blockers_of_task(task_id)?;
    Ok((!blockers.is_empty()).then(|| {
        blockers
            .iter()
            .map(|b| match &b.title {
                Some(title) => format!("{} {} ({})", b.key, koon::fit::line(title, 40), b.source),
                None => format!("{} ({})", b.key, b.source),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }))
}

pub fn task(ctx: &Context, id: i64, json: bool) -> Result<()> {
    let task = ctx
        .store
        .get_task(id)?
        .with_context(|| format!("task T-{id} does not exist"))?;
    let plan = ctx.store.plan(id)?;
    let sessions = ctx.store.sessions_for_task(id)?;
    if json {
        let out = TaskJson {
            key: task.key(),
            task,
            plan,
            sessions: sessions.iter().map(Session::key).collect(),
        };
        return print_json(&out);
    }
    println!("{} {}\n{}", task.key(), task.title, task.status.label());
    if let Some(blockers) = blocked_by(ctx, id)? {
        println!("Blocked by {blockers}");
    }
    if let Some(d) = &task.description {
        println!("\n{d}");
    }
    if !plan.is_empty() {
        println!("\nPlan");
        for step in &plan {
            println!("  [{}] {}", if step.done { "x" } else { " " }, step.text);
        }
    }
    println!("\nSessions");
    if sessions.is_empty() {
        println!("  none");
    }
    for s in &sessions {
        println!("  {} {} ({})", s.key(), s.title, state_text(s));
    }
    let checkpoints = ctx.store.checkpoints_of_task(id)?;
    if !checkpoints.is_empty() {
        println!("\nTimeline (a checkpoint per finished agent turn)");
    }
    for c in &checkpoints {
        let files = if c.files.is_empty() {
            "no file written".to_string()
        } else {
            c.files.join(", ")
        };
        let head = c
            .head
            .as_deref()
            .map_or("no commit", |h| h.get(..7).unwrap_or(h));
        println!(
            "  {}  S-{}  {head}  {files} · {} command(s), {} error(s)",
            time::date(c.at),
            c.session_id,
            c.commands,
            c.errors
        );
    }
    Ok(())
}

pub fn changes(ctx: &Context, json: bool) -> Result<()> {
    anyhow::ensure!(
        ctx.workspace.git.is_some(),
        "{} is not a Git repository",
        ctx.workspace.root.display()
    );
    let changes = koon::git::status(&ctx.workspace.root)?;
    if json {
        return print_json(&changes);
    }
    println!("{}", changes.branch.as_deref().unwrap_or("detached HEAD"));
    if changes.files.is_empty() {
        println!("Working tree clean.");
    }
    for f in &changes.files {
        let counts = f
            .added
            .zip(f.removed)
            .map(|(a, r)| format!("+{a} -{r}"))
            .unwrap_or_default();
        println!("{} {:<50}{counts}", f.kind.letter(), f.path);
    }
    Ok(())
}

#[derive(Serialize)]
struct StatusJson<'a> {
    workspace: String,
    branch: Option<&'a str>,
    last_session: Option<SessionJson<'a>>,
    tasks_in_progress: usize,
    tasks_todo: usize,
    changes: Option<&'a koon::git::Changes>,
}

pub fn status(ctx: &Context, json: bool) -> Result<()> {
    let data = Data::load(&ctx.store, &ctx.workspace)?;
    let last = data.sessions.first();
    let count = |status| data.tasks.iter().filter(|t| t.status == status).count();
    let (doing, todo) = (
        count(koon::store::TaskStatus::InProgress),
        count(koon::store::TaskStatus::Todo),
    );
    if json {
        let attentions = ctx.store.attentions()?;
        let out = StatusJson {
            workspace: data.root.to_string_lossy().into_owned(),
            branch: data.branch.as_deref(),
            last_session: last.map(|s| SessionJson {
                key: s.key(),
                session: s,
                resume: resume_command(s),
                attention: attention_json(&attentions, s.id),
            }),
            tasks_in_progress: doing,
            tasks_todo: todo,
            changes: data.changes.as_ref(),
        };
        return print_json(&out);
    }
    println!(
        "{} · {}",
        data.name,
        data.branch.as_deref().unwrap_or(if data.has_git {
            "detached HEAD"
        } else {
            "no Git"
        })
    );
    match last {
        Some(s) => {
            let resume = resume_command(s).map_or_else(
                || "not resumable".to_string(),
                |c| format!("resume: {}", c.join(" ")),
            );
            println!(
                "  last session  {} · “{}” · {} · {resume}",
                s.agent,
                s.title,
                state_text(s)
            );
        }
        None => println!("  last session  none"),
    }
    println!("  tasks         {doing} in progress · {todo} todo");
    if let Some(changes) = &data.changes {
        println!("  changes       {} file(s) changed", changes.files.len());
    }
    Ok(())
}

pub fn workspaces(ctx: &Context) -> Result<()> {
    let now = time::now();
    for w in ctx.registry.recent()? {
        println!(
            "{} {} {}",
            koon::fit::pad(&w.name, 23),
            koon::fit::pad(&koon::fit::end(&w.path.display().to_string(), 59), 59),
            time::ago(w.last_opened_at, now)
        );
    }
    Ok(())
}

#[derive(serde::Serialize)]
struct AgentSessionJson<'a> {
    agent: &'static str,
    id: &'a str,
    title: &'a str,
    project: String,
    cwd: &'a std::path::Path,
    branch: Option<&'a str>,
    updated_at: i64,
    resume: String,
}

/// `work session list --everywhere`: every agent session on this machine.
pub fn agent_sessions(json: bool) -> Result<()> {
    let roots = koon::history::Roots::home()
        .ok_or_else(|| anyhow::anyhow!("cannot find the home directory"))?;
    let sessions = koon::history::scan(&roots);
    let resume = |s: &koon::history::AgentSession| {
        format!(
            "cd {} && {}",
            s.cwd.display(),
            koon::agents::resume_plan(s.agent, &s.id).display()
        )
    };
    if json {
        let out: Vec<_> = sessions
            .iter()
            .map(|s| AgentSessionJson {
                agent: s.agent.id(),
                id: &s.id,
                title: &s.title,
                project: s.project(),
                cwd: &s.cwd,
                branch: s.branch.as_deref(),
                updated_at: s.updated_at,
                resume: resume(s),
            })
            .collect();
        return print_json(&out);
    }
    let now = time::now();
    for s in &sessions {
        println!(
            "{:<8}{} {} {}",
            s.agent.id(),
            koon::fit::pad(&koon::fit::line(&s.title, 51), 51),
            koon::fit::pad(&koon::fit::line(&s.project(), 23), 23),
            time::ago(s.updated_at, now)
        );
    }
    Ok(())
}
