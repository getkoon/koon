//! Local tasks and their optional checklist plan.

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, Row, params};

use super::{PlanStep, Store, Task, TaskStatus};
use crate::time;

const TASK_COLUMNS: &str =
    "id, title, description, status, source, created_at, updated_at, done_at";

fn task_from_row(row: &Row<'_>) -> rusqlite::Result<Task> {
    let status: String = row.get(3)?;
    Ok(Task {
        id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        status: TaskStatus::parse(&status).unwrap_or(TaskStatus::Todo),
        source: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        done_at: row.get(7)?,
    })
}

impl Store {
    pub fn create_task(&self, title: &str, description: Option<&str>) -> Result<Task> {
        let title = title.trim();
        anyhow::ensure!(!title.is_empty(), "a task needs a title");
        let now = time::now();
        self.conn.execute(
            "INSERT INTO tasks (title, description, status, created_at, updated_at)
             VALUES (?1, ?2, 'todo', ?3, ?3)",
            params![
                title,
                description.map(str::trim).filter(|d| !d.is_empty()),
                now
            ],
        )?;
        self.get_task(self.conn.last_insert_rowid())?
            .context("the new task was not found")
    }

    /// Tasks ordered for display: in progress, then todo, then done; newest first inside.
    pub fn list_tasks(&self) -> Result<Vec<Task>> {
        let sql = format!(
            "SELECT {TASK_COLUMNS} FROM tasks
             ORDER BY CASE status WHEN 'in_progress' THEN 0 WHEN 'todo' THEN 1 ELSE 2 END,
                      updated_at DESC, id DESC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], task_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_task(&self, id: i64) -> Result<Option<Task>> {
        let sql = format!("SELECT {TASK_COLUMNS} FROM tasks WHERE id = ?1");
        Ok(self.conn.query_row(&sql, [id], task_from_row).optional()?)
    }

    pub fn set_task_status(&self, id: i64, status: TaskStatus) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE tasks SET status = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, status.as_str(), time::now()],
        )?;
        anyhow::ensure!(changed == 1, "task T-{id} does not exist");
        Ok(())
    }

    pub fn rename_task(&self, id: i64, title: &str) -> Result<()> {
        let title = title.trim();
        anyhow::ensure!(!title.is_empty(), "a task needs a title");
        self.conn.execute(
            "UPDATE tasks SET title = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, title, time::now()],
        )?;
        Ok(())
    }

    pub fn plan(&self, task_id: i64) -> Result<Vec<PlanStep>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, task_id, position, text, done FROM plan_steps
             WHERE task_id = ?1 ORDER BY position, id",
        )?;
        let rows = stmt.query_map([task_id], |row| {
            Ok(PlanStep {
                id: row.get(0)?,
                task_id: row.get(1)?,
                position: row.get(2)?,
                text: row.get(3)?,
                done: row.get::<_, i64>(4)? != 0,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every plan step of the workspace, grouped by task: one query instead of one per task.
    pub fn all_plans(&self) -> Result<std::collections::BTreeMap<i64, Vec<PlanStep>>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, task_id, position, text, done FROM plan_steps ORDER BY task_id, position, id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(PlanStep {
                id: row.get(0)?,
                task_id: row.get(1)?,
                position: row.get(2)?,
                text: row.get(3)?,
                done: row.get::<_, i64>(4)? != 0,
            })
        })?;
        let mut plans = std::collections::BTreeMap::<i64, Vec<PlanStep>>::new();
        for step in rows {
            let step = step?;
            plans.entry(step.task_id).or_default().push(step);
        }
        Ok(plans)
    }

    pub fn add_step(&self, task_id: i64, text: &str) -> Result<()> {
        let text = text.trim();
        anyhow::ensure!(!text.is_empty(), "a step needs some text");
        self.conn.execute(
            "INSERT INTO plan_steps (task_id, position, text)
             VALUES (?1, (SELECT COALESCE(MAX(position), 0) + 1 FROM plan_steps WHERE task_id = ?1), ?2)",
            params![task_id, text],
        )?;
        self.touch_task(task_id)
    }

    pub fn toggle_step(&self, step_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE plan_steps SET done = 1 - done WHERE id = ?1",
            [step_id],
        )?;
        Ok(())
    }

    pub fn edit_step(&self, step_id: i64, text: &str) -> Result<()> {
        let text = text.trim();
        anyhow::ensure!(!text.is_empty(), "a step needs some text");
        self.conn.execute(
            "UPDATE plan_steps SET text = ?2 WHERE id = ?1",
            params![step_id, text],
        )?;
        Ok(())
    }

    pub fn delete_step(&self, step_id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM plan_steps WHERE id = ?1", [step_id])?;
        Ok(())
    }

    /// Puts deleted steps back exactly (id, position, text, done): Undo.
    pub fn restore_steps(&self, steps: &[PlanStep]) -> Result<()> {
        for step in steps {
            self.conn.execute(
                "INSERT OR REPLACE INTO plan_steps (id, task_id, position, text, done)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![step.id, step.task_id, step.position, step.text, step.done],
            )?;
        }
        if let Some(step) = steps.first() {
            self.touch_task(step.task_id)?;
        }
        Ok(())
    }

    /// Removes the whole plan: a task without plan is a normal case.
    pub fn delete_plan(&self, task_id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM plan_steps WHERE task_id = ?1", [task_id])?;
        self.touch_task(task_id)
    }

    fn touch_task(&self, task_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE tasks SET updated_at = ?2 WHERE id = ?1",
            params![task_id, time::now()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::store::{Store, TaskStatus};

    #[test]
    fn a_task_without_plan_is_normal() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let task = store.create_task("Fix the parser", None)?;
        assert_eq!(task.status, TaskStatus::Todo);
        assert!(store.plan(task.id)?.is_empty());
        Ok(())
    }

    #[test]
    fn plan_steps_are_ordered_toggled_and_removed() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let task = store.create_task("JDBC types", Some("vendor types"))?;
        store.add_step(task.id, "Inspect mappings")?;
        store.add_step(task.id, "Resolve types")?;
        let plan = store.plan(task.id)?;
        assert_eq!(
            plan.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            ["Inspect mappings", "Resolve types"]
        );

        store.toggle_step(plan[0].id)?;
        assert!(store.plan(task.id)?[0].done);

        store.delete_plan(task.id)?;
        assert!(store.plan(task.id)?.is_empty());
        Ok(())
    }

    #[test]
    fn in_progress_tasks_come_first() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let a = store.create_task("a", None)?;
        let b = store.create_task("b", None)?;
        store.set_task_status(a.id, TaskStatus::InProgress)?;
        store.set_task_status(b.id, TaskStatus::Done)?;
        let c = store.create_task("c", None)?;
        let ids: Vec<i64> = store.list_tasks()?.iter().map(|t| t.id).collect();
        assert_eq!(ids, [a.id, c.id, b.id]);
        Ok(())
    }

    #[test]
    fn empty_titles_are_refused() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        assert!(store.create_task("   ", None).is_err());
        Ok(())
    }
}

#[cfg(test)]
mod restore_tests {
    use crate::store::Store;

    #[test]
    fn deleted_steps_come_back_with_their_id_position_and_state() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let task = store.create_task("Parser", None)?;
        store.add_step(task.id, "read")?;
        store.add_step(task.id, "write")?;
        let before = store.plan(task.id)?;
        store.toggle_step(before[1].id)?;
        let before = store.plan(task.id)?;
        store.delete_plan(task.id)?;
        assert!(store.plan(task.id)?.is_empty());
        store.restore_steps(&before)?;
        assert_eq!(store.plan(task.id)?, before);
        Ok(())
    }
}
