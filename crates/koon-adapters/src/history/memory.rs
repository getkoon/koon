//! The work memory of every known project, for search: decisions, dead ends, next
//! steps and findings still in force. Databases are only read.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use koon_engine::store::{NoteKind, NoteSource, Store};

/// One note, with where it belongs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryItem {
    pub root: PathBuf,
    /// The task it belongs to; `None` for knowledge of the whole project.
    pub task_id: Option<i64>,
    pub task_title: String,
    pub kind: NoteKind,
    pub source: NoteSource,
    pub text: String,
    pub at: i64,
    /// The message it was captured from: (conversation file, excerpt).
    pub origin: Option<(PathBuf, String)>,
}

impl MemoryItem {
    pub fn project(&self) -> String {
        self.root.file_name().map_or_else(
            || self.root.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }
}

/// Notes that matter later: not plain notes, not replaced ones.
fn kept(kind: NoteKind) -> bool {
    matches!(
        kind,
        NoteKind::Decision | NoteKind::DeadEnd | NoteKind::Next | NoteKind::Finding
    )
}

fn of_store(root: &Path, store: &Store, private: &HashSet<String>) -> Option<Vec<MemoryItem>> {
    let tasks = store.list_tasks().ok()?;
    let runs = store.runs_of(private).ok()?;
    // Private sessions' notes are never shown (Private Session).
    let notes = store
        .all_task_notes()
        .ok()?
        .into_iter()
        .filter(|n| !n.from_private(private, &runs));
    // The project's own knowledge too — dormant notes included: out of cards, findable.
    let project = store
        .notes(&koon_engine::store::Scope::Project)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| !n.from_private(private, &runs));
    // The key people know: the tracker or Backlog.md id when the task has one.
    let issues = store.issues().unwrap_or_default();
    let key = |task: &koon_engine::store::Task| {
        issues
            .iter()
            .find(|i| i.task_id == Some(task.id))
            .map_or_else(|| task.key(), |i| i.key.clone())
    };
    let of_tasks = notes
        .filter(|n| n.superseded_at.is_none() && kept(n.kind))
        .filter_map(|n| {
            let task_id = n.task_id?;
            let task = tasks.iter().find(|t| t.id == task_id)?;
            Some(MemoryItem {
                root: root.to_path_buf(),
                task_id: Some(task_id),
                task_title: format!("{} {}", key(task), task.title),
                kind: n.kind,
                source: n.source,
                origin: n.origin.map(|o| (PathBuf::from(o.file), o.excerpt)),
                text: n.text,
                at: n.at,
            })
        });
    let of_project = project
        .into_iter()
        .filter(|n| n.superseded_at.is_none() && kept(n.kind))
        .map(|n| MemoryItem {
            root: root.to_path_buf(),
            task_id: None,
            task_title: "project".to_string(),
            kind: n.kind,
            source: n.source,
            origin: n.origin.map(|o| (PathBuf::from(o.file), o.excerpt)),
            text: n.text,
            at: n.at,
        });
    Some(of_tasks.chain(of_project).collect())
}

