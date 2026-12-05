//! Agent sessions. Only observed facts are stored: a session is `running` while its
//! process is alive, `exited` with its code once seen ending, `unknown` otherwise.

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, Row, params};

use super::{Confidence, Entity, EntityKind, NewLink, Relation};
use super::{Session, SessionState, Store};
use crate::time;

const SESSION_COLUMNS: &str = "id, task_id, agent, title, created_at, last_seen_at, pid, exit_code, state, native_ref, archived";

/// What is known when a session starts.
#[derive(Clone, Debug)]
pub struct NewSession<'a> {
    pub agent: &'a str,
    pub title: &'a str,
    pub task_id: Option<i64>,
    pub pid: Option<i64>,
    pub native_ref: Option<&'a str>,
}

fn session_from_row(row: &Row<'_>) -> rusqlite::Result<Session> {
    let state: String = row.get(8)?;
    Ok(Session {
        id: row.get(0)?,
        task_id: row.get(1)?,
        agent: row.get(2)?,
        title: row.get(3)?,
        created_at: row.get(4)?,
        last_seen_at: row.get(5)?,
        pid: row.get(6)?,
        exit_code: row.get(7)?,
        state: SessionState::parse(&state).unwrap_or(SessionState::Unknown),
        native_ref: row.get(9)?,
        archived: row.get::<_, i64>(10)? != 0,
    })
}

impl Store {
    pub fn create_session(&self, new: &NewSession<'_>) -> Result<Session> {
        let now = time::now();
        self.conn.execute(
            "INSERT INTO sessions (task_id, agent, title, created_at, last_seen_at, pid, state, native_ref)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, CASE WHEN ?5 IS NULL THEN 'unknown' ELSE 'running' END, ?6)",
            params![new.task_id, new.agent, new.title.trim(), now, new.pid, new.native_ref],
        )?;
        let id = self.conn.last_insert_rowid();
        if let Some(task) = new.task_id {
            let (session, task) = (
                Entity::new(EntityKind::Session, id),
                Entity::new(EntityKind::Task, task),
            );
            self.link(&NewLink::observed(
                session,
                Relation::WorkedOn,
                task,
                "started on the task",
                now,
            ))?;
        }
        self.get_session(id)?
            .context("the new session was not found")
    }

    pub fn get_session(&self, id: i64) -> Result<Option<Session>> {
        let sql = format!("SELECT {SESSION_COLUMNS} FROM sessions WHERE id = ?1");
        Ok(self
            .conn
            .query_row(&sql, [id], session_from_row)
            .optional()?)
    }

    /// Sessions, most recently seen first. Archived ones only when asked.
    pub fn list_sessions(&self, include_archived: bool) -> Result<Vec<Session>> {
        let sql = format!(
            "SELECT {SESSION_COLUMNS} FROM sessions
             WHERE archived = 0 OR ?1 ORDER BY last_seen_at DESC, id DESC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([include_archived], session_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The koon sessions that ran one of these (private) agent sessions.
    pub fn runs_of(
        &self,
        agent_ids: &std::collections::HashSet<String>,
    ) -> Result<std::collections::HashSet<i64>> {
        Ok(self
            .list_sessions(true)?
            .into_iter()
            .filter(|s| s.native_ref.as_ref().is_some_and(|r| agent_ids.contains(r)))
            .map(|s| s.id)
            .collect())
    }

    pub fn sessions_for_task(&self, task_id: i64) -> Result<Vec<Session>> {
        Ok(self
            .list_sessions(false)?
            .into_iter()
            .filter(|s| s.task_id == Some(task_id))
            .collect())
    }

    /// Records the observed end of a session.
    pub fn finish_session(
        &self,
        id: i64,
        exit_code: Option<i64>,
        native_ref: Option<&str>,
    ) -> Result<()> {
        let state = if exit_code.is_some() {
            SessionState::Exited
        } else {
            SessionState::Unknown
        };
        self.conn.execute(
            "UPDATE sessions SET state = ?2, exit_code = ?3, pid = NULL, last_seen_at = ?4,
                    native_ref = COALESCE(?5, native_ref)
             WHERE id = ?1",
            params![id, state.as_str(), exit_code, time::now(), native_ref],
        )?;
        Ok(())
    }

    /// The session whose agent id is `native_ref` (sessions started outside `koon`).
    pub fn session_by_native_ref(&self, native_ref: &str) -> Result<Option<Session>> {
        let sql = format!(
            "SELECT {SESSION_COLUMNS} FROM sessions WHERE native_ref = ?1 ORDER BY id DESC LIMIT 1"
        );
        Ok(self
            .conn
            .query_row(&sql, [native_ref], session_from_row)
            .optional()?)
    }

    /// Code state recorded when a session started, and whether it was already nudged.
    pub fn session_marks(&self, id: i64) -> Result<(Option<String>, bool)> {
        Ok(self.conn.query_row(
            "SELECT start_fingerprint, nudged FROM sessions WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0)),
        )?)
    }

    pub fn set_start_fingerprint(&self, id: i64, fingerprint: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET start_fingerprint = ?2 WHERE id = ?1",
            params![id, fingerprint],
        )?;
        Ok(())
    }

    pub fn mark_nudged(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET nudged = 1, last_seen_at = ?2 WHERE id = ?1",
            params![id, time::now()],
        )?;
        Ok(())
    }

    /// Sessions seen through hooks have no process of ours: their state stays `unknown`.
    pub fn touch_session(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET last_seen_at = ?2 WHERE id = ?1",
            params![id, time::now()],
        )?;
        Ok(())
    }

