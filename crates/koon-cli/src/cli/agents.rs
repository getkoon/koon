//! `koon agents`: what every live agent on this machine is doing (Agentic
//! Observability) — files written, commands run, a loop (Stuck Detection), two sessions
//! on the same files (Conflict Detection). Each fact names its source. Private sessions
//! are never read; nothing is sent to an agent.

use anyhow::Result;
use serde::Serialize;

use koon::activity::{self, Activity};
use koon::agents::AgentKind;
use koon::context::Context;
use koon::history::{AgentSession, Live, Roots};
use koon::watch;

/// A Codex session written to within this window counts as live: Codex keeps no
/// process file, so its transcript's last write is the only observed sign.
pub const CODEX_LIVE_SECONDS: i64 = 10 * 60;

/// The commands and files shown per session.
const SHOWN: usize = 6;

struct Watched {
    session: AgentSession,
    state: String,
    /// Where the state comes from.
    state_source: &'static str,
    activity: Activity,
}

#[derive(Serialize)]
struct WatchedJson<'a> {
    agent: &'a str,
    id: &'a str,
    title: &'a str,
    cwd: String,
    state: &'a str,
    state_source: &'a str,
    files: &'a [String],
    commands: Vec<&'a str>,
    errors: usize,
    /// Facts below come from the agent's transcript (its end only, `RECENT` bytes).
    facts_source: &'static str,
    #[serde(rename = "loop")]
    looping: Option<String>,
}

#[derive(Serialize)]
struct Report<'a> {
    sessions: Vec<WatchedJson<'a>>,
    conflicts: Vec<ConflictJson>,
}

#[derive(Serialize)]
struct ConflictJson {
    file: String,
    sessions: Vec<String>,
}

fn state_of(live: &Live) -> &'static str {
    if live.needs_input() {
        "needs you"
    } else if live.your_turn() {
        "your turn"
    } else {
        "running"
    }
}

/// Live Claude Code sessions (their process file) and recent Codex ones (their turn
/// events), private ones left out.
fn watched(ctx: &Context, now: i64) -> Result<Vec<Watched>> {
    let roots = Roots::home().ok_or_else(|| anyhow::anyhow!("cannot find the home directory"))?;
    let private = ctx.registry.private_sessions()?;
    let live = koon::history::live_now(&roots);
    let sessions = koon::history::refreshed(&koon::history::scan(&roots), &live);
    Ok(sessions
        .into_iter()
        .filter(|s| !private.contains(&s.id))
        .filter_map(|s| {
            let (state, state_source) = match s.agent {
                AgentKind::Claude => (
                    state_of(live.iter().find(|l| l.session_id == s.id)?),
                    "claude process file",
                ),
                AgentKind::Codex if now - s.updated_at <= CODEX_LIVE_SECONDS => {
                    ("", "codex turn events")
                }
                _ => return None,
            };
            let activity = activity::recent(s.agent, &s.file)?;
            let state = match (state, activity.turn_over()) {
                ("", Some(true)) => "your turn",
                ("", Some(false)) => "running",
                ("", None) => "written recently",
                (known, _) => known,
            };
            Some(Watched {
                session: s,
                state: state.to_string(),
                state_source,
                activity,
            })
        })
        .collect())
}

pub fn run(ctx: &Context, json: bool) -> Result<()> {
    let all = watched(ctx, koon::time::now())?;
    let names: Vec<String> = all
        .iter()
        .map(|w| {
            format!(
                "{} “{}”",
                w.session.agent.id(),
                koon::fit::line(&w.session.title, 40)
            )
        })
        .collect();
    let writers: Vec<watch::Writer<'_>> = all
        .iter()
        .zip(&names)
        .map(|(w, name)| watch::Writer {
            name,
            cwd: &w.session.cwd,
            files: &w.activity.files,
        })
        .collect();
    let conflicts = watch::conflicts(&writers);
    if json {
        let sessions = all
            .iter()
            .map(|w| WatchedJson {
                agent: w.session.agent.id(),
                id: &w.session.id,
                title: &w.session.title,
                cwd: w.session.cwd.display().to_string(),
                state: &w.state,
                state_source: w.state_source,
                files: &w.activity.files,
                commands: w.activity.commands(),
                errors: w.activity.errors(),
                facts_source: "transcript",
                looping: watch::stuck(&w.activity).map(|l| l.evidence),
            })
            .collect();
        let conflicts = conflicts
            .into_iter()
            .map(|c| ConflictJson {
                file: c.file,
                sessions: c.sessions,
            })
            .collect();
        return super::output::print_json(&Report {
            sessions,
            conflicts,
        });
    }
    if all.is_empty() {
        println!(
            "No live agent session (Claude Code process files, Codex written in the last 10 minutes)."
        );
    }
    for (w, name) in all.iter().zip(&names) {
        print_one(w, name);
    }
    if !conflicts.is_empty() {
        println!("\nSame files, two live sessions (koon stops nothing, merges nothing)");
        for c in &conflicts {
            println!("  {}  {}", c.file, c.sessions.join("  ·  "));
        }
    }
    Ok(())
}

fn print_one(w: &Watched, name: &str) {
    println!(
        "\n{name}  {}  · {} ({})",
        w.session.project(),
        w.state,
        w.state_source
    );
    let tail = |items: Vec<&str>| {
        let skip = items.len().saturating_sub(SHOWN);
        items[skip..]
            .iter()
            .map(|i| koon::fit::line(i, 50))
            .collect::<Vec<_>>()
            .join(" · ")
    };
    if !w.activity.files.is_empty() {
        println!(
            "  wrote  {}  (transcript)",
            tail(w.activity.files.iter().map(String::as_str).collect())
        );
    }
    let commands = w.activity.commands();
    if !commands.is_empty() {
        println!("  ran    {}  (transcript)", tail(commands));
    }
    if let Some(found) = watch::stuck(&w.activity) {
        println!("  ⚠ going in circles: {}  (transcript)", found.evidence);
    }
}

/// `koon agents --support`: the adapter contract, agent by agent.
pub fn support() {
    for kind in AgentKind::ALL {
        println!("{}", kind.name());
        for (name, level) in koon::adapter::CAPABILITIES
            .iter()
            .zip(koon::adapter::support(kind))
        {
            println!("  {name:<11} {}", koon::adapter::mark(level));
        }
    }
}
