//! Automatic Checkpoints: at the end of each agent turn, what the turn left — the commit,
//! the working changes, the files the agent wrote, its commands and errors. Observed
//! facts only (Git, the agent's transcript); nothing is summarised.

use anyhow::Result;
use rusqlite::{Row, params};
use serde::Serialize;

use super::Store;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Checkpoint {
    pub id: i64,
    pub session_id: i64,
    pub task_id: Option<i64>,
    pub at: i64,
    /// The commit checked out.
    pub head: Option<String>,
    /// `git diff --shortstat` of the working tree.
    pub changes: Option<String>,
    /// Files written during the turn, from the transcript.
    pub files: Vec<String>,
    pub commands: i64,
    pub errors: i64,
}

pub struct NewCheckpoint<'a> {
    pub session_id: i64,
    pub task_id: Option<i64>,
    pub at: i64,
    pub head: Option<&'a str>,
    pub changes: Option<&'a str>,
    pub files: &'a [String],
    pub commands: i64,
    pub errors: i64,
}

const COLUMNS: &str = "id, session_id, task_id, at, head, changes, files, commands, errors";

fn from_row(row: &Row<'_>) -> rusqlite::Result<Checkpoint> {
    let files: String = row.get(6)?;
    Ok(Checkpoint {
        id: row.get(0)?,
        session_id: row.get(1)?,
        task_id: row.get(2)?,
        at: row.get(3)?,
        head: row.get(4)?,
        changes: row.get(5)?,
        files: serde_json::from_str(&files).unwrap_or_default(),
        commands: row.get(7)?,
        errors: row.get(8)?,
    })
}

impl Store {
    pub fn add_checkpoint(&self, new: &NewCheckpoint<'_>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO checkpoints (session_id, task_id, at, head, changes, files, commands, errors)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                new.session_id,
                new.task_id,
                new.at,
                new.head,
                new.changes,
                serde_json::to_string(new.files)?,
                new.commands,
                new.errors
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// A task's checkpoints, oldest first (its timeline).
    pub fn checkpoints_of_task(&self, task_id: i64) -> Result<Vec<Checkpoint>> {
        self.checkpoints_where("task_id = ?1 ORDER BY at, id", task_id)
    }

    /// Every checkpoint after `at`, oldest first.
    pub fn checkpoints_since(&self, at: i64) -> Result<Vec<Checkpoint>> {
        self.checkpoints_where("at > ?1 ORDER BY at, id", at)
    }

    /// The last checkpoint of a session, if any.
    pub fn last_checkpoint(&self, session_id: i64) -> Result<Option<Checkpoint>> {
        Ok(self
            .checkpoints_where(
                "session_id = ?1 ORDER BY at DESC, id DESC LIMIT 1",
                session_id,
            )?
            .pop())
    }

    fn checkpoints_where(&self, clause: &str, id: i64) -> Result<Vec<Checkpoint>> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT {COLUMNS} FROM checkpoints WHERE {clause}"))?;
        let rows = stmt.query_map([id], from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NewSession;

    #[test]
    fn checkpoints_make_a_timeline_and_the_last_one_is_found() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (store, _) = Store::open(&dir.path().join("w.db"))?;
        let task = store.create_task("Pool", None)?;
        let session = store.create_session(&NewSession {
            agent: "claude",
            title: "Pool",
            task_id: Some(task.id),
            pid: None,
            native_ref: Some("abc"),
        })?;
        for (at, file) in [(10, "a.rs"), (20, "b.rs")] {
            store.add_checkpoint(&NewCheckpoint {
                session_id: session.id,
                task_id: Some(task.id),
                at,
                head: Some("abc1234"),
                changes: Some("1 file changed"),
                files: &[file.to_string()],
                commands: 2,
                errors: 0,
            })?;
        }
        let timeline = store.checkpoints_of_task(task.id)?;
        assert_eq!(timeline.iter().map(|c| c.at).collect::<Vec<_>>(), [10, 20]);
        assert_eq!(
            store.last_checkpoint(session.id)?.map(|c| c.files),
            Some(vec!["b.rs".to_string()])
        );
        Ok(())
    }
}
