//! Command line. Without a sub-command, `koon` shows where the work stands. Every main action has a
//! command, and listing commands accept `--json` for agents and scripts.

mod agents;
mod bookmark;
mod capabilities;
mod checks;
mod cloud;
mod criteria;
mod doctor;
mod fork;
mod graph;
mod handoff;
mod health;
mod memory;
mod output;
mod passport;
#[cfg(test)]
mod reference;
mod replay;
mod search;
mod stats;
mod tracker;
mod usage;
mod verify;

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use clap::{Parser, Subcommand};

use koon::agents::AgentKind;
use koon::app::{Data, LaunchRequest};
use koon::context::Context;

#[derive(Debug, Parser)]
#[command(
    name = "koon",
    version,
    about = "Never lose your work. The open-source memory and continuity layer for agentic development."
)]
pub struct Cli {
    /// Workspace directory (default: the current directory).
    #[arg(long, global = true)]
    pub dir: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Option<Cmd>,
}

#[derive(Debug, Subcommand)]
pub enum Cmd {
    /// Last session, tasks and Git changes of this workspace.
    Status {
        /// Machine-readable output (JSON).
        #[arg(long)]
        json: bool,
    },
    /// Start, list and resume agent sessions.
    #[command(subcommand)]
    Session(SessionCmd),
    /// Local tasks and their optional plan.
    #[command(subcommand)]
    Task(TaskCmd),
    /// Changed files in the working tree (read-only).
    Changes {
        /// Machine-readable output (JSON).
        #[arg(long)]
        json: bool,
    },
    /// Known workspaces.
    #[command(subcommand)]
    Workspace(WorkspaceCmd),
    /// Check storage, Git and agents.
    Doctor,
    /// The interface (also `koon` alone): Home, Inbox, Tasks, Agents, Memory, Activity and the command bar
    /// (> actions, # tasks, @ projects, / sessions, ! memory, ? ask).
    Ui,
    /// Remember a decision, a dead end, a finding or the next step (Koon memory).
    Remember {
        text: String,
        /// decision, dead-end, finding, next or note.
        #[arg(long, default_value = "note")]
        kind: String,
        /// Task, like T-3 (default: from the branch name, else the branch itself).
        #[arg(long, conflicts_with = "project")]
        task: Option<String>,
        /// Knowledge of the whole project, not of one task.
        #[arg(long)]
        project: bool,
        /// Id of a note this one replaces (the old one is kept and dated).
        #[arg(long)]
        replaces: Option<i64>,
        /// Who says it: claude, codex, me…
        #[arg(long)]
        actor: Option<String>,
        /// declared (default), observed or verified.
        #[arg(long, default_value = "declared")]
        source: String,
    },
    /// Print the resume card: where you left off, decisions, dead ends, evidence.
    Resume {
        task: Option<String>,
        /// Machine-readable output (JSON).
        #[arg(long)]
        json: bool,
    },
    /// Record evidence (tests, CI…) tied to the exact state of the code.
    Evidence {
        label: String,
        #[arg(long, conflicts_with = "fail")]
        pass: bool,
        #[arg(long)]
        fail: bool,
        #[arg(long)]
        task: Option<String>,
    },
    /// List the memory of a task or branch, with note ids.
    Memory {
        task: Option<String>,
        /// Machine-readable output (JSON).
        #[arg(long)]
        json: bool,
    },
    /// Forget a note for good (memory must be erasable).
    Forget { note: i64 },
    /// Confirm a note an agent proposed: it is verified from now on.
    Confirm { note: i64 },
    /// Skills, commands, subagents and instruction files, and which agent reads each.
    Capabilities,
    /// Permissions in effect and instruction files read, per agent (read only).
    Permissions,
    /// MCP servers of each agent and what is wrong; `--probe <name>` starts one to check it.
    McpServers {
        #[arg(long)]
        probe: Option<String>,
        /// Which agent's server, when several agents name one the same.
        #[arg(long)]
        agent: Option<String>,
    },
    /// How this project boots: its commands and services, read from its files (runs nothing).
    Env,
    /// Session Bookmarks: list them, promote one to a note.
    #[command(subcommand)]
    Bookmark(bookmark::BookmarkCmd),
    /// Linear and Jira, read-only: connect, filter, sync, and where each stands.
    #[command(subcommand)]
    Tracker(tracker::TrackerCmd),
    /// What every live agent is doing: files, commands, loops, conflicts.
    Agents {
        /// Machine-readable output (JSON).
        #[arg(long)]
        json: bool,
        /// What each agent exposes to koon, and what it does not.
        #[arg(long)]
        support: bool,
    },
    /// Tokens per session, task and project, read from the agents' transcripts.
    Usage {
        /// Machine-readable output (JSON).
        #[arg(long)]
        json: bool,
    },
    /// A task's steps in order, and where a passing check started failing.
    Replay { task: String },
    /// Work Graph suggestions: infer, accept, reject.
    #[command(subcommand)]
    Graph(graph::GraphCmd),
    /// Carry a task's context to another machine.
    #[command(subcommand)]
    Passport(passport::PassportCmd),
    /// Fork a Claude Code session: a new one from its history, the parent untouched.
    Fork {
        /// The agent's session id, or its first characters.
        session: String,
        /// Run the fork in a new Git worktree on its own branch.
        #[arg(long)]
        worktree: bool,
    },
    /// Agent sessions running in the cloud, read-only.
    Cloud,
    /// How long your work loops take: medians of the last 30 days, from this machine only.
    Stats,
    /// Every conversation and every decision, found by words.
    Search {
        /// The words to find (all of them).
        #[arg(required = true)]
        words: Vec<String>,
    },
    /// What changed since you last worked here, each line with its source.
    Brief,
    /// One health line from the existing doctors (no new probe runs).
    Health,
    /// Start Claude Code here, recorded as a session.
    Claude,
    /// Start Codex here, recorded as a session.
    Codex,
    /// Start OpenCode here, recorded as a session.
    Opencode,
    /// Called by the Claude Code plugin's hooks (JSON on stdin).
    #[command(hide = true)]
    Hook { event: String },
    /// MCP server for agents (stdio): koon_remember, koon_resume, koon_evidence.
    Mcp,
    /// Run a saved launch (~/.config/koon/recipes.toml, .koon/recipes.toml).
    Recipe { name: String },
    /// The checks koon runs to verify work here (build, tests, lint): list, add, remove.
    Checks {
        #[command(subcommand)]
        cmd: Option<checks::ChecksCmd>,
    },
    /// A task's acceptance criteria and what proves each (link to a check, verify by hand).
    Criteria {
        /// The task (T-3, TASK-20, ABC-142); default: the branch's task.
        #[arg(long)]
        task: Option<String>,
        #[command(subcommand)]
        cmd: Option<criteria::CriteriaCmd>,
    },
    /// Run the checks (output live) and record each result as verified evidence.
    Verify {
        /// The task (T-3, TASK-20, ABC-142); default: the branch's task.
        #[arg(long)]
        task: Option<String>,
        /// Keep going after a failure.
        #[arg(long)]
        all: bool,
    },
    /// Status line for Claude Code (JSON on stdin).
    Statusline {
        /// An existing status line command to keep above ours.
        #[arg(long)]
        then: Option<String>,
    },
    /// Add the status line to Claude Code's settings (asks first) and show how to install the plugin.
    Init {
        /// Settings file (default: ~/.claude/settings.json).
        #[arg(long)]
        settings: Option<PathBuf>,
        /// Do not ask.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum SessionCmd {
    /// Launch an agent here; returns when it exits.
    New {
        /// claude, codex or opencode (default: the first installed).
        #[arg(long)]
        agent: Option<String>,
        /// Task to work on, like T-3.
        #[arg(long)]
        task: Option<String>,
        /// First prompt, passed to the agent.
        #[arg(long)]
        prompt: Option<String>,
    },
    /// The sessions of this workspace, newest first.
    List {
        /// Machine-readable output (JSON).
        #[arg(long)]
        json: bool,
        /// Include archived sessions.
        #[arg(long)]
        all: bool,
        /// Every Claude Code and Codex session on this machine, all projects.
        #[arg(long)]
        everywhere: bool,
    },
    /// Resume a session by its id, like S-6.
    Resume { session: String },
    /// Hand a session's last exchanges (Claude Code, Codex or Cursor) to another agent.
    Handoff {
        /// The agent's session id, or its first characters.
        session: String,
        /// claude, codex, opencode or cursor.
        #[arg(long)]
        to: String,
        /// Print the text instead of launching the agent.
        #[arg(long)]
        print: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum TaskCmd {
    /// Create a local task.
    New {
        title: String,
        /// What the task is about; its first line shows in the banner.
        #[arg(long)]
        description: Option<String>,
    },
    /// Every task, with its plan progress and what blocks it.
    List {
        /// Machine-readable output (JSON).
        #[arg(long)]
        json: bool,
    },
    /// A task: its plan, blockers, sessions and timeline.
    Show {
        /// The task, like T-3.
        task: String,
        /// Machine-readable output (JSON).
        #[arg(long)]
        json: bool,
    },
    /// Attach a session to a task (`none` detaches it).
    Attach { session: String, task: String },
}

#[derive(Debug, Subcommand)]
pub enum WorkspaceCmd {
    /// Every workspace koon has seen.
    List,
}

/// The whole command line, from `args` (the program name first).
pub fn main_with(args: Vec<String>) -> std::process::ExitCode {
    let cli = Cli::parse_from(args);
    match run(cli) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("koon: {err:#}");
            std::process::ExitCode::FAILURE
        }
    }
}

pub fn run(cli: Cli) -> Result<()> {
    // Renamed from `work`: its folders move to `koon` once (never over existing ones).
    if std::env::var_os(koon::paths::DATA_DIR_ENV).is_none()
        && let Some(home) = dirs::home_dir()
        && let Err(err) = koon::paths::migrate_legacy(&home)
    {
        eprintln!("koon: {err:#}");
    }
    // Entry points called by Claude Code must not depend on the current directory being
    // a workspace, and must never fail loudly.
    match &cli.command {
        Some(Cmd::Hook { event }) => {
            if let Err(err) = koon::claude::hooks::run(event, &koon::claude::read_stdin_json()) {
                eprintln!("koon hook {event}: {err:#}");
            }
            return Ok(());
        }
        Some(Cmd::Statusline { then }) => {
            if let Err(err) =
                koon::claude::statusline::run(&koon::claude::read_stdin_json(), then.as_deref())
            {
                eprintln!("koon statusline: {err:#}");
            }
            return Ok(());
        }
        Some(Cmd::Init { settings, yes }) => {
            return koon::claude::init::run(settings.as_deref(), *yes);
        }
        Some(Cmd::Cloud) => return cloud::run(),
        Some(Cmd::Agents { support: true, .. }) => {
            agents::support();
            return Ok(());
        }
        Some(Cmd::Mcp) => {
            let dir = match &cli.dir {
                Some(d) => d.clone(),
                None => std::env::current_dir()?,
            };
            return koon::claude::mcp::serve(&dir);
        }
        _ => {}
    }
    let dir = match cli.dir {
        Some(dir) => dir,
        None => std::env::current_dir().context("cannot read the current directory")?,
    };
    let mut ctx = Context::open(&dir)?;
    for notice in &ctx.notices {
        eprintln!("work: {notice}");
    }
    match cli.command {
        // `koon` alone opens the interface on Home. Piped or scripted (no terminal on
        // both ends), it prints where the work stands, as `koon status` does.
        None if interactive() => ui(ctx),
        None => output::status(&ctx, false),
        Some(Cmd::Claude) => start(&ctx, AgentKind::Claude),
        Some(Cmd::Codex) => start(&ctx, AgentKind::Codex),
        Some(Cmd::Opencode) => start(&ctx, AgentKind::OpenCode),
        Some(Cmd::Status { json }) => output::status(&ctx, json),
        Some(Cmd::Session(cmd)) => session(&ctx, cmd),
        Some(Cmd::Task(cmd)) => task(&ctx, cmd),
        Some(Cmd::Changes { json }) => output::changes(&ctx, json),
        Some(Cmd::Workspace(WorkspaceCmd::List)) => output::workspaces(&ctx),
        Some(Cmd::Doctor) => doctor::run(&ctx),
        Some(Cmd::Ui) => ui(ctx),
        Some(Cmd::Recipe { name }) => recipe(&ctx, &name),
        Some(Cmd::Checks { cmd }) => checks::run(&ctx.workspace.root, cmd),
        Some(Cmd::Verify { task, all }) => verify::run(&ctx, task.as_deref(), all),
        Some(Cmd::Criteria { task, cmd }) => criteria::run(&ctx, task.as_deref(), cmd),
        Some(Cmd::Remember {
            text,
            kind,
            task,
            project,
            replaces,
            actor,
            source,
        }) => memory::remember(
            &ctx,
            &text,
            &kind,
            if project {
                Some(memory::PROJECT)
            } else {
                task.as_deref()
            },
            replaces,
            actor.as_deref(),
            &source,
        ),
        Some(Cmd::Resume { task, json }) => memory::resume(&ctx, task.as_deref(), json),
        Some(Cmd::Evidence {
            label,
            pass,
            fail,
            task,
        }) => memory::evidence(&ctx, &label, pass && !fail, task.as_deref()),
        Some(Cmd::Memory { task, json }) => memory::list(&ctx, task.as_deref(), json),
        Some(
            Cmd::Hook { .. } | Cmd::Statusline { .. } | Cmd::Init { .. } | Cmd::Mcp | Cmd::Cloud,
        ) => Ok(()),
        Some(Cmd::Forget { note }) => {
            ctx.store.forget(note)?;
            println!("Note {note} forgotten.");
            Ok(())
        }
        Some(Cmd::Capabilities) => capabilities::list(&ctx),
        Some(Cmd::Permissions) => capabilities::permissions(&ctx),
        Some(Cmd::McpServers { probe, agent }) => {
            capabilities::mcp(&ctx, probe.as_deref(), agent.as_deref())
        }
        Some(Cmd::Env) => {
            let root = &ctx.workspace.root;
            print!("{}", koon::env::report(&koon::env::detect(root)));
            let findings = koon::env::doctor::check(root);
            if !findings.is_empty() {
                println!("\nDoctor");
            }
            for f in findings {
                println!("  ✕ {}  · {}", f.what, f.fix);
            }
            Ok(())
        }
        Some(Cmd::Bookmark(cmd)) => bookmark::run(&ctx, cmd),
        Some(Cmd::Tracker(cmd)) => tracker::run(&mut ctx, cmd),
        Some(Cmd::Agents { json, .. }) => agents::run(&ctx, json),
        Some(Cmd::Usage { json }) => usage::run(&ctx, json),
        Some(Cmd::Replay { task }) => replay::run(&ctx, &task),
        Some(Cmd::Graph(cmd)) => graph::run(&ctx, cmd),
        Some(Cmd::Passport(cmd)) => passport::run(&ctx, cmd),
        Some(Cmd::Fork { session, worktree }) => fork::run(&ctx, &session, worktree),
        Some(Cmd::Stats) => stats::run(&ctx),
        Some(Cmd::Search { words }) => search::run(&ctx, &words.join(" ")),
        Some(Cmd::Brief) => brief(&ctx),
        Some(Cmd::Health) => health::run(&ctx),
        Some(Cmd::Confirm { note }) => {
            ctx.store.confirm_note(note)?;
            println!("Note {note} confirmed.");
            Ok(())
        }
    }
}

/// `work recipe <name>`: the exact command first, then the agent in this terminal.
fn recipe(ctx: &Context, name: &str) -> Result<()> {
    let data = koon::app::load(ctx)?;
    if let Some(error) = &data.recipe_error {
        anyhow::bail!("{error}");
    }
    let Some(recipe) = data.recipes.iter().find(|r| r.name == name) else {
        let names: Vec<&str> = data.recipes.iter().map(|r| r.name.as_str()).collect();
        anyhow::bail!(
            "No recipe named '{name}'. Recipes here: {}",
            if names.is_empty() {
                "none".to_string()
            } else {
                names.join(", ")
            }
        );
    };
    println!(
        "{}",
        koon::recipes::plan(recipe, &ctx.workspace.root).display()
    );
    let outcome = koon::app::run_agent(
        ctx,
        &data,
        &koon::app::LaunchRequest::Recipe(recipe.clone()),
    )?;
    println!("S-{} ended", outcome.session_id);
    Ok(())
}

fn session(ctx: &Context, cmd: SessionCmd) -> Result<()> {
    match cmd {
        SessionCmd::List {
            json,
            everywhere: true,
            ..
        } => output::agent_sessions(json),
        SessionCmd::List { json, all, .. } => output::sessions(ctx, json, all),
        SessionCmd::New {
            agent,
            task,
            prompt,
        } => {
            let data = Data::load(&ctx.store, &ctx.workspace)?;
            let agent = match agent {
                Some(id) => AgentKind::parse(&id).with_context(|| {
                    format!("unknown agent '{id}': use claude, codex or opencode")
                })?,
                None => data
                    .installed_agents()
                    .next()
                    .context("no agent found in PATH: install Claude Code, Codex or OpenCode")?,
            };
            let task_id = task.map(|t| ctx.resolve_task(&t)).transpose()?;
            if let Some(blockers) = task_id
                .map(|id| output::blocked_by(ctx, id))
                .transpose()?
                .flatten()
            {
                eprintln!("Note: this task is blocked by {blockers}. Starting anyway.");
            }
            if let Some(id) = task_id {
                // The card handed over to the agent, weighed first (Context Budget).
                let card = ctx.fitted_card(&koon::store::Scope::Task(id))?;
                eprintln!("Handing over T-{id}'s card: {}", memory::weight(&card));
            }
            launch(
                ctx,
                &data,
                &LaunchRequest::New {
                    agent,
                    task_id,
                    prompt,
                },
            )
        }
        SessionCmd::Handoff { session, to, print } => handoff::run(ctx, &session, &to, print),
        SessionCmd::Resume { session } => {
            let data = data_with_commits(ctx)?;
            let id = koon::identity::parse_id(&session, 'S')?;
            if let Some(line) = since_checkpoint(ctx, &data, id)? {
                eprintln!("{line}");
            }
            launch(ctx, &data, &LaunchRequest::Resume { session_id: id })
        }
    }
}

/// The data with the branch's own commits, which the screens read apart.
fn data_with_commits(ctx: &Context) -> Result<Data> {
    let root = &ctx.workspace.root;
    Ok(Data {
        branch_commits: koon::git::commits_dated(root, &koon::git::default_base(root)),
        ..Data::load(&ctx.store, &ctx.workspace)?
    })
}

fn brief(ctx: &Context) -> Result<()> {
    let data = data_with_commits(ctx)?;
    let now = koon::time::now();
    let since = koon::brief::since(&data, now, koon::brief::SITTING_GAP);
    let checkpoints = ctx.store.checkpoints_since(since)?;
    let items = koon::brief::items(&data, &checkpoints, since);
    println!(
        "{} · since {} ({})",
        ctx.workspace.name,
        koon::time::date(since),
        koon::time::ago(since, now)
    );
    if items.is_empty() {
        println!("  nothing changed");
    }
    for i in &items {
        println!(
            "  {:<10} {}  ({})  → {}",
            koon::time::ago(i.at, now),
            i.what,
            i.source,
            i.open
        );
    }
    Ok(())
}

/// `koon claude` (codex, opencode): that agent, started here.
fn start(ctx: &Context, agent: AgentKind) -> Result<()> {
    session(
        ctx,
        SessionCmd::New {
            agent: Some(agent.id().to_string()),
            task: None,
            prompt: None,
        },
    )
}

/// Context Diff from the session's last checkpoint (else its last sign of life):
/// `Since the last turn of S-6 (2 h ago): 3 commits · 1 decision`.
fn since_checkpoint(ctx: &Context, data: &Data, id: i64) -> Result<Option<String>> {
    let Some(session) = data.sessions.iter().find(|s| s.id == id) else {
        return Ok(None);
    };
    let (what, at) = match ctx.store.last_checkpoint(id)? {
        Some(c) => ("the last turn of ", c.at),
        None => ("", session.last_seen_at),
    };
    let facts = koon::app::continuity::since(data, session.task_id, at);
    let facts = if facts.is_empty() {
        "nothing changed".to_string()
    } else {
        facts.join(" · ")
    };
    let ago = koon::time::ago(at, koon::time::now());
    Ok(Some(format!(
        "Since {what}{} ({ago}): {facts}",
        session.key()
    )))
}

/// Runs an agent in the terminal, recorded as a session; returns when it exits.
pub fn launch(ctx: &Context, data: &Data, request: &LaunchRequest) -> Result<()> {
    let outcome = koon::app::run_agent(ctx, data, request)?;
    let code = outcome
        .exit_code
        .map_or_else(|| "end not observed".to_string(), |c| format!("exit {c}"));
    println!("S-{} ended · {code}", outcome.session_id);
    Ok(())
}

/// The interface. Resuming work hands the terminal to the agent; when the agent stops,
/// the interface comes back where the person was.
/// A person at a terminal: keys come in and the screen goes out.
fn interactive() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

fn ui(mut ctx: Context) -> Result<()> {
    // What the interface keeps while the person is in an agent or a command.
    let mut memory = koon_tui::Memory::default();
    loop {
        match koon_tui::run(&mut ctx, &mut memory)? {
            koon_tui::Outcome::Quit => return Ok(()),
            koon_tui::Outcome::Launch(request) => {
                let data = data_with_commits(&ctx)?;
                launch(&ctx, &data, &request)?;
            }
            koon_tui::Outcome::Run(command) => run_for_ui(&command)?,
            koon_tui::Outcome::Switch(dir) => {
                ctx = Context::open(&dir)?;
                memory = koon_tui::Memory::default();
            }
        }
    }
}

/// Run what the interface asked for in the plain terminal (koon itself or another
/// program), then wait for Enter so the output can be read before coming back.
fn run_for_ui(command: &koon_tui::bar::Command) -> Result<()> {
    use std::io::BufRead;
    let program = match &command.program {
        Some(p) => std::path::PathBuf::from(p),
        None => std::env::current_exe().context("cannot find the koon program")?,
    };
    let shown = std::iter::once(command.program.as_deref().unwrap_or("koon"))
        .chain(command.args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    println!("\n$ {shown}\n");
    match std::process::Command::new(&program)
        .args(&command.args)
        .status()
    {
        Ok(status) if !status.success() => println!("\n{shown} ended with {status}."),
        Ok(_) => {}
        Err(err) => println!("\nCould not run {shown}: {err}"),
    }
    println!("\nPress Enter to return to koon.");
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(())
}

fn task(ctx: &Context, cmd: TaskCmd) -> Result<()> {
    match cmd {
        TaskCmd::New { title, description } => {
            let task = ctx.store.create_task(&title, description.as_deref())?;
            println!("{} created: {}", task.key(), task.title);
            Ok(())
        }
        TaskCmd::List { json } => output::tasks(ctx, json),
        TaskCmd::Show { task, json } => output::task(ctx, ctx.resolve_task(&task)?, json),
        TaskCmd::Attach { session, task } => {
            let session_id = koon::identity::parse_id(&session, 'S')?;
            let task_id = if task.eq_ignore_ascii_case("none") {
                None
            } else {
                Some(ctx.resolve_task(&task)?)
            };
            if let Some(id) = task_id {
                ctx.store
                    .get_task(id)?
                    .with_context(|| format!("task T-{id} does not exist"))?;
            }
            ctx.store.attach_session(session_id, task_id)?;
            match task_id {
                Some(id) => println!("Session S-{session_id} attached to T-{id}."),
                None => println!("Session S-{session_id} detached."),
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use koon::identity::parse_id;

    #[test]
    fn ids_are_parsed_forgivingly() -> anyhow::Result<()> {
        assert_eq!(parse_id("S-6", 'S')?, 6);
        assert_eq!(parse_id("s6", 'S')?, 6);
        assert_eq!(parse_id(" 12 ", 'T')?, 12);
        assert!(parse_id("X-1", 'T').is_err());
        Ok(())
    }
}
