//! `koon graph suggest|accept|reject`: the Work Graph's suggestions, with their reason.
//! Accepted links become declared; rejected ones never come back.

use anyhow::Result;
use clap::Subcommand;

use koon::context::Context;
use koon::store::{Confidence, Entity, EntityKind, NewLink, Relation};

/// How many commits are read for suggestions.
const COMMITS: usize = 200;

#[derive(Debug, Subcommand)]
pub enum GraphCmd {
    /// Infer links (commits to the tasks they implement) and list the open suggestions.
    Suggest,
    /// Accept a suggestion: it becomes a declared link.
    Accept { link: i64 },
    /// Reject a suggestion: it is never suggested again.
    Reject { link: i64 },
}

pub fn run(ctx: &Context, cmd: GraphCmd) -> Result<()> {
    let now = koon::time::now();
    match cmd {
        GraphCmd::Accept { link } => {
            let accepted = ctx.store.accept_link(link, now)?;
            println!("Accepted: link {} is now declared.", accepted.id);
        }
        GraphCmd::Reject { link } => {
            ctx.store.reject_link(link, now)?;
            println!("Rejected: link {link} will not be suggested again.");
        }
        GraphCmd::Suggest => suggest(ctx, now)?,
    }
    Ok(())
}

fn suggest(ctx: &Context, now: i64) -> Result<()> {
    let tasks: Vec<(i64, String)> = ctx
        .store
        .list_tasks()?
        .into_iter()
        .map(|t| (t.id, t.title))
        .collect();
    let commits = koon::git::subjects(&ctx.workspace.root, COMMITS);
    let mut added = 0;
    for s in koon::suggest::commits_to_tasks(&commits, &tasks) {
        let new = NewLink {
            from: Entity::new(EntityKind::Commit, &s.commit),
            relation: Relation::Implements,
            to: Entity::new(EntityKind::Task, s.task_id),
            confidence: Confidence::Inferred,
            source: "koon:words".to_string(),
            reason: Some(s.reason),
            at: now,
        };
        added += usize::from(ctx.store.suggest_link(&new)?.is_some());
    }
    let titles: std::collections::HashMap<String, String> = tasks
        .into_iter()
        .map(|(id, t)| (id.to_string(), t))
        .collect();
    let open: Vec<_> = ctx
        .store
        .current_links()?
        .into_iter()
        .filter(|l| l.confidence.is_suggestion())
        .collect();
    println!(
        "{added} new suggestion(s); {} open. Accept or reject each by its number.",
        open.len()
    );
    for l in &open {
        let title = titles.get(&l.to.id).map_or("", String::as_str);
        println!(
            "  #{:<5} {} {} T-{} {}  — {}",
            l.id,
            l.from.id,
            l.relation.as_str(),
            l.to.id,
            koon::fit::line(title, 40),
            l.reason.as_deref().unwrap_or("")
        );
    }
    Ok(())
}
