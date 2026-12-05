//! The local record of every remote write and what came of it.

use anyhow::Result;
use rusqlite::params;

use super::Store;

/// One remote write as recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub at: i64,
    pub target: String,
    pub detail: String,
    /// `confirmed`, `failed` or `unknown`.
    pub outcome: String,
    pub message: Option<String>,
}

impl Store {
    /// Records one remote write: what it targeted, what it did, and how it ended.
    pub fn record_write(
        &self,
        target: &str,
        detail: &str,
        outcome: &str,
        message: Option<&str>,
        at: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO remote_writes (at, target, detail, outcome, message) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![at, target, detail, outcome, message],
        )?;
        Ok(())
    }

    /// Every remote write, newest first.
    pub fn writes(&self) -> Result<Vec<Written>> {
        let mut stmt = self.conn.prepare(
            "SELECT at, target, detail, outcome, message FROM remote_writes ORDER BY at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Written {
                at: row.get(0)?,
                target: row.get(1)?,
                detail: row.get(2)?,
                outcome: row.get(3)?,
                message: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
