//! Records an Automatic Checkpoint when Claude Code ends a turn (its `Stop` hook): the
//! commit, the working changes and what the turn did, read from the transcript.

use std::path::Path;

use anyhow::Result;

use crate::context::Context;
use koon_adapters::agents::AgentKind;
use koon_engine::store::{NewCheckpoint, Session};

pub fn record(ctx: &Context, session: &Session, transcript: Option<&Path>) -> Result<i64> {
    let since = ctx
        .store
        .last_checkpoint(session.id)?
        .map_or(session.created_at, |c| c.at);
    let turn = transcript
        .and_then(|t| koon_adapters::activity::recent(AgentKind::Claude, t))
        .map(|a| a.since(since))
        .unwrap_or_default();
    let head = koon_engine::git::code_state(&ctx.workspace.root).map(|(sha, _)| sha);
    let changes = koon_engine::git::working_stat(&ctx.workspace.root);
    ctx.store.add_checkpoint(&NewCheckpoint {
        session_id: session.id,
        task_id: session.task_id,
        at: koon_engine::time::now(),
        head: head.as_deref(),
        changes: changes.as_deref(),
        files: &turn.files,
        commands: i64::try_from(turn.commands).unwrap_or(i64::MAX),
        errors: i64::try_from(turn.errors).unwrap_or(i64::MAX),
    })
}
