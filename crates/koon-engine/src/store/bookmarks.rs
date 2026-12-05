//! Session Bookmarks: an exchange that matters inside a long conversation, kept with its
//! session (registry: they survive re-indexing and restarts).

use anyhow::Result;
use rusqlite::{Connection, params};

use super::Registry;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub id: i64,
    pub agent: String,
    /// The agent's own session id.
    pub session: String,
    pub file: String,
    pub excerpt: String,
    pub at: i64,
}

pub(super) fn init(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bookmarks (
            id INTEGER PRIMARY KEY,
            agent TEXT NOT NULL,
            session TEXT NOT NULL,
            file TEXT NOT NULL,
            excerpt TEXT NOT NULL,
            at INTEGER NOT NULL,
            UNIQUE (session, excerpt)
        )",
    )?;
    Ok(())
}

impl Registry {
    /// Bookmarks an excerpt (once: the same one again changes nothing).
    pub fn add_bookmark(
        &self,
        agent: &str,
        session: &str,
        file: &str,
        excerpt: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO bookmarks (agent, session, file, excerpt, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![agent, session, file, excerpt, crate::time::now()],
        )?;
        Ok(())
    }

    pub fn remove_bookmark(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Newest first.
    pub fn bookmarks(&self) -> Result<Vec<Bookmark>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, agent, session, file, excerpt, at FROM bookmarks ORDER BY at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Bookmark {
                id: r.get(0)?,
                agent: r.get(1)?,
                session: r.get(2)?,
                file: r.get(3)?,
                excerpt: r.get(4)?,
                at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use crate::store::Registry;

    #[test]
    fn a_bookmark_is_kept_once_and_can_be_removed() -> anyhow::Result<()> {
        let registry = Registry::in_memory()?;
        registry.add_bookmark(
            "claude",
            "s-1",
            "/s.jsonl",
            "The pool closes idle connections",
        )?;
        registry.add_bookmark(
            "claude",
            "s-1",
            "/s.jsonl",
            "The pool closes idle connections",
        )?;
        let all = registry.bookmarks()?;
        assert_eq!(all.len(), 1);
        registry.remove_bookmark(all[0].id)?;
        assert!(registry.bookmarks()?.is_empty());
        Ok(())
    }
}
