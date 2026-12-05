//! Evidence: a check that ran (or was said to run) on an exact state of the code — its
//! commit and the fingerprint of the uncommitted changes — so koon can tell fresh from
//! stale, and what koon saw from what an agent said.

use anyhow::{Context as _, Result};
use rusqlite::params;
use serde::Serialize;

use super::memory::scope_sql;
use super::{Confidence, Entity, EntityKind, NewLink, NoteSource, Relation, Scope, Store};
use crate::time;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Evidence {
    pub id: i64,
    pub task_id: Option<i64>,
    pub branch: Option<String>,
    pub label: String,
    pub passed: bool,
    pub commit_sha: Option<String>,
    pub fingerprint: Option<String>,
    pub at: i64,
    /// Verified when koon ran it, observed when a hook saw it, declared when said.
    pub source: NoteSource,
    pub duration_ms: Option<i64>,
    /// Tests passed and run, when the output said (`48/48`).
    pub counts: Option<(i64, i64)>,
    /// The end of the output, for a failure handed to an agent.
    pub output: Option<String>,
    pub exit_code: Option<i64>,
}

/// Evidence to record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewEvidence<'a> {
    pub scope: &'a Scope,
    pub label: &'a str,
    pub passed: bool,
    pub commit_sha: Option<&'a str>,
    pub fingerprint: Option<&'a str>,
    pub source: NoteSource,
    pub duration_ms: Option<i64>,
    pub counts: Option<(i64, i64)>,
    pub output: Option<&'a str>,
    pub exit_code: Option<i64>,
}

impl<'a> NewEvidence<'a> {
    /// Evidence said by someone: label and result only.
    pub fn declared(
        scope: &'a Scope,
        label: &'a str,
        passed: bool,
        code: Option<(&'a str, &'a str)>,
    ) -> Self {
        Self {
            scope,
            label,
            passed,
            commit_sha: code.map(|(sha, _)| sha),
            fingerprint: code.map(|(_, fp)| fp),
            source: NoteSource::Declared,
            duration_ms: None,
            counts: None,
            output: None,
            exit_code: None,
        }
    }
}

const COLUMNS: &str = "id, task_id, branch, label, passed, commit_sha, fingerprint, at, source, \
     duration_ms, passed_count, total_count, output, exit_code";

fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Evidence> {
    let source: String = row.get(8)?;
    let counts = match (
        row.get::<_, Option<i64>>(10)?,
        row.get::<_, Option<i64>>(11)?,
    ) {
        (Some(passed), Some(total)) => Some((passed, total)),
        _ => None,
    };
    Ok(Evidence {
        id: row.get(0)?,
        task_id: row.get(1)?,
        branch: row.get(2)?,
        label: row.get(3)?,
        passed: row.get::<_, i64>(4)? != 0,
        commit_sha: row.get(5)?,
        fingerprint: row.get(6)?,
        at: row.get(7)?,
        // The column only holds these three words (CHECK): declared is the honest default.
        source: NoteSource::parse(&source).unwrap_or(NoteSource::Declared),
        duration_ms: row.get(9)?,
        counts,
        output: row.get(12)?,
        exit_code: row.get(13)?,
    })
}

impl Store {
    pub fn add_evidence(&self, new: &NewEvidence<'_>) -> Result<Evidence> {
        let (task_id, branch) = match new.scope {
            Scope::Task(id) => (Some(*id), None),
            Scope::Branch(b) => (None, Some(b.as_str())),
            Scope::Project => (None, None),
        };
        let now = time::now();
        self.conn.execute(
            "INSERT INTO evidence (task_id, branch, label, passed, commit_sha, fingerprint, at,
                source, duration_ms, passed_count, total_count, output, exit_code)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                task_id,
                branch,
                new.label.trim(),
                new.passed,
                new.commit_sha,
                new.fingerprint,
                now,
                new.source.as_str(),
                new.duration_ms,
                new.counts.map(|c| c.0),
                new.counts.map(|c| c.1),
                new.output,
                new.exit_code
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        let entity = Entity::new(EntityKind::Evidence, id);
        if let Some(task) = task_id {
            let to = Entity::new(EntityKind::Task, task);
            let why = "evidence on the task";
            self.link(&NewLink::observed(
                entity.clone(),
                Relation::About,
                to,
                why,
                now,
            ))?;
        }
        if let Some(sha) = new.commit_sha {
            // koon reads the commit itself; it ran the check only when verified.
            let confidence = match new.source {
                NoteSource::Verified => Confidence::Verified,
                _ => Confidence::Observed,
            };
            self.link(&NewLink {
                confidence,
                ..NewLink::observed(
                    entity,
                    Relation::Verifies,
                    Entity::new(EntityKind::Commit, sha),
                    "recorded at the commit",
                    now,
                )
            })?;
        }
        self.evidence(new.scope)?
            .into_iter()
            .find(|e| e.id == id)
            .context("the new evidence was not found")
    }

    /// Every piece of evidence attached to a task (one query, for the screens).
    pub fn all_task_evidence(&self) -> Result<Vec<Evidence>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM evidence WHERE task_id IS NOT NULL ORDER BY at DESC, id DESC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn evidence(&self, scope: &Scope) -> Result<Vec<Evidence>> {
        let (filter, value) = scope_sql(scope);
        let sql =
            format!("SELECT {COLUMNS} FROM evidence WHERE {filter} ORDER BY at DESC, id DESC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([value], from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
