//! What the person decided about an agent session, whatever project it belongs to:
//! pinned, hidden, renamed. Kept in the registry, never in the agent's own files.

use anyhow::Result;
use rusqlite::{Connection, params};

use super::Registry;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionMark {
    /// `claude`, `codex`…
    pub agent: String,
    /// The agent's own session id.
    pub id: String,
    pub pinned: bool,
    pub hidden: bool,
    /// Kept out of the search index, the memory and the previews (Private Session).
    pub private: bool,
    /// A name given by the person; replaces the detected title.
    pub title: Option<String>,
    /// The session this one was forked from.
    pub parent: Option<String>,
}

pub(super) fn init(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_marks (
            agent TEXT NOT NULL,
            id TEXT NOT NULL,
            pinned INTEGER NOT NULL DEFAULT 0,
            hidden INTEGER NOT NULL DEFAULT 0,
            title TEXT,
            PRIMARY KEY (agent, id)
        )",
    )?;
    let has_private = conn
        .prepare("SELECT 1 FROM pragma_table_info('session_marks') WHERE name = 'private'")?
        .exists([])?;
    if !has_private {
        conn.execute_batch(
            "ALTER TABLE session_marks ADD COLUMN private INTEGER NOT NULL DEFAULT 0",
        )?;
    }
    let has_parent = conn
        .prepare("SELECT 1 FROM pragma_table_info('session_marks') WHERE name = 'parent'")?
        .exists([])?;
    if !has_parent {
        conn.execute_batch("ALTER TABLE session_marks ADD COLUMN parent TEXT")?;
    }
    Ok(())
}

impl Registry {
    /// The agent session ids marked private (Private Session), whatever the agent.
    pub fn private_sessions(&self) -> Result<std::collections::HashSet<String>> {
        Ok(self
            .marks()?
            .into_iter()
            .filter(|m| m.private)
            .map(|m| m.id)
            .collect())
    }

    pub fn marks(&self) -> Result<Vec<SessionMark>> {
        let mut stmt = self.conn.prepare(
            "SELECT agent, id, pinned, hidden, title, private, parent FROM session_marks",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(SessionMark {
                agent: row.get(0)?,
                id: row.get(1)?,
                pinned: row.get(2)?,
                hidden: row.get(3)?,
                title: row.get(4)?,
                private: row.get(5)?,
                parent: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves the mark; a mark with nothing set is removed.
    pub fn set_mark(&self, mark: &SessionMark) -> Result<()> {
        let empty = !mark.pinned && !mark.hidden && !mark.private;
        if empty && mark.title.is_none() && mark.parent.is_none() {
            self.conn.execute(
                "DELETE FROM session_marks WHERE agent = ?1 AND id = ?2",
                params![mark.agent, mark.id],
            )?;
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO session_marks (agent, id, pinned, hidden, title, private, parent)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(agent, id) DO UPDATE SET pinned = excluded.pinned,
                hidden = excluded.hidden, title = excluded.title, private = excluded.private,
                parent = excluded.parent",
            params![
                mark.agent,
                mark.id,
                mark.pinned,
                mark.hidden,
                mark.title,
                mark.private,
                mark.parent
            ],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::SessionMark;
    use crate::store::Registry;

    #[test]
    fn marks_are_saved_updated_and_removed_when_empty() -> anyhow::Result<()> {
        let registry = Registry::in_memory()?;
        let mark = SessionMark {
            agent: "claude".into(),
            id: "abc".into(),
            pinned: true,
            ..SessionMark::default()
        };
        registry.set_mark(&mark)?;
        registry.set_mark(&SessionMark {
            title: Some("Login fix".into()),
            ..mark.clone()
        })?;
        assert_eq!(registry.marks()?.len(), 1);
        assert_eq!(registry.marks()?[0].title.as_deref(), Some("Login fix"));
        registry.set_mark(&SessionMark {
            private: true,
            ..mark.clone()
        })?;
        assert!(registry.marks()?[0].private, "private is kept");
        registry.set_mark(&SessionMark {
            pinned: false,
            ..SessionMark::default()
        })?;
        registry.set_mark(&SessionMark {
            agent: "claude".into(),
            id: "abc".into(),
            ..SessionMark::default()
        })?;
        assert!(registry.marks()?.is_empty());
        Ok(())
    }
}
