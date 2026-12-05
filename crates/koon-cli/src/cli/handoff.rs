//! `koon session handoff`: pass a session's last exchanges to another agent — from
//! Claude Code, Codex or Cursor to any agent installed here (Agentic Handoff). The text
//! is weighed before it is sent; private sessions are never read.

use anyhow::{Context as _, Result, bail};

use koon::agents::AgentKind;
use koon::app::continuity::{EXCHANGES, continue_prompt};
use koon::app::{Data, LaunchRequest};
use koon::context::Context;
use koon::history::{AgentSession, Roots};

/// The session whose id starts with `prefix` (at least 6 characters), never a private one.
pub fn find(ctx: &Context, prefix: &str) -> Result<AgentSession> {
    if prefix.len() < 6 {
        bail!("give at least 6 characters of the session id");
    }
    let roots = Roots::home().context("cannot find the home directory")?;
    let mut matches: Vec<AgentSession> = koon::history::scan(&roots)
        .into_iter()
        .filter(|s| s.id.starts_with(prefix))
        .collect();
    let session = match matches.len() {
        0 => bail!("no session starts with {prefix} (see koon session list --everywhere)"),
        1 => matches.remove(0),
        n => bail!("{n} sessions start with {prefix}: give more of the id"),
    };
    let private = ctx.registry.private_sessions()?.contains(&session.id);
    if private {
        bail!("this session is private: koon does not read it");
    }
    Ok(session)
}

pub fn run(ctx: &Context, session: &str, to: &str, print: bool) -> Result<()> {
    let to = AgentKind::parse(to).with_context(|| format!("unknown agent '{to}'"))?;
    let from = find(ctx, session)?;
    let exchanges = koon::history::peek(from.agent, &from.file, EXCHANGES);
    if exchanges.is_empty() {
        bail!("no readable exchange in this session's transcript");
    }
    // The same prompt as switching agent in koon: quotes, never a summary.
    let stat = koon::git::working_stat(&from.cwd);
    let prompt = continue_prompt(from.agent.name(), &from.title, &exchanges, stat.as_deref());
    if print {
        println!("{prompt}");
        return Ok(());
    }
    eprintln!(
        "Handing {} exchanges of “{}” to {}: ~{} tokens",
        exchanges.len(),
        from.title,
        to.name(),
        koon::memory::estimate_tokens(&prompt)
    );
    if koon::agents::find_in_path(to.binary()).is_none() {
        bail!(
            "{} is not installed here ({} not in PATH): handing off to it is unsupported; \
             use --print and paste the text",
            to.name(),
            to.binary()
        );
    }
    if !from.cwd.starts_with(&ctx.workspace.root) && !ctx.workspace.root.starts_with(&from.cwd) {
        eprintln!(
            "Note: the session ran in {}; the new one starts here.",
            from.cwd.display()
        );
    }
    let data = Data::load(&ctx.store, &ctx.workspace)?;
    super::launch(
        ctx,
        &data,
        &LaunchRequest::New {
            agent: to,
            task_id: None,
            prompt: Some(prompt),
        },
    )
}
