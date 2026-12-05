//! P1 work memory: what was decided, what failed, what is next — attached to a task or,
//! without a task, to the branch. A replaced note is dated, never erased; a note can be
//! forgotten on purpose (memory must be erasable).

use anyhow::{Context as _, Result};
use rusqlite::{Row, params};
use serde::Serialize;

use super::Store;
use super::{Entity, EntityKind, NewLink, Relation};
use crate::time;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    Decision,
    DeadEnd,
    Finding,
    Next,
    Note,
}

impl NoteKind {
    pub const ALL: [Self; 5] = [
        Self::Decision,
        Self::DeadEnd,
        Self::Finding,
        Self::Next,
        Self::Note,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Decision => "decision",
            Self::DeadEnd => "dead_end",
            Self::Finding => "finding",
            Self::Next => "next",
            Self::Note => "note",
        }
    }

    /// Accepts `decision`, `dead-end`, `dead_end`, `x`, `d`… (forgiving).
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().replace('-', "_").as_str() {
            "decision" | "decided" | "d" => Some(Self::Decision),
            "dead_end" | "deadend" | "failed" | "x" => Some(Self::DeadEnd),
            "finding" | "found" | "f" => Some(Self::Finding),
            "next" | "n" => Some(Self::Next),
            "note" | "" => Some(Self::Note),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteSource {
    /// Seen by a hook (tests ran, a commit was made).
    Observed,
    /// Said by the person or the agent.
    Declared,
    /// Backed by evidence.
    Verified,
}

impl NoteSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observed => "observed",
            Self::Declared => "declared",
            Self::Verified => "verified",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "observed" => Some(Self::Observed),
            "declared" => Some(Self::Declared),
            "verified" => Some(Self::Verified),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Note {
    pub id: i64,
    pub task_id: Option<i64>,
    pub branch: Option<String>,
    pub session_id: Option<i64>,
    pub kind: NoteKind,
    pub source: NoteSource,
    pub text: String,
    pub actor: Option<String>,
    pub at: i64,
    pub supersedes: Option<i64>,
    /// Set when a newer note replaced this one.
    pub superseded_at: Option<i64>,
    /// When it last went into a resume card (a recall reinforces it).
    pub recalled_at: Option<i64>,
    /// Chosen by the person for the next agent's card (project notes).
    pub in_card: bool,
    /// The message it was captured from, when it was (Source Attribution).
    pub origin: Option<Origin>,
}

/// Where a note was captured: an agent's message in a conversation.
impl Note {
    /// Whether the note comes from a private session: captured from its messages, or
    /// taken in the koon session that ran it (`private_runs`: those sessions' ids).
    pub fn from_private(
        &self,
        private: &std::collections::HashSet<String>,
        private_runs: &std::collections::HashSet<i64>,
    ) -> bool {
        self.origin
            .as_ref()
            .is_some_and(|o| private.contains(&o.session))
            || self.session_id.is_some_and(|id| private_runs.contains(&id))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Origin {
    /// `claude:<its session id>`.
    pub session: String,
    /// The conversation file, to open the message in context.
    pub file: String,
    /// The message, or its start.
    pub excerpt: String,
}

/// Where a note belongs: a task, or (without task) a branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Task(i64),
    Branch(String),
    /// Knowledge of the whole project (no task, no branch).
    Project,
}

/// A new note.
#[derive(Clone, Debug)]
pub struct NewNote<'a> {
    pub scope: &'a Scope,
    pub kind: NoteKind,
    pub source: NoteSource,
    pub text: &'a str,
    pub actor: Option<&'a str>,
    pub session_id: Option<i64>,
    /// The note this one replaces (kept, dated).
    pub replaces: Option<i64>,
    /// The message it was captured from, when it was.
    pub origin: Option<&'a Origin>,
}

const NOTE_COLUMNS: &str = "id, task_id, branch, session_id, kind, source, text, actor, at, \
     supersedes, superseded_at, recalled_at, in_card, origin_session, origin_file, origin_excerpt";

fn note_from_row(row: &Row<'_>) -> rusqlite::Result<Note> {
    let kind: String = row.get(4)?;
    let source: String = row.get(5)?;
    Ok(Note {
        id: row.get(0)?,
        task_id: row.get(1)?,
        branch: row.get(2)?,
        session_id: row.get(3)?,
        kind: NoteKind::parse(&kind).unwrap_or(NoteKind::Note),
        source: NoteSource::parse(&source).unwrap_or(NoteSource::Declared),
        text: row.get(6)?,
        actor: row.get(7)?,
        at: row.get(8)?,
        supersedes: row.get(9)?,
        superseded_at: row.get(10)?,
        recalled_at: row.get(11)?,
        in_card: row.get::<_, i64>(12)? != 0,
        origin: match (
            row.get::<_, Option<String>>(13)?,
            row.get::<_, Option<String>>(14)?,
        ) {
            (Some(session), Some(file)) => Some(Origin {
                session,
                file,
                excerpt: row.get::<_, Option<String>>(15)?.unwrap_or_default(),
            }),
            _ => None,
        },
    })
}

pub(super) fn scope_sql(scope: &Scope) -> (&'static str, String) {
    match scope {
        Scope::Task(id) => ("task_id = ?1", id.to_string()),
        Scope::Branch(branch) => ("task_id IS NULL AND branch = ?1", branch.clone()),
        // No value to bind: `?1` is the empty string, compared to itself.
        Scope::Project => (
            "task_id IS NULL AND branch IS NULL AND ?1 = ''",
            String::new(),
        ),
    }
}

impl Store {
    pub fn remember(&self, note: &NewNote<'_>) -> Result<Note> {
        let text = note.text.trim();
        anyhow::ensure!(!text.is_empty(), "a note needs some text");
        let (task_id, branch) = match note.scope {
            Scope::Task(id) => (Some(*id), None),
            Scope::Branch(b) => (None, Some(b.as_str())),
            Scope::Project => (None, None),
        };
        let now = time::now();
        let origin = note.origin;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO notes (task_id, branch, session_id, kind, source, text, actor, at, supersedes,
                                origin_session, origin_file, origin_excerpt)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                task_id,
                branch,
                note.session_id,
                note.kind.as_str(),
                note.source.as_str(),
                text,
                note.actor,
                now,
                note.replaces,
                origin.map(|o| o.session.as_str()),
                origin.map(|o| o.file.as_str()),
                origin.map(|o| o.excerpt.as_str()),
            ],
        )?;
        let id = tx.last_insert_rowid();
        if let Some(old) = note.replaces {
            let changed = tx.execute(
                "UPDATE notes SET superseded_at = ?2 WHERE id = ?1 AND superseded_at IS NULL",
                params![old, now],
            )?;
            anyhow::ensure!(
                changed == 1,
                "note {old} does not exist or was already replaced"
            );
        }
        let entity = Entity::new(EntityKind::Note, id);
        if let Some(task) = task_id {
            let to = Entity::new(EntityKind::Task, task);
            self.link(&NewLink::observed(
                entity.clone(),
                Relation::About,
                to,
                "note on the task",
                now,
            ))?;
        }
        if let Some(session) = note.session_id {
            let to = Entity::new(EntityKind::Session, session);
            let why = "note taken in the session";
            self.link(&NewLink::observed(
                entity,
                Relation::DecidedIn,
                to,
                why,
                now,
            ))?;
        }
        tx.commit()?;
        self.note(id)?.context("the new note was not found")
    }

    pub fn note(&self, id: i64) -> Result<Option<Note>> {
        let sql = format!("SELECT {NOTE_COLUMNS} FROM notes WHERE id = ?1");
        Ok(rusqlite::OptionalExtension::optional(self.conn.query_row(
            &sql,
            [id],
            note_from_row,
        ))?)
    }

    /// Notes of a scope, newest first, replaced ones included (they carry `superseded_at`).
    pub fn notes(&self, scope: &Scope) -> Result<Vec<Note>> {
        let (filter, value) = scope_sql(scope);
        let sql =
            format!("SELECT {NOTE_COLUMNS} FROM notes WHERE {filter} ORDER BY at DESC, id DESC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([value], note_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every note with a task, for the screens (one query).
    pub fn all_task_notes(&self) -> Result<Vec<Note>> {
        let sql = format!(
            "SELECT {NOTE_COLUMNS} FROM notes WHERE task_id IS NOT NULL ORDER BY at DESC, id DESC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], note_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Forgets a note for good (memory must be erasable). Notes it replaced come back.
    pub fn forget(&self, id: i64) -> Result<()> {
        let note = self
            .note(id)?
            .with_context(|| format!("note {id} does not exist"))?;
        let tx = self.conn.unchecked_transaction()?;
        if let Some(old) = note.supersedes {
            tx.execute("UPDATE notes SET superseded_at = NULL WHERE id = ?1", [old])?;
        }
        tx.execute(
            "UPDATE notes SET supersedes = NULL WHERE supersedes = ?1",
            [id],
        )?;
        tx.execute("DELETE FROM notes WHERE id = ?1", [id])?;
        self.erase_links(&Entity::new(EntityKind::Note, id))?;
        tx.commit()?;
        Ok(())
    }

    /// The person confirms a note an agent proposed: it is verified from now on.
    pub fn confirm_note(&self, id: i64) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE notes SET source = 'verified', actor = COALESCE(actor, 'me') WHERE id = ?1",
            [id],
        )?;
        anyhow::ensure!(changed == 1, "note {id} does not exist");
        Ok(())
    }

    /// Chooses a note for the next agent's card, or takes it out.
    pub fn set_in_card(&self, id: i64, in_card: bool) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE notes SET in_card = ?2 WHERE id = ?1",
            params![id, in_card],
        )?;
        anyhow::ensure!(changed == 1, "note {id} does not exist");
        Ok(())
    }

    /// These notes went into a card at `at`: recalled, they stay awake.
    pub fn mark_recalled(&self, ids: &[i64], at: i64) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for id in ids {
            tx.execute(
                "UPDATE notes SET recalled_at = ?2 WHERE id = ?1",
                params![id, at],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Moves branch notes to a task, when a session without task is attached later.
    pub fn adopt_branch_notes(&self, branch: &str, task_id: i64) -> Result<usize> {
        let moving = self.notes(&Scope::Branch(branch.to_string()))?;
        let moved = self.conn.execute(
            "UPDATE notes SET task_id = ?2 WHERE task_id IS NULL AND branch = ?1",
            params![branch, task_id],
        )?;
        let (task, now) = (Entity::new(EntityKind::Task, task_id), time::now());
        for note in moving {
            let from = Entity::new(EntityKind::Note, note.id);
            let why = format!("taken on {branch}, adopted by the task");
            self.link(&NewLink::observed(
                from,
                Relation::About,
                task.clone(),
                &why,
                now,
            ))?;
        }
        Ok(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::{NewNote, NoteKind, NoteSource, Scope};
    use crate::store::Store;

    fn note<'a>(
        scope: &'a Scope,
        kind: NoteKind,
        text: &'a str,
        replaces: Option<i64>,
    ) -> NewNote<'a> {
        NewNote {
            scope,
            kind,
            source: NoteSource::Declared,
            text,
            actor: Some("claude"),
            session_id: None,
            replaces,
            origin: None,
        }
    }

    #[test]
    fn a_replaced_decision_is_dated_not_erased() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let task = store.create_task("JDBC", None)?;
        let scope = Scope::Task(task.id);
        let old = store.remember(&note(
            &scope,
            NoteKind::Decision,
            "Use a generic TypeMap",
            None,
        ))?;
        let new = store.remember(&note(
            &scope,
            NoteKind::Decision,
            "Resolve NUMBER per vendor",
            Some(old.id),
        ))?;
        let notes = store.notes(&scope)?;
        assert_eq!(notes.len(), 2);
        assert!(
            notes
                .iter()
                .any(|n| n.id == old.id && n.superseded_at.is_some())
        );
        assert!(
            notes.iter().any(|n| n.id == new.id
                && n.superseded_at.is_none()
                && n.supersedes == Some(old.id))
        );
        store.forget(new.id)?;
        let back = store.notes(&scope)?;
        assert_eq!(back.len(), 1);
        assert!(
            back[0].superseded_at.is_none(),
            "forgetting the replacement brings the old one back"
        );
        Ok(())
    }

    #[test]
    fn branch_notes_are_adopted_by_a_task_later() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let branch = Scope::Branch("feat/x".into());
        store.remember(&note(
            &branch,
            NoteKind::DeadEnd,
            "sqlx offline breaks CI",
            None,
        ))?;
        let task = store.create_task("x", None)?;
        assert_eq!(store.adopt_branch_notes("feat/x", task.id)?, 1);
        assert_eq!(store.notes(&Scope::Task(task.id))?.len(), 1);
        assert!(store.notes(&branch)?.is_empty());
        Ok(())
    }

    #[test]
    fn kinds_are_parsed_forgivingly() {
        assert_eq!(NoteKind::parse("dead-end"), Some(NoteKind::DeadEnd));
        assert_eq!(NoteKind::parse("x"), Some(NoteKind::DeadEnd));
        assert_eq!(NoteKind::parse("Decision"), Some(NoteKind::Decision));
        assert_eq!(NoteKind::parse("??"), None);
    }
}

#[cfg(test)]
mod private_tests {
    use std::collections::HashSet;

    use super::{Note, NoteKind, NoteSource, Origin};

    #[test]
    fn a_note_is_private_when_captured_from_or_taken_in_a_private_session() {
        let note = |session_id, origin: Option<&str>| Note {
            id: 1,
            task_id: None,
            branch: None,
            session_id,
            kind: NoteKind::Decision,
            source: NoteSource::Declared,
            text: "x".into(),
            actor: None,
            at: 0,
            supersedes: None,
            superseded_at: None,
            recalled_at: None,
            in_card: false,
            origin: origin.map(|s| Origin {
                session: s.into(),
                file: String::new(),
                excerpt: String::new(),
            }),
        };
        let private: HashSet<String> = ["p1".to_string()].into();
        let runs: HashSet<i64> = [7].into();
        assert!(
            note(None, Some("p1")).from_private(&private, &runs),
            "captured from it"
        );
        assert!(
            note(Some(7), None).from_private(&private, &runs),
            "taken in its run"
        );
        assert!(!note(Some(8), Some("other")).from_private(&private, &runs));
    }
}
