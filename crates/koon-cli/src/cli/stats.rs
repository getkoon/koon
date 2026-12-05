//! `koon stats`: how long your work loops take, from this machine's own records.

use anyhow::Result;
use koon::context::Context;

pub fn run(ctx: &Context) -> Result<()> {
    let store = &ctx.store;
    let pr_links: Vec<(i64, String)> = store
        .pull_request_links()?
        .into_iter()
        .map(|(task, url, _)| (task, url))
        .collect();
    let (tasks, sessions) = (store.list_tasks()?, store.list_sessions(true)?);
    let (notes, evidence) = (store.all_task_notes()?, store.all_task_evidence()?);
    let pull_requests = store.pull_requests()?;
    let facts = koon::stats::Facts {
        tasks: &tasks,
        sessions: &sessions,
        notes: &notes,
        evidence: &evidence,
        pull_requests: &pull_requests,
        pr_links: &pr_links,
        now: koon::time::now(),
    };
    print!("{}", koon::stats::report(&koon::stats::loops(&facts)));
    Ok(())
}
