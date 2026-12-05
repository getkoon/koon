//! Cached tracker issues (read-only copies) and the link between an issue and a task.

use anyhow::{Context as _, Result};
use rusqlite::{OptionalExtension, Row, params};

use super::{ExternalRef, Store, SyncState, Task, TaskStatus};
use crate::time;

const REF_COLUMNS: &str = "id, task_id, provider, key, title, status, status_category, priority, url, updated_at, fetched_at";

fn ref_from_row(row: &Row<'_>) -> rusqlite::Result<ExternalRef> {
    let category: String = row.get(6)?;
    Ok(ExternalRef {
        id: row.get(0)?,
        task_id: row.get(1)?,
        provider: row.get(2)?,
        key: row.get(3)?,
        title: row.get(4)?,
        status: row.get(5)?,
        status_category: TaskStatus::parse(&category).unwrap_or(TaskStatus::Todo),
        priority: row.get(7)?,
        url: row.get(8)?,
        updated_at: row.get(9)?,
        fetched_at: row.get(10)?,
    })
}

/// A freshly fetched issue, before it gets an id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchedIssue {
    pub key: String,
    pub title: String,
    pub status: String,
    pub category: TaskStatus,
    pub priority: Option<String>,
    pub url: Option<String>,
    pub updated_at: Option<String>,
    /// Keys of the issues that block this one, as the tracker links them.
    pub blocked_by: Vec<String>,
}

impl Store {
    /// Replaces the cached issues of one provider with what was just fetched. Links to
    /// tasks are kept; an issue no longer returned is dropped unless a task uses it.
    pub fn replace_issues(&self, provider: &str, issues: &[FetchedIssue]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let now = time::now();
        for issue in issues {
            tx.execute(
                "INSERT INTO external_refs (provider, key, title, status, status_category, priority, url, updated_at, fetched_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(provider, key) DO UPDATE SET title = excluded.title, status = excluded.status,
                   status_category = excluded.status_category, priority = excluded.priority, url = excluded.url,
                   updated_at = excluded.updated_at, fetched_at = excluded.fetched_at",
                params![provider, issue.key, issue.title, issue.status, issue.category.as_str(), issue.priority, issue.url, issue.updated_at, now],
            )?;
        }
        let cached: Vec<String> = {
            let mut stmt = tx
                .prepare("SELECT key FROM external_refs WHERE provider = ?1 AND task_id IS NULL")?;
            let rows = stmt.query_map([provider], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for key in cached
            .iter()
            .filter(|k| !issues.iter().any(|i| &i.key == *k))
        {
            tx.execute(
                "DELETE FROM external_refs WHERE provider = ?1 AND key = ?2",
                params![provider, key],
            )?;
        }
        tx.commit()?;
        for issue in issues {
            self.set_blockers(provider, issue)?;
        }
        Ok(())
    }

    /// Cached issues: in progress first, then todo, newest first.
    pub fn issues(&self) -> Result<Vec<ExternalRef>> {
        let sql = format!(
            "SELECT {REF_COLUMNS} FROM external_refs
             ORDER BY CASE status_category WHEN 'in_progress' THEN 0 WHEN 'todo' THEN 1 ELSE 2 END,
                      updated_at DESC, key"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], ref_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn issue(&self, id: i64) -> Result<Option<ExternalRef>> {
        let sql = format!("SELECT {REF_COLUMNS} FROM external_refs WHERE id = ?1");
        Ok(self.conn.query_row(&sql, [id], ref_from_row).optional()?)
    }

    /// The task working on this issue, created (with the issue's title) when missing.
    pub fn task_for_issue(&self, ref_id: i64) -> Result<Task> {
        let issue = self
            .issue(ref_id)?
            .context("this issue is no longer cached")?;
        if let Some(task) = issue
            .task_id
            .map(|id| self.get_task(id))
            .transpose()?
            .flatten()
        {
            return Ok(task);
        }
        let task = self.create_task(&issue.title, None)?;
        self.conn.execute(
            "UPDATE tasks SET source = ?2, status = ?3 WHERE id = ?1",
            params![task.id, issue.provider, issue.status_category.as_str()],
        )?;
        self.conn.execute(
            "UPDATE external_refs SET task_id = ?2 WHERE id = ?1",
            params![ref_id, task.id],
        )?;
        self.get_task(task.id)?
            .context("the new task was not found")
    }

    /// Keeps a task equal to its Backlog.md file (title and status), without moving it
    /// in the list when nothing changed.
    pub fn mirror_task(&self, task_id: i64, title: &str, status: TaskStatus) -> Result<()> {
        self.conn.execute(
            "UPDATE tasks SET title = ?2, status = ?3, updated_at = ?4
             WHERE id = ?1 AND (title != ?2 OR status != ?3)",
            params![task_id, title, status.as_str(), time::now()],
        )?;
        Ok(())
    }

    pub fn set_sync_result(&self, provider: &str, error: Option<&str>) -> Result<()> {
        let now = time::now();
        self.conn.execute(
            "INSERT INTO sync_state (provider, last_attempt_at, last_ok_at, last_error) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(provider) DO UPDATE SET last_attempt_at = excluded.last_attempt_at,
               last_ok_at = COALESCE(excluded.last_ok_at, sync_state.last_ok_at), last_error = excluded.last_error",
            params![provider, now, error.is_none().then_some(now), error],
        )?;
        Ok(())
    }

    pub fn sync_states(&self) -> Result<Vec<SyncState>> {
        let mut stmt = self.conn.prepare("SELECT provider, last_attempt_at, last_ok_at, last_error FROM sync_state ORDER BY provider")?;
        let rows = stmt.query_map([], |row| {
            Ok(SyncState {
                provider: row.get(0)?,
                last_attempt_at: row.get(1)?,
                last_ok_at: row.get(2)?,
                last_error: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::FetchedIssue;
    use crate::store::{Store, TaskStatus};

    fn issue(key: &str, category: TaskStatus) -> FetchedIssue {
        FetchedIssue {
            key: key.into(),
            title: format!("Title {key}"),
            status: "In Progress".into(),
            category,
            priority: Some("High".into()),
            url: Some(format!("https://linear.app/x/issue/{key}")),
            updated_at: Some("2026-12-01T10:00:00Z".into()),
            blocked_by: Vec::new(),
        }
    }

    #[test]
    fn replace_keeps_links_and_drops_unassigned_unlinked_issues() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        store.replace_issues(
            "linear",
            &[
                issue("ORB-1", TaskStatus::InProgress),
                issue("ORB-2", TaskStatus::Todo),
            ],
        )?;
        let first = store.issues()?;
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].key, "ORB-1", "in progress first");
        let task = store.task_for_issue(first[0].id)?;
        assert_eq!(
            (task.title.as_str(), task.source.as_str(), task.status),
            ("Title ORB-1", "linear", TaskStatus::InProgress)
        );
        assert_eq!(
            store.task_for_issue(first[0].id)?.id,
            task.id,
            "reused, not duplicated"
        );

        store.replace_issues("linear", &[])?;
        let keys: Vec<String> = store.issues()?.into_iter().map(|i| i.key).collect();
        assert_eq!(
            keys,
            ["ORB-1"],
            "the linked issue is kept, the other dropped"
        );
        Ok(())
    }

    #[test]
    fn sync_state_keeps_the_last_success_after_a_failure() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        store.set_sync_result("jira", None)?;
        store.set_sync_result("jira", Some("Jira answered 500"))?;
        let state = store.sync_states()?;
        assert!(
            state[0].last_ok_at.is_some()
                && state[0].last_error.as_deref() == Some("Jira answered 500")
        );
        Ok(())
    }
}
