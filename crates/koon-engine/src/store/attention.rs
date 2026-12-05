//! Why an agent session waits for the person (Attention Queue), as Claude Code reports it
//! through its `Notification` hook. Cleared as soon as the agent works again.

use anyhow::Result;
use rusqlite::params;

use super::Store;

/// What the agent waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// A tool needs the person's permission.
    Permission,
    /// The agent asked a question (a form or dialog to answer).
    Question,
    /// The agent finished its turn and has been idle, waiting for the next prompt.
    Idle,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Question => "question",
            Self::Idle => "idle",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "permission" => Some(Self::Permission),
            "question" => Some(Self::Question),
            "idle" => Some(Self::Idle),
            _ => None,
        }
    }

    /// What the queue says: "Permission requested", "Question awaiting answer"…
    pub fn label(self) -> &'static str {
        match self {
            Self::Permission => "Permission requested",
            Self::Question => "Question awaiting answer",
            Self::Idle => "Waiting for your next prompt",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attention {
    pub session_id: i64,
    pub reason: Reason,
    /// The agent's own words, when it gave some (kept local).
    pub message: Option<String>,
    pub at: i64,
}

impl Store {
    pub fn set_attention(
        &self,
        session_id: i64,
        reason: Reason,
        message: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO attention (session_id, reason, message, at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(session_id) DO UPDATE SET reason = excluded.reason,
                message = excluded.message, at = excluded.at",
            params![session_id, reason.as_str(), message, crate::time::now()],
        )?;
        Ok(())
    }

    pub fn clear_attention(&self, session_id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM attention WHERE session_id = ?1", [session_id])?;
        Ok(())
    }

    /// Every session waiting for the person, oldest first (the queue's order).
    pub fn attentions(&self) -> Result<Vec<Attention>> {
        let mut stmt = self.conn.prepare(
            "SELECT session_id, reason, message, at FROM attention ORDER BY at, session_id",
        )?;
        let rows = stmt.query_map([], |row| {
            let reason: String = row.get(1)?;
            Ok((row.get(0)?, reason, row.get(2)?, row.get(3)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (session_id, reason, message, at): (i64, String, Option<String>, i64) = row?;
            if let Some(reason) = Reason::parse(&reason) {
                out.push(Attention {
                    session_id,
                    reason,
                    message,
                    at,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::Reason;
    use crate::store::{NewSession, Store};

    #[test]
    fn a_session_waits_for_one_reason_until_cleared() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let new = NewSession {
            agent: "claude",
            title: "t",
            task_id: None,
            pid: None,
            native_ref: Some("abc"),
        };
        let id = store.create_session(&new)?.id;
        store.set_attention(
            id,
            Reason::Permission,
            Some("Claude needs your permission to use Bash"),
        )?;
        store.set_attention(id, Reason::Question, None)?;
        let all = store.attentions()?;
        assert_eq!(all.len(), 1, "one reason per session, the latest");
        assert_eq!(all[0].reason, Reason::Question);
        store.clear_attention(id)?;
        assert!(store.attentions()?.is_empty());
        Ok(())
    }
}

/// A waiting session, with the agent's own id so it can be matched across projects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub agent: String,
    pub native_ref: String,
    pub reason: Reason,
    pub message: Option<String>,
    pub at: i64,
}

impl Store {
    /// Waiting sessions whose agent id is known (the ones other projects can match).
    pub fn waiting(&self) -> Result<Vec<Waiting>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.agent, s.native_ref, a.reason, a.message, a.at
             FROM attention a JOIN sessions s ON s.id = a.session_id
             WHERE s.native_ref IS NOT NULL ORDER BY a.at",
        )?;
        let rows = stmt.query_map([], |row| {
            let reason: String = row.get(2)?;
            Ok((row.get(0)?, row.get(1)?, reason, row.get(3)?, row.get(4)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (agent, native_ref, reason, message, at): (
                String,
                String,
                String,
                Option<String>,
                i64,
            ) = row?;
            if let Some(reason) = Reason::parse(&reason) {
                out.push(Waiting {
                    agent,
                    native_ref,
                    reason,
                    message,
                    at,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod waiting_tests {
    use super::Reason;
    use crate::store::{NewSession, Store};

    #[test]
    fn waiting_sessions_carry_their_agent_id() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let with_id = store
            .create_session(&NewSession {
                agent: "claude",
                title: "a",
                task_id: None,
                pid: None,
                native_ref: Some("n-1"),
            })?
            .id;
        let without = store
            .create_session(&NewSession {
                agent: "codex",
                title: "b",
                task_id: None,
                pid: None,
                native_ref: None,
            })?
            .id;
        store.set_attention(with_id, Reason::Idle, None)?;
        store.set_attention(without, Reason::Question, None)?;
        let waiting = store.waiting()?;
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            (waiting[0].native_ref.as_str(), waiting[0].reason),
            ("n-1", Reason::Idle)
        );
        Ok(())
    }
}
