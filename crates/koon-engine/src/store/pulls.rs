//! Pull requests as last read from GitHub (a cache, never a source to write back), and
//! the links that tie them to tasks.

use anyhow::Result;
use rusqlite::params;

use super::{Confidence, Entity, EntityKind, Relation, Store};
use crate::pulls::{Checks, PrState, PullRequest};

impl Store {
    /// Keeps the pull requests just read (the same URL is updated, others are kept).
    pub fn save_pull_requests(&self, prs: &[PullRequest]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for pr in prs {
            tx.execute(
                "INSERT INTO pull_requests (url, number, title, state, head, review, merge_state,
                    checks_passed, checks_failed, checks_pending, failing, fetched_at, head_sha,
                    created_at, merged_at, merge_sha)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                 ON CONFLICT (url) DO UPDATE SET number = excluded.number, title = excluded.title,
                    state = excluded.state, head = excluded.head, review = excluded.review,
                    merge_state = excluded.merge_state, checks_passed = excluded.checks_passed,
                    checks_failed = excluded.checks_failed, checks_pending = excluded.checks_pending,
                    failing = excluded.failing, fetched_at = excluded.fetched_at,
                    head_sha = excluded.head_sha, created_at = excluded.created_at,
                    merged_at = excluded.merged_at, merge_sha = excluded.merge_sha",
                params![
                    pr.url,
                    pr.number,
                    pr.title,
                    pr.state.word(),
                    pr.head,
                    pr.review,
                    pr.merge,
                    pr.checks.passed,
                    pr.checks.failed,
                    pr.checks.pending,
                    pr.checks
                        .failing
                        .iter()
                        .map(|f| format!("{}\t{}", f.name, f.url.as_deref().unwrap_or_default()))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    pr.fetched_at,
                    pr.head_sha,
                    pr.created_at,
                    pr.merged_at,
                    pr.merge_sha
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Every pull request known, newest number first.
    pub fn pull_requests(&self) -> Result<Vec<PullRequest>> {
        let mut stmt = self.conn.prepare(
            "SELECT url, number, title, state, head, review, merge_state, checks_passed,
                checks_failed, checks_pending, failing, fetched_at, head_sha, created_at,
                merged_at, merge_sha
             FROM pull_requests ORDER BY number DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let state: String = row.get(3)?;
            let failing: String = row.get(10)?;
            Ok(PullRequest {
                url: row.get(0)?,
                number: row.get(1)?,
                title: row.get(2)?,
                state: PrState::parse(&state).unwrap_or(PrState::Open),
                head: row.get(4)?,
                review: row.get(5)?,
                merge: row.get(6)?,
                checks: Checks {
                    passed: row.get(7)?,
                    failed: row.get(8)?,
                    pending: row.get(9)?,
                    failing: failing
                        .lines()
                        .filter(|l| !l.is_empty())
                        .map(|l| {
                            let (name, url) = l.split_once('\t').unwrap_or((l, ""));
                            crate::pulls::Failing {
                                name: name.to_string(),
                                url: (!url.is_empty()).then(|| url.to_string()),
                            }
                        })
                        .collect(),
                },
                fetched_at: row.get(11)?,
                head_sha: row.get(12)?,
                created_at: row.get(13)?,
                merged_at: row.get(14)?,
                merge_sha: row.get(15)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Current `pull_request —implements→ task` links: (task, PR url, confidence).
    pub fn pull_request_links(&self) -> Result<Vec<(i64, String, Confidence)>> {
        let mut stmt = self.conn.prepare(
            "SELECT to_id, from_id, confidence FROM links WHERE from_kind = 'pull_request'
             AND relation = 'implements' AND to_kind = 'task' AND replaced_at IS NULL",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (task, url, confidence) = row?;
            if let (Ok(task), Some(confidence)) = (task.parse(), Confidence::parse(&confidence)) {
                out.push((task, url, confidence));
            }
        }
        Ok(out)
    }
}

impl Store {
    /// The unresolved threads of a pull request, as just read: resolved ones disappear.
    pub fn replace_review_threads(
        &self,
        pr_url: &str,
        threads: &[crate::pulls::Thread],
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM review_threads WHERE pr_url = ?1", [pr_url])?;
        for t in threads {
            tx.execute(
                "INSERT INTO review_threads (pr_url, path, line, author, body, hunk, url)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![t.pr_url, t.path, t.line, t.author, t.body, t.hunk, t.url],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn review_threads(&self) -> Result<Vec<crate::pulls::Thread>> {
        let mut stmt = self.conn.prepare(
            "SELECT pr_url, path, line, author, body, hunk, url FROM review_threads ORDER BY id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(crate::pulls::Thread {
                pr_url: row.get(0)?,
                path: row.get(1)?,
                line: row.get(2)?,
                author: row.get(3)?,
                body: row.get(4)?,
                hunk: row.get(5)?,
                url: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// The entity of a pull request in the Work Graph: its URL names it everywhere.
pub fn entity(pr: &PullRequest) -> Entity {
    Entity::new(EntityKind::PullRequest, &pr.url)
}

/// How a pull request relates to a task.
pub const IMPLEMENTS: Relation = Relation::Implements;
