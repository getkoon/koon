//! Dependency Awareness: the tracker's own "blocks" links become observed `Blocks` links
//! of the Work Graph, with their source, and a task knows what blocks it.

use anyhow::Result;
use rusqlite::params;

use super::{Confidence, Entity, EntityKind, FetchedIssue, NewLink, Relation, Store};
use crate::time;

/// An unfinished issue that blocks a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocker {
    pub key: String,
    /// `None` when the blocker is not in the cache (not assigned to the person).
    pub title: Option<String>,
    /// Where the link comes from (`backlog`, `jira`, `linear`).
    pub source: String,
}

fn issue(provider: &str, key: &str) -> Entity {
    Entity::new(EntityKind::Issue, format!("{provider}:{key}"))
}

impl Store {
    /// Makes the issue's current `Blocks` links those the tracker gave, no more.
    pub(super) fn set_blockers(&self, provider: &str, fetched: &FetchedIssue) -> Result<()> {
        let blocked = issue(provider, &fetched.key);
        let now = time::now();
        for link in self.links_of(&blocked)? {
            let gone = link.relation == Relation::Blocks
                && link.to == blocked
                && !fetched
                    .blocked_by
                    .iter()
                    .any(|k| link.from == issue(provider, k));
            if gone {
                self.replace_link(link.id, now)?;
            }
        }
        for key in &fetched.blocked_by {
            self.link(&NewLink {
                from: issue(provider, key),
                relation: Relation::Blocks,
                to: blocked.clone(),
                confidence: Confidence::Observed,
                source: provider.to_string(),
                reason: Some(format!("{key} blocks {} in {provider}", fetched.key)),
                at: now,
            })?;
        }
        Ok(())
    }

    /// The unfinished issues blocking a task (through the issues it works on).
    pub fn blockers_of_task(&self, task_id: i64) -> Result<Vec<Blocker>> {
        let refs: Vec<(String, String)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT provider, key FROM external_refs WHERE task_id = ?1")?;
            let rows = stmt.query_map([task_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut out = Vec::new();
        for (provider, key) in refs {
            let blocked = issue(&provider, &key);
            for link in self
                .links_of(&blocked)?
                .into_iter()
                .filter(|l| l.relation == Relation::Blocks && l.to == blocked)
            {
                let Some(blocker_key) = link.from.id.strip_prefix(&format!("{provider}:")) else {
                    continue;
                };
                let cached: Option<(String, String)> = self
                    .conn
                    .query_row(
                        "SELECT title, status_category FROM external_refs WHERE provider = ?1 AND key = ?2",
                        params![provider, blocker_key],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .ok();
                if cached
                    .as_ref()
                    .is_some_and(|(_, category)| category == "done")
                {
                    continue;
                }
                out.push(Blocker {
                    key: blocker_key.to_string(),
                    title: cached.map(|c| c.0),
                    source: link.source,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TaskStatus;

    fn fetched(key: &str, status: TaskStatus, blocked_by: &[&str]) -> FetchedIssue {
        FetchedIssue {
            key: key.into(),
            title: format!("Title {key}"),
            status: "x".into(),
            category: status,
            priority: None,
            url: None,
            updated_at: None,
            blocked_by: blocked_by.iter().map(|k| (*k).to_string()).collect(),
        }
    }

    #[test]
    fn tracker_links_become_blockers_until_the_blocker_is_done_or_unlinked() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (store, _) = Store::open(&dir.path().join("w.db"))?;
        store.replace_issues(
            "backlog",
            &[
                fetched("TASK-2", TaskStatus::Todo, &["TASK-1"]),
                fetched("TASK-1", TaskStatus::InProgress, &[]),
            ],
        )?;
        let id = store
            .issues()?
            .into_iter()
            .find(|i| i.key == "TASK-2")
            .map(|i| i.id)
            .unwrap_or(0);
        let task = store.task_for_issue(id)?;
        let blockers = store.blockers_of_task(task.id)?;
        assert_eq!(blockers.len(), 1);
        assert_eq!(blockers[0].key, "TASK-1");
        assert_eq!(blockers[0].source, "backlog", "the link keeps its source");
        let link = store
            .links_of(&issue("backlog", "TASK-2"))?
            .into_iter()
            .find(|l| l.relation == Relation::Blocks);
        assert_eq!(link.map(|l| l.confidence), Some(Confidence::Observed));

        store.replace_issues(
            "backlog",
            &[
                fetched("TASK-2", TaskStatus::Todo, &["TASK-1"]),
                fetched("TASK-1", TaskStatus::Done, &[]),
            ],
        )?;
        assert!(
            store.blockers_of_task(task.id)?.is_empty(),
            "a finished blocker blocks nothing"
        );
        store.replace_issues(
            "backlog",
            &[
                fetched("TASK-2", TaskStatus::Todo, &[]),
                fetched("TASK-1", TaskStatus::InProgress, &[]),
            ],
        )?;
        assert!(
            store.blockers_of_task(task.id)?.is_empty(),
            "an unlinked blocker is dated out"
        );
        Ok(())
    }
}
