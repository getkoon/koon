//! Registry of known workspaces, for "Switch workspace". It holds paths and dates only;
//! each workspace's tasks and sessions stay in that workspace's own database.

use std::path::{Path, PathBuf};

use anyhow::Result;
use rusqlite::{Connection, params};

use crate::time;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceEntry {
    pub path: PathBuf,
    pub name: String,
    pub last_opened_at: i64,
}

#[derive(Debug)]
pub struct Registry {
    pub(super) conn: Connection,
}

impl Registry {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS workspaces (
                path TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                last_opened_at INTEGER NOT NULL
            )",
        )?;
        let has_last_view = conn
            .prepare("SELECT 1 FROM pragma_table_info('workspaces') WHERE name = 'last_view'")?
            .exists([])?;
        if !has_last_view {
            conn.execute_batch("ALTER TABLE workspaces ADD COLUMN last_view TEXT")?;
        }
        super::marks::init(&conn)?;
        super::bookmarks::init(&conn)?;
        Ok(Self { conn })
    }

    pub fn touch(&self, path: &Path, name: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO workspaces (path, name, last_opened_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(path) DO UPDATE SET name = excluded.name, last_opened_at = excluded.last_opened_at",
            params![path.to_string_lossy(), name, time::now()],
        )?;
        Ok(())
    }

    pub fn recent(&self) -> Result<Vec<WorkspaceEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT path, name, last_opened_at FROM workspaces ORDER BY last_opened_at DESC, path",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(WorkspaceEntry {
                path: PathBuf::from(row.get::<_, String>(0)?),
                name: row.get(1)?,
                last_opened_at: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether this workspace was opened before.
    pub fn knows(&self, path: &Path) -> Result<bool> {
        Ok(self
            .conn
            .prepare("SELECT 1 FROM workspaces WHERE path = ?1")?
            .exists([path.to_string_lossy()])?)
    }

    /// The last main view shown in this workspace (`workspace`, `sessions`…).
    pub fn last_view(&self, path: &Path) -> Result<Option<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT last_view FROM workspaces WHERE path = ?1")?;
        let mut rows = stmt.query([path.to_string_lossy()])?;
        Ok(match rows.next()? {
            Some(row) => row.get(0)?,
            None => None,
        })
    }

    pub fn set_last_view(&self, path: &Path, view: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE workspaces SET last_view = ?2 WHERE path = ?1",
            params![path.to_string_lossy(), view],
        )?;
        Ok(())
    }

    pub fn forget(&self, path: &Path) -> Result<()> {
        self.conn.execute(
            "DELETE FROM workspaces WHERE path = ?1",
            [path.to_string_lossy()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Registry;

    #[test]
    fn workspaces_are_remembered_once_each() -> anyhow::Result<()> {
        let registry = Registry::in_memory()?;
        registry.touch(Path::new("/code/a"), "a")?;
        registry.touch(Path::new("/code/b"), "b")?;
        registry.touch(Path::new("/code/a"), "a")?;
        assert_eq!(registry.recent()?.len(), 2);
        registry.forget(Path::new("/code/b"))?;
        assert_eq!(registry.recent()?.len(), 1);
        assert!(registry.knows(Path::new("/code/a"))? && !registry.knows(Path::new("/code/b"))?);
        registry.set_last_view(Path::new("/code/a"), "tasks")?;
        assert_eq!(
            registry.last_view(Path::new("/code/a"))?.as_deref(),
            Some("tasks")
        );
        Ok(())
    }
}
