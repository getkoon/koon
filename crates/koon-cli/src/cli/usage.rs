//! `koon usage`: tokens per session, task and project, read from the agents' own
//! transcripts (Agentic FinOps). Nothing is estimated: a session whose agent wrote no
//! counts is listed as unknown, and private sessions are never read.

use std::collections::BTreeMap;

use anyhow::Result;
use serde::Serialize;

use koon::activity::Tokens;
use koon::agents::AgentKind;
use koon::context::Context;
use koon::history::{AgentSession, Roots};

/// One session's counted usage, or `None` when its agent wrote no counts.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub agent: &'static str,
    pub id: String,
    pub title: String,
    pub task: Option<String>,
    pub tokens: Option<Tokens>,
    pub cost: Option<f64>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Totals {
    pub tokens: u64,
    pub output: u64,
    pub sessions: usize,
    /// Sessions whose usage is unknown: not counted, never guessed.
    pub unknown: usize,
}

impl Totals {
    fn add(&mut self, row: &Row) {
        self.sessions += 1;
        match row.tokens {
            Some(t) => {
                self.tokens += t.total();
                self.output += t.output;
            }
            None => self.unknown += 1,
        }
    }
}

/// The project's totals and the totals of each task, sessions without a task apart.
pub fn summarize(rows: &[Row]) -> (Totals, BTreeMap<String, Totals>) {
    let mut project = Totals::default();
    let mut tasks: BTreeMap<String, Totals> = BTreeMap::new();
    for row in rows {
        project.add(row);
        let key = row.task.clone().unwrap_or_else(|| "no task".to_string());
        tasks.entry(key).or_default().add(row);
    }
    (project, tasks)
}

/// An OpenCode session's usage, read from its message folder `dir`.
fn opencode_row(
    s: koon::store::Session,
    dir: &std::path::Path,
    tasks: &BTreeMap<i64, String>,
) -> Option<Row> {
    let activity = koon::activity::opencode::read(dir)?;
    Some(Row {
        agent: AgentKind::OpenCode.id(),
        task: s.task_id.and_then(|t| tasks.get(&t).cloned()),
        tokens: (activity.tokens.total() > 0).then_some(activity.tokens),
        cost: activity.cost,
        title: s.title,
        id: s.native_ref?,
    })
}

/// Reads the usage of every session of this project.
fn rows(ctx: &Context) -> Result<Vec<Row>> {
    let roots = Roots::home().ok_or_else(|| anyhow::anyhow!("cannot find the home directory"))?;
    let private = ctx.registry.private_sessions()?;
    let tasks: BTreeMap<i64, String> = ctx
        .store
        .list_tasks()?
        .into_iter()
        .map(|t| (t.id, format!("T-{} {}", t.id, t.title)))
        .collect();
    let task_of: BTreeMap<String, String> = ctx
        .store
        .list_sessions(true)?
        .into_iter()
        .filter_map(|s| Some((s.native_ref?, tasks.get(&s.task_id?)?.clone())))
        .collect();
    // A session started in a folder that holds the workspace worked on it too.
    let root = &ctx.workspace.root;
    // OpenCode keeps its messages apart: its sessions launched from koon are read there.
    let opencode: Vec<Row> = ctx
        .store
        .list_sessions(true)?
        .into_iter()
        .filter(|s| s.agent == AgentKind::OpenCode.id())
        .filter_map(|s| {
            let dir = s
                .native_ref
                .as_deref()
                .and_then(koon::activity::opencode::session_dir)?;
            opencode_row(s, &dir, &tasks)
        })
        .collect();
    let mine = |s: &AgentSession| {
        s.cwd.starts_with(root)
            || (root.starts_with(&s.cwd)
                && s.cwd
                    .parent()
                    .is_some_and(|p| p != dirs::home_dir().unwrap_or_default()))
    };
    Ok(koon::history::scan(&roots)
        .into_iter()
        .filter(|s| mine(s) && !private.contains(&s.id))
        .map(|s| {
            let activity = koon::activity::read(s.agent, &s.file).unwrap_or_default();
            Row {
                agent: s.agent.id(),
                task: task_of.get(&s.id).cloned(),
                tokens: (activity.tokens.total() > 0).then_some(activity.tokens),
                cost: activity.cost,
                title: s.title,
                id: s.id,
            }
        })
        .chain(opencode)
        .collect())
}

#[derive(Serialize)]
struct Report<'a> {
    project: &'a Totals,
    tasks: &'a BTreeMap<String, Totals>,
    sessions: Vec<SessionJson<'a>>,
}

