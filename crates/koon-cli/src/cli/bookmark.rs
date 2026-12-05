//! `koon bookmark list|promote`: Session Bookmarks from the command line. Promoting one
//! makes a note whose origin is the bookmarked message (session, file, excerpt).

use anyhow::{Context as _, Result};
use clap::Subcommand;

use koon::context::Context;
use koon::store::{Bookmark, NewNote, NoteKind, NoteSource, Origin, Scope};

#[derive(Debug, Subcommand)]
pub enum BookmarkCmd {
    /// Every bookmark, newest first.
    List,
    /// Turn a bookmark into a note of this project's memory.
    Promote {
        bookmark: i64,
        /// decision, dead-end, finding, next or note.
        #[arg(long, default_value = "note")]
        kind: String,
        /// The task it is about, like T-3 (default: the project).
        #[arg(long)]
        task: Option<String>,
    },
}

/// The bookmarked message as a note's origin: where to find it again.
pub fn origin(b: &Bookmark) -> Origin {
    Origin {
        session: b.session.clone(),
        file: b.file.clone(),
        excerpt: b.excerpt.clone(),
    }
}

pub fn run(ctx: &Context, cmd: BookmarkCmd) -> Result<()> {
    let bookmarks = ctx.registry.bookmarks()?;
    match cmd {
        BookmarkCmd::List => {
            for b in &bookmarks {
                println!(
                    "#{:<4} {} {}  {}",
                    b.id,
                    b.agent,
                    koon::fit::line(&b.session, 12),
                    koon::fit::line(&b.excerpt, 80)
                );
            }
        }
        BookmarkCmd::Promote {
            bookmark,
            kind,
            task,
        } => {
            let b = bookmarks
                .iter()
                .find(|b| b.id == bookmark)
                .with_context(|| format!("no bookmark #{bookmark}"))?;
            let kind = NoteKind::parse(&kind).with_context(|| format!("unknown kind '{kind}'"))?;
            let scope = match task {
                Some(t) => Scope::Task(ctx.resolve_task(&t)?),
                None => Scope::Project,
            };
            let origin = origin(b);
            let note = ctx.store.remember(&NewNote {
                scope: &scope,
                kind,
                source: NoteSource::Observed,
                text: &b.excerpt,
                actor: Some(&b.agent),
                session_id: None,
                replaces: None,
                origin: Some(&origin),
            })?;
            println!(
                "Note #{} ({}) from bookmark #{}, source: {} in {}",
                note.id,
                kind.as_str(),
                b.id,
                b.session,
                b.file
            );
        }
    }
    Ok(())
}