    /// A resumed session is running again with a new process.
    pub fn resume_session(&self, id: i64, pid: Option<i64>) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET state = 'running', pid = ?2, exit_code = NULL, last_seen_at = ?3, archived = 0
             WHERE id = ?1",
            params![id, pid, time::now()],
        )?;
        Ok(())
    }

    /// Any session still marked running whose process is not alive becomes `unknown`.
    /// `is_alive` is injected so tests do not depend on real processes.
    pub fn reconcile_running(&self, is_alive: impl Fn(i64) -> bool) -> Result<usize> {
        let stale: Vec<i64> = self
            .list_sessions(true)?
            .into_iter()
            .filter(|s| s.state == SessionState::Running && !s.pid.is_some_and(&is_alive))
            .map(|s| s.id)
            .collect();
        for id in &stale {
            self.conn.execute(
                "UPDATE sessions SET state = 'unknown', pid = NULL WHERE id = ?1",
                [id],
            )?;
        }
        Ok(stale.len())
    }

    pub fn attach_session(&self, session_id: i64, task_id: Option<i64>) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE sessions SET task_id = ?2 WHERE id = ?1",
            params![session_id, task_id],
        )?;
        anyhow::ensure!(changed == 1, "session S-{session_id} does not exist");
        let session = Entity::new(EntityKind::Session, session_id);
        match task_id {
            Some(task) => {
                // Attached by someone (a person, an agent through the plugin): declared.
                self.relink(&NewLink {
                    from: session,
                    relation: Relation::WorkedOn,
                    to: Entity::new(EntityKind::Task, task),
                    confidence: Confidence::Declared,
                    source: "attach".to_string(),
                    reason: Some("attached to the task".to_string()),
                    at: time::now(),
                })?;
            }
            None => self.unlink(&session, Relation::WorkedOn, time::now())?,
        }
        Ok(())
    }

    pub fn rename_session(&self, session_id: i64, title: &str) -> Result<()> {
        let title = title.trim();
        anyhow::ensure!(!title.is_empty(), "a session needs a title");
        self.conn.execute(
            "UPDATE sessions SET title = ?2 WHERE id = ?1",
            params![session_id, title],
        )?;
        Ok(())
    }

    pub fn unarchive_session(&self, session_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET archived = 0 WHERE id = ?1",
            [session_id],
        )?;
        Ok(())
    }

    pub fn archive_session(&self, session_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET archived = 1 WHERE id = ?1",
            [session_id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::store::{NewSession, SessionState, Store};

    fn new<'a>(pid: Option<i64>) -> NewSession<'a> {
        NewSession {
            agent: "claude",
            title: "Parser",
            task_id: None,
            pid,
            native_ref: Some("abc"),
        }
    }

    #[test]
    fn a_session_exists_without_task_and_can_be_attached_later() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let session = store.create_session(&new(Some(42)))?;
        assert_eq!(session.task_id, None);
        assert_eq!(session.state, SessionState::Running);

        let task = store.create_task("Parser", None)?;
        store.attach_session(session.id, Some(task.id))?;
        assert_eq!(store.sessions_for_task(task.id)?.len(), 1);
        Ok(())
    }

    #[test]
    fn exit_is_recorded_with_its_code() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let session = store.create_session(&new(Some(42)))?;
        store.finish_session(session.id, Some(1), None)?;
        let ended = store.get_session(session.id)?;
        assert!(ended.is_some_and(|s| s.state == SessionState::Exited
            && s.exit_code == Some(1)
            && s.pid.is_none()));
        Ok(())
    }

    #[test]
    fn running_without_live_pid_becomes_unknown() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let alive = store.create_session(&new(Some(1)))?;
        let dead = store.create_session(&new(Some(2)))?;
        let changed = store.reconcile_running(|pid| pid == 1)?;
        assert_eq!(changed, 1);
        assert!(
            store
                .get_session(alive.id)?
                .is_some_and(|s| s.state == SessionState::Running)
        );
        assert!(
            store
                .get_session(dead.id)?
                .is_some_and(|s| s.state == SessionState::Unknown)
        );
        Ok(())
    }

    #[test]
    fn archived_sessions_are_hidden_by_default() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let session = store.create_session(&new(None))?;
        store.archive_session(session.id)?;
        assert!(store.list_sessions(false)?.is_empty());
        assert_eq!(store.list_sessions(true)?.len(), 1);
        Ok(())
    }
}

#[cfg(test)]
mod unarchive_tests {
    use crate::store::{NewSession, Store};

    #[test]
    fn an_archived_session_can_come_back() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let id = store
            .create_session(&NewSession {
                agent: "claude",
                title: "t",
                task_id: None,
                pid: None,
                native_ref: None,
            })?
            .id;
        store.archive_session(id)?;
        assert!(store.list_sessions(false)?.is_empty());
        store.unarchive_session(id)?;
        assert_eq!(store.list_sessions(false)?.len(), 1);
        Ok(())
    }
}