#[derive(Serialize)]
struct SessionJson<'a> {
    agent: &'a str,
    id: &'a str,
    title: &'a str,
    task: Option<&'a str>,
    /// `null` when the agent wrote no counts.
    tokens: Option<u64>,
    output: Option<u64>,
    cache_read: Option<u64>,
    cost_usd: Option<f64>,
}

pub fn run(ctx: &Context, json: bool) -> Result<()> {
    let rows = rows(ctx)?;
    let (project, tasks) = summarize(&rows);
    if json {
        let sessions = rows
            .iter()
            .map(|r| SessionJson {
                agent: r.agent,
                id: &r.id,
                title: &r.title,
                task: r.task.as_deref(),
                tokens: r.tokens.map(|t| t.total()),
                output: r.tokens.map(|t| t.output),
                cache_read: r.tokens.map(|t| t.cache_read),
                cost_usd: r.cost,
            })
            .collect();
        return super::output::print_json(&Report {
            project: &project,
            tasks: &tasks,
            sessions,
        });
    }
    println!("{} · {}", ctx.workspace.name, line(&project));
    println!("\nBy task");
    for (task, totals) in &tasks {
        println!("  {}  {}", koon::fit::line(task, 48), line(totals));
    }
    println!("\nBy session (heaviest first)");
    let mut heavy: Vec<&Row> = rows.iter().collect();
    heavy.sort_by_key(|r| std::cmp::Reverse(r.tokens.map_or(0, |t| t.total())));
    for r in heavy.iter().take(15) {
        let tokens = r.tokens.map_or_else(
            || "unknown".to_string(),
            |t| format!("{} tokens", human(t.total())),
        );
        println!(
            "  {:<7} {:<14} {}  {}",
            r.agent,
            tokens,
            koon::fit::line(&r.title, 60),
            r.task.as_deref().unwrap_or("")
        );
    }
    println!("\nCounts come from each agent's transcript; cost only when the agent writes it.");
    Ok(())
}

fn line(t: &Totals) -> String {
    let unknown = if t.unknown > 0 {
        format!(" · {} unknown", t.unknown)
    } else {
        String::new()
    };
    format!(
        "{} tokens ({} output) · {} sessions{unknown}",
        human(t.tokens),
        human(t.output),
        t.sessions
    )
}

/// 2 699 503 → 2.7M.
pub fn human(n: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let f = n as f64;
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}k", f / 1e3),
        _ => format!("{:.1}M", f / 1e6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(task: Option<&str>, tokens: Option<u64>) -> Row {
        Row {
            agent: "claude",
            id: "s".into(),
            title: "t".into(),
            task: task.map(str::to_string),
            tokens: tokens.map(|n| Tokens {
                input: n,
                output: 1,
                ..Tokens::default()
            }),
            cost: None,
        }
    }

    #[test]
    fn unknown_usage_is_counted_apart_never_guessed() {
        let rows = [
            row(Some("T-1"), Some(99)),
            row(Some("T-1"), None),
            row(None, Some(9)),
        ];
        let (project, tasks) = summarize(&rows);
        assert_eq!(
            project,
            Totals {
                tokens: 110,
                output: 2,
                sessions: 3,
                unknown: 1
            }
        );
        assert_eq!(
            tasks["T-1"],
            Totals {
                tokens: 100,
                output: 1,
                sessions: 2,
                unknown: 1
            }
        );
        assert_eq!(tasks["no task"].tokens, 10);
    }

    #[test]
    fn an_opencode_session_is_counted_with_its_cost_and_its_task() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(
            dir.path().join("msg_1.json"),
            r#"{"role":"assistant","tokens":{"input":40,"output":2,"reasoning":0,"cache":{"read":0,"write":0}},"cost":0.01}"#,
        )?;
        let session = koon::store::Session {
            id: 1,
            task_id: Some(3),
            agent: "opencode".into(),
            title: "Pool".into(),
            created_at: 0,
            last_seen_at: 0,
            pid: None,
            exit_code: None,
            state: koon::store::SessionState::Exited,
            native_ref: Some("ses_1".into()),
            archived: false,
        };
        let tasks = BTreeMap::from([(3, "T-3 Pool".to_string())]);
        let row =
            opencode_row(session, dir.path(), &tasks).ok_or_else(|| anyhow::anyhow!("row"))?;
        assert_eq!(row.tokens.map(|t| t.total()), Some(42));
        assert_eq!(row.task.as_deref(), Some("T-3 Pool"));
        assert!(row.cost.is_some_and(|c| (c - 0.01).abs() < 1e-9));
        Ok(())
    }

    #[test]
    fn big_numbers_read_short() {
        assert_eq!(human(999), "999");
        assert_eq!(human(2_699_503), "2.7M");
        assert_eq!(human(25_703), "25.7k");
    }
}
