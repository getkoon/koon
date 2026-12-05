//! Loading what koon knows about a workspace, from its store and its files.

use anyhow::Result;

use super::Data;
use crate::context::Context;

/// Data of the workspace plus the list of known workspaces.
pub fn load(ctx: &Context) -> Result<Data> {
    // Backlog.md files may have changed (edited by an agent or the backlog CLI).
    ctx.sync_backlog()?;
    let mut data = Data::load(&ctx.store, &ctx.workspace)?;
    data.recent = ctx.registry.recent()?;
    data.marks = ctx.registry.marks()?;
    data.bookmarks = ctx.registry.bookmarks()?;
    // A broken recipes file never stops work: the error says where it is wrong.
    match koon_engine::paths::config_dir()
        .and_then(|c| koon_adapters::recipes::load(&c, &ctx.workspace.root))
    {
        Ok(book) => {
            data.recipes = book.recipes;
            data.workflows = book.workflows;
        }
        Err(err) => data.recipe_error = Some(format!("{err:#}")),
    }
    // Checks are read from files only (never run); a broken file is said, not fatal.
    match koon_engine::checks::load(&ctx.workspace.root) {
        Ok((checks, _)) => data.checks = checks,
        Err(err) => data.checks_error = Some(format!("{err:#}")),
    }
    data.criteria = criteria(&data);
    // Releases and the branch's commits: local Git, read for the Delivery Timeline.
    if ctx.workspace.git.is_some() {
        let root = &ctx.workspace.root;
        // One git call per pull request: only those of a task, merged within a month.
        let recent = data.now - RELEASE_WINDOW;
        let linked: Vec<&str> = data
            .pr_links
            .iter()
            .map(|(_, url, _)| url.as_str())
            .collect();
        data.releases = data
            .pull_requests
            .iter()
            .filter(|p| {
                linked.contains(&p.url.as_str()) && p.merged_at.is_some_and(|at| at >= recent)
            })
            .filter_map(|p| {
                let sha = p.merge_sha.as_deref()?;
                Some((p.url.clone(), koon_engine::git::release_of(root, sha)?))
            })
            .collect();
        data.branch_commits =
            koon_engine::git::commits_dated(root, &koon_engine::git::default_base(root));
        let notes: Vec<_> = data.notes.iter().chain(&data.project_notes).collect();
        data.stale_notes = koon_engine::freshness::from_git(root, &notes);
    }
    data.connected = koon_adapters::trackers::sync::sources(
        &ctx.settings,
        &ctx.workspace.root,
        ctx.workspace.branch(),
    )
    .iter()
    .map(koon_adapters::trackers::sync::Source::provider)
    .collect();
    data.syncing.clone_from(&ctx.syncing);
    Ok(data)
}

/// How far back a merged pull request is looked up in the tags (30 days).
const RELEASE_WINDOW: i64 = 30 * 86_400;

/// Each task's acceptance criteria from its source: the Backlog.md file (Markdown is the
/// source of truth), else a checklist in its description.
fn criteria(data: &Data) -> Vec<(i64, Vec<koon_engine::acceptance::Criterion>)> {
    data.tasks
        .iter()
        .filter_map(|task| {
            let from_file = data
                .issue_of(task.id)
                .filter(|i| i.provider == koon_adapters::backlog::PROVIDER)
                .and_then(|i| i.url.as_deref())
                .and_then(|path| std::fs::read_to_string(path).ok())
                .map(|file| koon_engine::acceptance::from_backlog(&file));
            let list = from_file.unwrap_or_else(|| {
                koon_engine::acceptance::checklist(task.description.as_deref().unwrap_or_default())
            });
            (!list.is_empty()).then_some((task.id, list))
        })
        .collect()
}
