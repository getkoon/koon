//! The plan that exports a decision: an ADR file in `docs/adr`, or a Backlog.md decision
//! when the project keeps its decisions there — shown in the preview before anything is
//! written; never committed.

use anyhow::{Context as _, Result};

use crate::context::Context;
use koon_adapters::remote::SyncPreview;
use koon_adapters::remote::{Change, Plan};
use koon_engine::store::{NoteKind, Scope};

pub fn plan(ctx: &Context, note_id: i64) -> Result<SyncPreview> {
    let decision = exportable(ctx, note_id)?;
    let scope = decision.task_id.map_or(Scope::Project, Scope::Task);
    let notes = ctx.store.notes(&scope)?;
    let dead_ends: Vec<_> = notes
        .iter()
        .filter(|n| n.kind == NoteKind::DeadEnd && n.superseded_at.is_none())
        .collect();
    let title = koon_engine::fit::line(&decision.text, 80);
    let facts = koon_engine::adr::Facts {
        decision: &decision,
        title: title.clone(),
        context: context_of(ctx, &decision)?,
        dead_ends,
        date: koon_engine::time::date(koon_engine::time::now()),
    };
    let root = &ctx.workspace.root;
    let change = if koon_adapters::backlog::find(root).is_some() {
        if let Some(file) = exported_to_backlog(root, &title) {
            anyhow::bail!("already exported as the Backlog.md decision {file}");
        }
        backlog_decision(&facts)
    } else {
        if let Some(file) = exported_as_adr(root, &decision.text) {
            anyhow::bail!("already exported as {}/{file}", koon_engine::adr::DIR);
        }
        adr_file(ctx, &facts)
    };
    Ok(SyncPreview {
        title: format!("Export the decision \"{title}\" — nothing is committed"),
        plan: Plan {
            changes: vec![change],
        },
    })
}

/// The note, when it is a decision the person confirmed: every export goes through
/// here, since an ADR says "Accepted".
fn exportable(ctx: &Context, note_id: i64) -> Result<koon_engine::store::Note> {
    let decision = ctx
        .store
        .note(note_id)?
        .with_context(|| format!("note {note_id} does not exist"))?;
    anyhow::ensure!(
        decision.kind == NoteKind::Decision,
        "note {note_id} is not a decision"
    );
    match koon_engine::brain::status(&decision, koon_engine::time::now()) {
        koon_engine::brain::Status::Confirmed => Ok(decision),
        koon_engine::brain::Status::Replaced => {
            anyhow::bail!("note {note_id} was replaced: export the note that replaced it")
        }
        _ => anyhow::bail!(
            "note {note_id} is only proposed: confirm it first (koon confirm {note_id})"
        ),
    }
}

/// The work it was decided in: `T-3 JDBC types: support vendor types`, or the project.
fn context_of(ctx: &Context, decision: &koon_engine::store::Note) -> Result<String> {
    let task = match decision.task_id {
        Some(id) => ctx.store.get_task(id)?,
        None => None,
    };
    Ok(match task {
        Some(task) => match task.description.as_deref().map(str::trim) {
            Some(d) if !d.is_empty() => format!("{} {}: {d}", task.key(), task.title),
            _ => format!("{} {}", task.key(), task.title),
        },
        None => format!("A decision for the whole of {}.", ctx.workspace.name),
    })
}

fn backlog_decision(facts: &koon_engine::adr::Facts<'_>) -> Change {
    let alternatives: Vec<&str> = facts.dead_ends.iter().map(|n| n.text.trim()).collect();
    Change::BacklogDecision {
        title: facts.title.clone(),
        context: facts.context.clone(),
        decision: facts.decision.text.trim().to_string(),
        consequences: koon_engine::adr::CONSEQUENCES.to_string(),
        alternatives: if alternatives.is_empty() {
            "None recorded.".to_string()
        } else {
            alternatives.join("; ")
        },
    }
}

/// The record in `docs/adr` whose Decision section is this text, if one is there.
fn exported_as_adr(root: &std::path::Path, text: &str) -> Option<String> {
    let section = format!("## Decision\n\n{}\n", text.trim());
    files_in(&root.join(koon_engine::adr::DIR))
        .into_iter()
        .find(|(_, body)| body.contains(&section))
        .map(|(name, _)| name)
}

/// The Backlog.md decision with this title, if one is there.
fn exported_to_backlog(root: &std::path::Path, title: &str) -> Option<String> {
    let dir = root.join("backlog/decisions");
    files_in(&dir)
        .into_iter()
        .find(|(_, body)| {
            body.lines().any(|l| {
                l.strip_prefix("title:")
                    .is_some_and(|t| t.trim().trim_matches(['\'', '"']) == title)
            })
        })
        .map(|(name, _)| name)
}

