//! What koon adds to a ticket's acceptance criteria: the check that proves one, or the
//! person who verified it and when. The criteria themselves stay in their source.

use anyhow::Result;
use rusqlite::params;

use super::Store;

/// A criterion's link to a check, or its human verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CriterionMark {
    pub task_id: i64,
    /// The criterion, as its source writes it (criteria move; their words identify them).
    pub text: String,
    pub check: Option<String>,
    pub verified_by: Option<String>,
    pub verified_at: Option<i64>,
}

impl Store {
    /// Links a criterion to a check (or unlinks it with `None`).
    pub fn link_criterion(&self, task_id: i64, text: &str, check: Option<&str>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO criterion_marks (task_id, text, check_name) VALUES (?1, ?2, ?3)
             ON CONFLICT (task_id, text) DO UPDATE SET check_name = excluded.check_name",
            params![task_id, text, check],
        )?;
        Ok(())
    }

    /// Records that `who` verified a criterion by hand, at `at`.
    pub fn verify_criterion(&self, task_id: i64, text: &str, who: &str, at: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO criterion_marks (task_id, text, verified_by, verified_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (task_id, text) DO UPDATE SET verified_by = excluded.verified_by,
                verified_at = excluded.verified_at",
            params![task_id, text, who, at],
        )?;
        Ok(())
    }

    pub fn criterion_marks(&self) -> Result<Vec<CriterionMark>> {
        let mut stmt = self.conn.prepare(
            "SELECT task_id, text, check_name, verified_by, verified_at FROM criterion_marks",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(CriterionMark {
                task_id: row.get(0)?,
                text: row.get(1)?,
                check: row.get(2)?,
                verified_by: row.get(3)?,
                verified_at: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use crate::store::Store;

    #[test]
    fn a_criterion_keeps_its_check_and_who_verified_it_and_when() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let task = store.create_task("x", None)?;
        store.link_criterion(task.id, "Results appear live", Some("Unit tests"))?;
        store.verify_criterion(task.id, "Results appear live", "alice", 1_800)?;
        let marks = store.criterion_marks()?;
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].check.as_deref(), Some("Unit tests"));
        assert_eq!(
            (marks[0].verified_by.as_deref(), marks[0].verified_at),
            (Some("alice"), Some(1_800))
        );
        Ok(())
    }
}
