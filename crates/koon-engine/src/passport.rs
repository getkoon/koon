//! Context Passport: a task's context in one JSON file, carried to another machine and
//! imported there. Notes keep their kind and source (observed, declared, verified) and
//! are marked imported: their origin names the passport and their first date.

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

use crate::store::{NewNote, NoteKind, NoteSource, Origin, Scope, Store, TaskStatus};

pub const FORMAT: u32 = 1;

/// How an imported note's origin starts.
const IMPORTED: &str = "passport from ";

/// Whether a note came from a passport.
pub fn is_imported(origin: &Origin) -> bool {
    origin.session.starts_with(IMPORTED)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Passport {
    pub koon_passport: u32,
    /// The machine it was made on.
    pub from: String,
    pub exported_at: i64,
    pub task: TaskPart,
    pub plan: Vec<StepPart>,
    pub notes: Vec<NotePart>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskPart {
    pub key: String,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepPart {
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotePart {
    pub kind: String,
    pub source: String,
    pub text: String,
    pub actor: Option<String>,
    pub at: i64,
}

/// A task's passport: its plan and its notes still in force.
pub fn export(store: &Store, task_id: i64, from: &str, now: i64) -> Result<Passport> {
    let task = store
        .get_task(task_id)?
        .with_context(|| format!("no task T-{task_id}"))?;
    let notes = store
        .notes(&Scope::Task(task_id))?
        .into_iter()
        .filter(|n| n.superseded_at.is_none())
        .map(|n| NotePart {
            kind: n.kind.as_str().to_string(),
            source: n.source.as_str().to_string(),
            text: n.text,
            actor: n.actor,
            at: n.at,
        })
        .collect();
    Ok(Passport {
        koon_passport: FORMAT,
        from: from.to_string(),
        exported_at: now,
        task: TaskPart {
            key: task.key(),
            title: task.title,
            description: task.description,
            status: task.status.as_str().to_string(),
        },
        plan: store
            .plan(task_id)?
            .into_iter()
            .map(|s| StepPart {
                text: s.text,
                done: s.done,
            })
            .collect(),
        notes,
    })
}

/// This machine's name, for the passport's `from`.
pub fn host() -> String {
    std::process::Command::new("hostname")
        .arg("-s")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "unknown machine".to_string())
}

/// What a passport weighs, said before it is sent.
pub fn weight(text: &str) -> String {
    #[allow(clippy::cast_precision_loss)]
    let kb = text.len() as f64 / 1024.0;
    format!(
        "{kb:.1} KB · ~{} tokens",
        crate::memory::estimate_tokens(text)
    )
}

/// Creates the task here with its plan and notes; returns the new task's id.
pub fn import(store: &Store, passport: &Passport, file: &str) -> Result<i64> {
    if passport.koon_passport != FORMAT {
        bail!(
            "passport format {} is not supported (expected {FORMAT})",
            passport.koon_passport
        );
    }
    let task = store.create_task(&passport.task.title, passport.task.description.as_deref())?;
    if let Some(status) = TaskStatus::parse(&passport.task.status) {
        store.set_task_status(task.id, status)?;
    }
    for step in &passport.plan {
        store.add_step(task.id, &step.text)?;
    }
    for (step, imported) in store.plan(task.id)?.iter().zip(&passport.plan) {
        if imported.done {
            store.toggle_step(step.id)?;
        }
    }
    let scope = Scope::Task(task.id);
    for note in &passport.notes {
        let kind = NoteKind::parse(&note.kind)
            .with_context(|| format!("unknown note kind '{}'", note.kind))?;
        let source = NoteSource::parse(&note.source)
            .with_context(|| format!("unknown source '{}'", note.source))?;
        let origin = Origin {
            session: format!("{IMPORTED}{} ({})", passport.from, passport.task.key),
            file: file.to_string(),
            excerpt: format!("first written {}", crate::time::date(note.at)),
        };
        store.remember(&NewNote {
            scope: &scope,
            kind,
            source,
            text: &note.text,
            actor: note.actor.as_deref(),
            session_id: None,
            replaces: None,
            origin: Some(&origin),
        })?;
    }
    Ok(task.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published JSON Schema (`spec/schemas/passport-v1.schema.json`) and this code
    /// name the same fields: the open format cannot drift from what koon writes.
    #[test]
    fn the_passport_matches_its_published_schema() -> Result<()> {
        let schema: serde_json::Value = serde_json::from_str(include_str!(
            "../../../spec/schemas/passport-v1.schema.json"
        ))?;
        let dir = tempfile::tempdir()?;
        let (store, _) = Store::open(&dir.path().join("a.db"))?;
        let task = store.create_task("Auth", None)?;
        store.add_step(task.id, "tokens")?;
        store.remember(&NewNote {
            scope: &Scope::Task(task.id),
            kind: NoteKind::DeadEnd,
            source: NoteSource::Declared,
            text: "localStorage",
            actor: Some("agent:claude"),
            session_id: None,
            replaces: None,
            origin: None,
        })?;
        let written = serde_json::to_value(export(&store, task.id, "here", 1)?)?;
        let keys = |v: &serde_json::Value| -> Vec<String> {
            let mut k: Vec<String> = v
                .as_object()
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default();
            k.sort();
            k
        };
        let props = &schema["properties"];
        assert_eq!(keys(&written), keys(props));
        assert_eq!(keys(&written["task"]), keys(&props["task"]["properties"]));
        assert_eq!(
            keys(&written["plan"][0]),
            keys(&props["plan"]["items"]["properties"])
        );
        assert_eq!(
            keys(&written["notes"][0]),
            keys(&props["notes"]["items"]["properties"])
        );
        let kinds = props["notes"]["items"]["properties"]["kind"]["enum"].clone();
        assert!(
            kinds
                .as_array()
                .is_some_and(|k| k.contains(&written["notes"][0]["kind"]))
        );
        Ok(())
    }

    #[test]
    fn a_passport_round_trips_a_task_and_marks_its_notes_imported() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (here, _) = Store::open(&dir.path().join("a.db"))?;
        let task = here.create_task("Pool timeouts", Some("Fix the pool"))?;
        here.add_step(task.id, "reproduce")?;
        here.add_step(task.id, "fix")?;
        let first = here.plan(task.id)?[0].id;
        here.toggle_step(first)?;
        here.remember(&NewNote {
            scope: &Scope::Task(task.id),
            kind: NoteKind::Decision,
            source: NoteSource::Verified,
            text: "Keep the JDBC pool",
            actor: Some("claude"),
            session_id: None,
            replaces: None,
            origin: None,
        })?;
        let passport = export(&here, task.id, "laptop", 100)?;
        let text = serde_json::to_string(&passport)?;
        assert!(weight(&text).contains("tokens"));

        let (there, _) = Store::open(&dir.path().join("b.db"))?;
        let read: Passport = serde_json::from_str(&text)?;
        let id = import(&there, &read, "T-1.koon-passport.json")?;
        let back = export(&there, id, "laptop", 100)?;
        assert_eq!(back.task, passport.task.clone_with_key(&back.task.key));
        assert_eq!(back.plan, passport.plan);
        assert_eq!(back.notes.len(), 1);
        let note = &there.notes(&Scope::Task(id))?[0];
        assert_eq!(note.source, NoteSource::Verified, "the source is kept");
        assert_eq!(note.actor.as_deref(), Some("claude"));
        assert!(
            note.origin
                .as_ref()
                .is_some_and(|o| o.session.starts_with("passport from laptop"))
        );
        Ok(())
    }

    #[test]
    fn an_unknown_format_is_refused() {
        let dir = tempfile::tempdir().ok();
        let store = dir
            .as_ref()
            .and_then(|d| Store::open(&d.path().join("c.db")).ok())
            .map(|(s, _)| s);
        let passport = Passport {
            koon_passport: 99,
            from: "x".into(),
            exported_at: 0,
            task: TaskPart {
                key: "T-1".into(),
                title: "t".into(),
                description: None,
                status: "todo".into(),
            },
            plan: vec![],
            notes: vec![],
        };
        assert!(store.is_some_and(|s| import(&s, &passport, "f").is_err()));
    }

    impl TaskPart {
        fn clone_with_key(&self, key: &str) -> Self {
            Self {
                key: key.to_string(),
                ..self.clone()
            }
        }
    }
}