/// `(file name, content)` of the Markdown files of a folder.
fn files_in(dir: &std::path::Path) -> Vec<(String, String)> {
    std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| {
                let path = e.ok()?.path();
                (path.extension()? == "md").then_some(())?;
                let name = path.file_name()?.to_string_lossy().into_owned();
                Some((name, std::fs::read_to_string(&path).ok()?))
            })
            .collect()
        })
        .unwrap_or_default()
}

fn adr_file(ctx: &Context, facts: &koon_engine::adr::Facts<'_>) -> Change {
    let dir = ctx.workspace.root.join(koon_engine::adr::DIR);
    let existing: Vec<String> = std::fs::read_dir(&dir)
        .map(|d| {
            d.filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default();
    let number = koon_engine::adr::next_number(&existing);
    Change::File {
        path: format!(
            "{}/{}",
            koon_engine::adr::DIR,
            koon_engine::adr::file_name(number, &facts.title)
        ),
        content: koon_engine::adr::render(number, facts),
    }
}

#[cfg(test)]
mod tests {
    use super::plan;
    use koon_adapters::remote::Change;
    use koon_engine::store::{NewNote, NoteKind, NoteSource, Scope};

    fn decide(
        ctx: &crate::context::Context,
        scope: &Scope,
        kind: NoteKind,
        text: &str,
    ) -> anyhow::Result<i64> {
        Ok(ctx
            .store
            .remember(&NewNote {
                scope,
                kind,
                source: NoteSource::Declared,
                text,
                actor: Some("me"),
                session_id: None,
                replaces: None,
                origin: None,
            })?
            .id)
    }

    #[test]
    fn a_decision_becomes_the_next_adr_file_with_its_dead_ends() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::create_dir_all(dir.path().join("docs/adr"))?;
        std::fs::write(dir.path().join("docs/adr/0003-older.md"), "# 3. Older")?;
        let ctx = crate::context::Context::in_memory(dir.path())?;
        let task = ctx.store.create_task("JDBC types", None)?;
        let scope = Scope::Task(task.id);
        let id = decide(
            &ctx,
            &scope,
            NoteKind::Decision,
            "Keep the JDBC abstraction",
        )?;
        decide(
            &ctx,
            &scope,
            NoteKind::DeadEnd,
            "sqlx offline mode breaks CI",
        )?;
        let preview = plan(&ctx, id)?;
        match preview.plan.changes.as_slice() {
            [Change::File { path, content }] => {
                assert_eq!(path, "docs/adr/0004-keep-the-jdbc-abstraction.md");
                assert!(
                    content.contains(&format!("## Context\n\nT-{} JDBC types", task.id)),
                    "{content}"
                );
                assert!(
                    content.contains("- sqlx offline mode breaks CI (you)"),
                    "{content}"
                );
            }
            other => anyhow::bail!("expected a file, got {other:?}"),
        }
        assert!(
            !dir.path()
                .join("docs/adr/0004-keep-the-jdbc-abstraction.md")
                .exists(),
            "shown, not written"
        );
        Ok(())
    }

    #[test]
    fn in_a_backlog_project_it_becomes_a_backlog_decision() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::create_dir_all(dir.path().join("backlog/tasks"))?;
        std::fs::write(
            dir.path().join("backlog/config.yml"),
            "project_name: \"T\"\n",
        )?;
        let ctx = crate::context::Context::in_memory(dir.path())?;
        let id = decide(
            &ctx,
            &Scope::Project,
            NoteKind::Decision,
            "SQLite is the source of truth",
        )?;
        let preview = plan(&ctx, id)?;
        assert!(
            matches!(preview.plan.changes.as_slice(), [Change::BacklogDecision { title, alternatives, .. }]
                if title == "SQLite is the source of truth" && alternatives == "None recorded."),
            "{preview:?}"
        );
        Ok(())
    }

    #[test]
    fn only_a_confirmed_decision_is_exported_and_only_once() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let ctx = crate::context::Context::in_memory(dir.path())?;
        let proposed = ctx.store.remember(&NewNote {
            scope: &Scope::Project,
            kind: NoteKind::Decision,
            source: NoteSource::Declared,
            text: "Agents decide alone",
            actor: Some("claude"),
            session_id: None,
            replaces: None,
            origin: None,
        })?;
        let refused = plan(&ctx, proposed.id)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(
            refused.contains("only proposed: confirm it first"),
            "{refused}"
        );

        let id = decide(
            &ctx,
            &Scope::Project,
            NoteKind::Decision,
            "SQLite is the source of truth",
        )?;
        let first = plan(&ctx, id)?;
        let [Change::File { path, content }] = first.plan.changes.as_slice() else {
            return Err(anyhow::anyhow!("expected a file"));
        };
        std::fs::create_dir_all(dir.path().join("docs/adr"))?;
        std::fs::write(dir.path().join(path), content)?;
        let again = plan(&ctx, id)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(
            again.contains(&format!("already exported as {path}")),
            "{again}"
        );
        Ok(())
    }
}
