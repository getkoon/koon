//! `koon tracker`: connect Linear or Jira (read-only), fetch their issues and the pull
//! requests of this repository, and see where each tracker stands. Tokens go to the
//! system keychain; they are read from stdin, never from the command line.

use std::io::{BufRead, IsTerminal};
use std::process::Command;

use anyhow::{Context as _, Result};
use clap::Subcommand;

use koon::context::Context;
use koon::trackers::Provider;

#[derive(Debug, Subcommand)]
pub enum TrackerCmd {
    /// Each tracker: connected or not, its filter, its issues and its last sync.
    Status,
    /// Connect a tracker, read-only. The token is asked for (hidden) or read from stdin.
    #[command(subcommand)]
    Connect(Connect),
    /// Disconnect a tracker and remove its token from the keychain.
    Disconnect {
        /// linear or jira.
        provider: String,
    },
    /// The part of a tracker this workspace looks at: a Linear team or a Jira project.
    Filter {
        /// linear or jira.
        provider: String,
        /// The team or project key; none looks at everything assigned to you.
        value: Option<String>,
    },
    /// Fetch the issues of every connected tracker and this repository's pull requests now.
    Sync,
}

#[derive(Debug, Subcommand)]
pub enum Connect {
    /// Linear, with a personal API key.
    Linear,
    /// Jira Cloud, with an API token of this account.
    Jira {
        /// The site, like acme.atlassian.net (a pasted page of it works too).
        #[arg(long)]
        site: String,
        /// The account's e-mail address.
        #[arg(long)]
        email: String,
    },
}

pub fn run(ctx: &mut Context, cmd: TrackerCmd) -> Result<()> {
    match cmd {
        TrackerCmd::Status => status(ctx),
        TrackerCmd::Connect(Connect::Linear) => connect(ctx, Provider::Linear, &[]),
        TrackerCmd::Connect(Connect::Jira { site, email }) => {
            connect(ctx, Provider::Jira, &[site, email])
        }
        TrackerCmd::Disconnect { provider } => disconnect(ctx, parse(&provider)?),
        TrackerCmd::Filter { provider, value } => filter(ctx, parse(&provider)?, value),
        TrackerCmd::Sync => sync_now(ctx),
    }
}

fn parse(id: &str) -> Result<Provider> {
    Provider::parse(&id.to_lowercase())
        .with_context(|| format!("unknown tracker '{id}': linear or jira"))
}

fn status(ctx: &Context) -> Result<()> {
    let issues = ctx.store.issues()?;
    let states = ctx.store.sync_states()?;
    let filters = ctx.settings.workspace(&ctx.workspace.root);
    let now = koon::time::now();
    for provider in Provider::ALL {
        let name = provider.id();
        if !ctx.settings.connected(provider) {
            println!("{name:<8} not connected · koon tracker connect {name}");
            continue;
        }
        let filter = match provider {
            Provider::Linear => filters.linear_team.as_deref(),
            Provider::Jira => filters.jira_project.as_deref(),
        };
        let count = issues.iter().filter(|i| i.provider == name).count();
        let state = states.iter().find(|s| s.provider == name);
        let synced = match state {
            Some(s) if s.last_error.is_some() => {
                format!(
                    "last sync failed: {}",
                    s.last_error.as_deref().unwrap_or_default()
                )
            }
            Some(s) => s.last_ok_at.map_or_else(
                || "never synced".to_string(),
                |at| format!("synced {}", koon::time::ago(at, now)),
            ),
            None => "never synced · koon tracker sync".to_string(),
        };
        println!(
            "{name:<8} connected · {} · {count} issue{} · {synced}",
            filter.map_or_else(
                || "everything assigned to you".to_string(),
                |f| format!("filter {f}")
            ),
            if count == 1 { "" } else { "s" }
        );
    }
    Ok(())
}

/// Stores the key in the keychain, marks the tracker connected, then syncs it.
fn connect(ctx: &mut Context, provider: Provider, fields: &[String]) -> Result<()> {
    eprintln!("Create a key at {}", koon::connect::key_page(provider));
    let token = read_token(provider)?;
    koon::connect::connect(ctx, provider, fields, &token)?;
    println!("{} connected (read-only)", provider.name());
    sync_now(ctx)
}

fn disconnect(ctx: &mut Context, provider: Provider) -> Result<()> {
    koon::connect::disconnect(ctx, provider)?;
    println!(
        "{} disconnected; its token was removed from the keychain",
        provider.name()
    );
    Ok(())
}

fn filter(ctx: &mut Context, provider: Provider, value: Option<String>) -> Result<()> {
    match koon::connect::filter(ctx, provider, value.as_deref())? {
        Some(v) => println!("{} here: {v} only", provider.name()),
        None => println!("{} here: everything assigned to you", provider.name()),
    }
    if ctx.settings.connected(provider) {
        sync_now(ctx)?;
    }
    Ok(())
}

fn sync_now(ctx: &mut Context) -> Result<()> {
    let errors = ctx.sync_and_wait();
    for error in &errors {
        eprintln!("koon: {error}");
    }
    let issues = ctx.store.issues()?.len();
    let pulls = ctx.store.pull_requests()?.len();
    println!(
        "{issues} issue{} · {pulls} pull request{}",
        if issues == 1 { "" } else { "s" },
        if pulls == 1 { "" } else { "s" }
    );
    anyhow::ensure!(errors.is_empty(), "the sync did not complete");
    Ok(())
}

/// One line from stdin; on a terminal, asked for with the typing hidden.
fn read_token(provider: Provider) -> Result<String> {
    let stdin = std::io::stdin();
    let terminal = stdin.is_terminal();
    if terminal {
        eprint!("{} token (hidden): ", provider.name());
        if !echo(false) {
            eprint!("(the token shows as you type) ");
        }
    }
    let mut line = String::new();
    let read = stdin.lock().read_line(&mut line);
    if terminal {
        echo(true);
        eprintln!();
    }
    read.context("cannot read the token")?;
    let token = line.trim();
    anyhow::ensure!(!token.is_empty(), "no token given");
    Ok(token.to_string())
}

/// Turns the terminal's echo on or off; says whether it worked.
fn echo(on: bool) -> bool {
    Command::new("stty")
        .arg(if on { "echo" } else { "-echo" })
        .status()
        .is_ok_and(|s| s.success())
}
