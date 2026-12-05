//! `koon session fork`: a new Claude Code session from another one's history, in the
//! same folder or — in one step — in a new Git worktree on its own branch. The parent
//! session is never written to (verified on a real session: docs/agent-data.md).

use anyhow::{Result, bail};

use koon::agents::AgentKind;
use koon::app::{Data, LaunchRequest};
use koon::context::Context;

pub fn run(ctx: &Context, session: &str, worktree: bool) -> Result<()> {
    let parent = super::handoff::find(ctx, session)?;
    if parent.agent != AgentKind::Claude {
        bail!(
            "{} cannot fork a session (Claude Code only)",
            parent.agent.name()
        );
    }
    let cwd = if worktree {
        let root = &ctx.workspace.root;
        let (path, branch) = koon::worktree::plan(
            root,
            &format!("fork {}", parent.title),
            &koon::worktree::taken(root),
        );
        eprintln!("{}", koon::worktree::command(&path, &branch));
        koon::worktree::add(root, &path, &branch)?;
        path
    } else {
        parent.cwd.clone()
    };
    // The fork runs where its folder is: its own workspace when it is a new worktree.
    let here = Context::open(&cwd)?;
    let data = Data::load(&here.store, &here.workspace)?;
    let request = LaunchRequest::Fork {
        agent: parent.agent,
        id: parent.id,
        cwd,
        title: parent.title,
    };
    super::launch(&here, &data, &request)
}
