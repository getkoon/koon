//! Local state: one SQLite file per workspace, plus a small registry of recent workspaces.
//!
//! A database that cannot be read is moved aside (never deleted) and replaced by a fresh
//! one, so the app always opens; the caller shows the returned notice.

mod attention;
mod blockers;
mod bookmarks;
mod checkpoints;
mod criteria;
mod evidence;
mod external;
#[cfg(test)]
mod graph_tests;
mod links;
mod marks;
mod memory;
mod model;
pub mod pulls;
mod registry;
mod schema;
mod sessions;
mod tasks;
mod writes;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::Connection;

pub use attention::{Attention, Reason, Waiting};
pub use blockers::Blocker;
pub use bookmarks::Bookmark;
pub use checkpoints::{Checkpoint, NewCheckpoint};
pub use criteria::CriterionMark;
pub use evidence::{Evidence, NewEvidence};
pub use external::FetchedIssue;
pub use links::{Confidence, Entity, EntityKind, Link, NewLink, Relation};
pub use marks::SessionMark;
pub use memory::{NewNote, Note, NoteKind, NoteSource, Origin, Scope};
pub use model::{
    ExternalRef, PlanStep, Session, SessionState, StatusCategory, SyncState, Task, TaskStatus,
};
pub use registry::{Registry, WorkspaceEntry};
pub use sessions::NewSession;
pub use writes::Written;

/// Handle to one workspace's database.
#[derive(Debug)]
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (or creates) the database at `path`. When the file is unreadable it is
    /// renamed to `<file>.corrupt-<unix time>` and a fresh database is created; the
    /// returned message says so.
    pub fn open(path: &Path) -> Result<(Self, Option<String>)> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        match open_checked(path) {
            Ok(conn) => Ok((Self { conn }, None)),
            Err(_) if path.exists() => {
                let backup = backup_path(path);
                std::fs::rename(path, &backup)
                    .with_context(|| format!("cannot move aside {}", path.display()))?;
                let conn = open_checked(path)?;
                let notice = format!(
                    "Local state was unreadable — a backup was kept at {} · nothing to do, koon started afresh",
                    backup.display()
                );
                Ok((Self { conn }, Some(notice)))
            }
            Err(err) => Err(err),
        }
    }

    /// In-memory database, for tests and previews.
    /// Reads another workspace's database without changing it: no migration, no
    /// repair, never moved aside. Fails when it cannot be read as is.
    pub fn open_read_only(path: &Path) -> Result<Self> {
        let conn = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Ok(Self { conn })
    }

    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        schema::migrate(&conn)?;
        Ok(Self { conn })
    }
}

fn open_checked(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    let check: String = conn.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    anyhow::ensure!(check == "ok", "integrity check failed: {check}");
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    schema::migrate(&conn)?;
    Ok(conn)
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".corrupt-{}", crate::time::now()));
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::Store;

    #[test]
    fn unreadable_database_is_kept_aside_and_replaced() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("ws.sqlite");
        std::fs::write(&path, b"this is not a database, just garbage bytes")?;

        let (store, notice) = Store::open(&path)?;

        assert!(notice.is_some_and(|n| n.contains("backup")));
        assert!(store.list_tasks()?.is_empty());
        let kept = std::fs::read_dir(dir.path())?
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().contains(".corrupt-"));
        assert!(kept, "the unreadable file must be kept, not deleted");
        Ok(())
    }

    #[test]
    fn two_workspaces_never_see_each_other() -> anyhow::Result<()> {
        let data = tempfile::tempdir()?;
        let path_a = crate::paths::workspace_db(data.path(), std::path::Path::new("/code/a"));
        let path_b = crate::paths::workspace_db(data.path(), std::path::Path::new("/code/b"));
        let (a, _) = Store::open(&path_a)?;
        let (b, _) = Store::open(&path_b)?;
        a.create_task("Only in A", None)?;
        a.create_session(&crate::store::NewSession {
            agent: "claude",
            title: "A",
            task_id: None,
            pid: None,
            native_ref: None,
        })?;
        assert_eq!(a.list_tasks()?.len(), 1);
        assert!(b.list_tasks()?.is_empty() && b.list_sessions(true)?.is_empty());
        Ok(())
    }

    #[test]
    fn reopening_keeps_data() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("ws.sqlite");
        {
            let (store, _) = Store::open(&path)?;
            store.create_task("Write docs", None)?;
        }
        let (store, notice) = Store::open(&path)?;
        assert!(notice.is_none());
        assert_eq!(store.list_tasks()?.len(), 1);
        Ok(())
    }
}