/// Memory of these workspaces, newest first. Unreadable databases are skipped.
/// Notes of every project; `private`: the agent session ids marked private.
pub fn gather(
    data_dir: &Path,
    workspaces: &[PathBuf],
    private: &HashSet<String>,
) -> Vec<MemoryItem> {
    let mut all: Vec<MemoryItem> = workspaces
        .iter()
        .filter_map(|root| {
            let db = koon_engine::paths::workspace_db(data_dir, root);
            let store = db
                .is_file()
                .then(|| Store::open_read_only(&db).ok())
                .flatten()?;
            of_store(root, &store, private)
        })
        .flatten()
        .collect();
    all.sort_by_key(|m| std::cmp::Reverse(m.at));
    all
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use std::collections::HashSet;

    use super::gather;
    use koon_engine::store::{NewNote, NoteKind, NoteSource, Scope, Store};

    #[test]
    fn decisions_of_every_project_without_replaced_or_plain_notes() -> anyhow::Result<()> {
        let data = tempfile::tempdir()?;
        let root = PathBuf::from("/code/catalog");
        let (store, _) = Store::open(&koon_engine::paths::workspace_db(data.path(), &root))?;
        let task = store.create_task("Persistence", None)?;
        let scope = Scope::Task(task.id);
        let note = |kind, text: &'static str, replaces| NewNote {
            scope: &scope,
            kind,
            source: NoteSource::Declared,
            text,
            actor: None,
            session_id: None,
            replaces,
            origin: None,
        };
        let old = store.remember(&note(NoteKind::Decision, "Use JSON files", None))?;
        store.remember(&note(
            NoteKind::Decision,
            "Use SQLite for local persistence",
            Some(old.id),
        ))?;
        store.remember(&note(NoteKind::Note, "plain remark", None))?;
        store.remember(&note(
            NoteKind::DeadEnd,
            "Embedding a full Git client",
            None,
        ))?;
        let items = gather(data.path(), &[root], &HashSet::new());
        let texts: Vec<_> = items.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert!(texts.contains(&"Use SQLite for local persistence"));
        assert!(
            items
                .iter()
                .all(|m| m.task_title.ends_with("Persistence") && m.project() == "catalog")
        );
        Ok(())
    }

    #[test]
    fn a_tracker_task_is_named_by_its_tracker_key() -> anyhow::Result<()> {
        let data = tempfile::tempdir()?;
        let root = PathBuf::from("/code/orders");
        let (store, _) = Store::open(&koon_engine::paths::workspace_db(data.path(), &root))?;
        store.replace_issues(
            "backlog",
            &[koon_engine::store::FetchedIssue {
                key: "TASK-12".into(),
                title: "Rate-limit orders".into(),
                status: "In Progress".into(),
                category: koon_engine::store::TaskStatus::InProgress,
                priority: None,
                url: None,
                updated_at: None,
                blocked_by: Vec::new(),
            }],
        )?;
        let issue = store
            .issues()?
            .into_iter()
            .next()
            .map(|i| i.id)
            .unwrap_or(0);
        let task = store.task_for_issue(issue)?;
        store.remember(&NewNote {
            scope: &Scope::Task(task.id),
            kind: NoteKind::Decision,
            source: NoteSource::Declared,
            text: "Token bucket per key",
            actor: None,
            session_id: None,
            replaces: None,
            origin: None,
        })?;
        let items = gather(data.path(), &[root], &HashSet::new());
        assert_eq!(
            items.first().map(|m| m.task_title.as_str()),
            Some("TASK-12 Rate-limit orders")
        );
        Ok(())
    }
}

#[cfg(test)]
mod project_tests {
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    use super::gather;

    use koon_engine::store::{NewNote, NoteKind, NoteSource, Scope, Store};

    #[test]
    fn project_knowledge_is_findable_even_dormant() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        store.remember(&NewNote {
            scope: &Scope::Project,
            kind: NoteKind::Finding,
            source: NoteSource::Declared,
            text: "The legacy driver pads CHAR columns",
            actor: Some("me"),
            session_id: None,
            replaces: None,
            origin: None,
        })?;
        let found = super::of_store(Path::new("/code/catalog"), &store, &HashSet::new())
            .unwrap_or_default();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].task_id, None, "a project note, not a task's");
        Ok(())
    }

    #[test]
    fn a_private_sessions_notes_never_show() -> anyhow::Result<()> {
        let data = tempfile::tempdir()?;
        let root = PathBuf::from("/code/catalog");
        let (store, _) = Store::open(&koon_engine::paths::workspace_db(data.path(), &root))?;
        let task = store.create_task("Persistence", None)?;
        let run = store.create_session(&koon_engine::store::NewSession {
            agent: "claude",
            title: "secret",
            task_id: Some(task.id),
            pid: None,
            native_ref: Some("private-1"),
        })?;
        let scope = Scope::Task(task.id);
        for (text, session_id) in [
            ("Use Postgres", None),
            ("Rotate the vendor key", Some(run.id)),
        ] {
            store.remember(&NewNote {
                scope: &scope,
                kind: NoteKind::Decision,
                source: NoteSource::Declared,
                text,
                actor: None,
                session_id,
                replaces: None,
                origin: None,
            })?;
        }
        let private: HashSet<String> = ["private-1".to_string()].into();
        let texts: Vec<String> = gather(data.path(), &[root], &private)
            .into_iter()
            .map(|m| m.text)
            .collect();
        assert_eq!(texts, ["Use Postgres"]);
        Ok(())
    }
}
