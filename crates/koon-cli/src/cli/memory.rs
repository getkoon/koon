//! `koon remember`, `koon resume`, `koon evidence`, `koon memory`.

use anyhow::{Context as _, Result};
use serde::Serialize;

use koon::context::Context;
use koon::store::{NewNote, NoteKind, NoteSource, Scope};
use koon::time;

/// What `--project` passes as the task: the project itself.
pub(super) const PROJECT: &str = "@project";

pub(super) fn scope(ctx: &Context, task: Option<&str>) -> Result<Scope> {
    match task {
        Some(PROJECT) => Ok(Scope::Project),
        Some(text) => {
            let id = ctx.resolve_task(text)?;
            ctx.store
                .get_task(id)?
                .with_context(|| format!("task T-{id} does not exist"))?;
            Ok(Scope::Task(id))
        }
        None => ctx.default_scope(),
    }
}

pub(super) fn scope_label(scope: &Scope) -> String {
    match scope {
        Scope::Task(id) => format!("T-{id}"),
        Scope::Branch(b) => format!("branch {b}"),
        Scope::Project => "the project".to_string(),
    }
}

pub fn remember(
    ctx: &Context,
    text: &str,
    kind: &str,
    task: Option<&str>,
    replaces: Option<i64>,
    actor: Option<&str>,
    source: &str,
) -> Result<()> {
    let kind = NoteKind::parse(kind).with_context(|| {
        format!("unknown kind '{kind}': use decision, dead-end, finding, next or note")
    })?;
    let source = NoteSource::parse(source).with_context(|| {
        format!("unknown source '{source}': use declared, observed or verified")
    })?;
    let scope = scope(ctx, task)?;
    let session_id = ctx
        .store
        .list_sessions(false)?
        .first()
        .filter(|s| s.state == koon::store::SessionState::Running)
        .map(|s| s.id);
    let note = ctx.store.remember(&NewNote {
        scope: &scope,
        kind,
        source,
        text,
        actor,
        session_id,
        replaces,
        origin: None,
    })?;
    println!(
        "Remembered #{} ({}) on {}.",
        note.id,
        kind.as_str(),
        scope_label(&scope)
    );
    Ok(())
}

#[derive(Serialize)]
struct CardJson {
    scope: String,
    tokens: usize,
    /// Lines left out to fit the budget.
    dropped: Vec<String>,
    card: String,
}

pub fn resume(ctx: &Context, task: Option<&str>, json: bool) -> Result<()> {
    let scope = scope(ctx, task)?;
    let card = ctx.fitted_card(&scope)?;
    if json {
        let out = CardJson {
            scope: scope_label(&scope),
            tokens: card.tokens,
            dropped: card.dropped,
            card: card.text,
        };
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        println!("{}", card.text);
        // The weight goes to stderr: what an agent reads on stdout stays the card.
        eprintln!("{}", weight(&card));
    }
    Ok(())
}

/// `~312 tokens of 400 · dropped to fit: …` (estimate method: docs/agent-data.md).
pub fn weight(card: &koon::memory::Card) -> String {
    let mut line = format!("~{} tokens of {}", card.tokens, koon::memory::TOKEN_BUDGET);
    if !card.dropped.is_empty() {
        let dropped: Vec<String> = card
            .dropped
            .iter()
            .map(|d| koon::fit::line(d.trim(), 60))
            .collect();
        line.push_str(&format!(" · dropped to fit: {}", dropped.join(" | ")));
    }
    line
}

pub fn evidence(ctx: &Context, label: &str, passed: bool, task: Option<&str>) -> Result<()> {
    let scope = scope(ctx, task)?;
    let (sha, fingerprint) = koon::git::code_state(&ctx.workspace.root)
        .context("evidence needs a Git repository with at least one commit")?;
    ctx.store.add_evidence(&koon::store::NewEvidence::declared(
        &scope,
        label,
        passed,
        Some((&sha, &fingerprint)),
    ))?;
    let mark = if passed { "passed" } else { "failed" };
    println!(
        "Evidence recorded on {}: {label} {mark} @ {}.",
        scope_label(&scope),
        sha.get(..7).unwrap_or(&sha)
    );
    Ok(())
}

pub fn list(ctx: &Context, task: Option<&str>, json: bool) -> Result<()> {
    let scope = scope(ctx, task)?;
    let notes = ctx.store.notes(&scope)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&notes)?);
        return Ok(());
    }
    if notes.is_empty() {
        println!(
            "Nothing remembered on {} yet. Try: koon remember \"…\" --kind decision",
            scope_label(&scope)
        );
    }
    let now = time::now();
    for n in &notes {
        let replaced = if n.superseded_at.is_some() {
            "  (replaced)"
        } else {
            ""
        };
        // Where the note came from, when it was captured or brought from elsewhere.
        let origin = n
            .origin
            .as_ref()
            .map_or_else(String::new, |o| format!("  (from {})", o.session));
        println!(
            "#{:<4} {:<9} {:<9} {:<10} {}{replaced}{origin}",
            n.id,
            n.kind.as_str(),
            n.source.as_str(),
            time::ago(n.at, now),
            n.text
        );
    }
    Ok(())
}
