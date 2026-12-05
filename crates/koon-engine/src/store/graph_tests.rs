//! The Work Graph is written as the work happens, and carried over from older stores.

use super::{
    Entity, EntityKind, NewNote, NewSession, NoteKind, NoteSource, Relation, Scope, Store,
};

fn relations(store: &Store, entity: &Entity) -> anyhow::Result<Vec<(EntityKind, Relation)>> {
    Ok(store
        .links_of(entity)?
        .into_iter()
        .map(|l| (l.from.kind, l.relation))
        .collect())
}

#[test]
fn sessions_notes_and_evidence_link_themselves_to_their_task() -> anyhow::Result<()> {
    let store = Store::in_memory()?;
    let task = store.create_task("JDBC types", None)?;
    let session = store.create_session(&NewSession {
        agent: "claude",
        title: "JDBC",
        task_id: Some(task.id),
        pid: None,
        native_ref: None,
    })?;
    let scope = Scope::Task(task.id);
    let note = store.remember(&NewNote {
        scope: &scope,
        kind: NoteKind::Decision,
        source: NoteSource::Declared,
        text: "Keep the JDBC abstraction",
        actor: Some("claude"),
        session_id: Some(session.id),
        replaces: None,
        origin: None,
    })?;
    store.add_evidence(&super::NewEvidence::declared(
        &scope,
        "cargo test",
        true,
        Some(("a82f3c1", "fp")),
    ))?;
    let task_entity = Entity::new(EntityKind::Task, task.id);
    assert_eq!(
        relations(&store, &task_entity)?,
        [
            (EntityKind::Session, Relation::WorkedOn),
            (EntityKind::Note, Relation::About),
            (EntityKind::Evidence, Relation::About),
        ]
    );
    let commit = Entity::new(EntityKind::Commit, "a82f3c1");
    assert_eq!(
        relations(&store, &commit)?,
        [(EntityKind::Evidence, Relation::Verifies)]
    );
    let note_entity = Entity::new(EntityKind::Note, note.id);
    assert_eq!(
        store.links_of(&note_entity)?.len(),
        2,
        "about the task, decided in the session"
    );
    // Forgetting a note leaves no trace of it, links included.
    store.forget(note.id)?;
    assert!(store.link_history(&note_entity)?.is_empty());
    Ok(())
}

#[test]
fn detaching_a_session_dates_its_link_out() -> anyhow::Result<()> {
    let store = Store::in_memory()?;
    let task = store.create_task("x", None)?;
    let session = store.create_session(&NewSession {
        agent: "claude",
        title: "x",
        task_id: None,
        pid: None,
        native_ref: None,
    })?;
    store.attach_session(session.id, Some(task.id))?;
    let task_entity = Entity::new(EntityKind::Task, task.id);
    assert_eq!(store.links_of(&task_entity)?.len(), 1);
    store.attach_session(session.id, None)?;
    assert!(store.links_of(&task_entity)?.is_empty());
    assert_eq!(
        store.link_history(&task_entity)?.len(),
        1,
        "kept in history"
    );
    Ok(())
}

#[test]
fn an_older_store_keeps_its_data_and_gains_its_links() -> anyhow::Result<()> {
    let conn = rusqlite::Connection::open_in_memory()?;
    super::schema::migrate_to(&conn, 4)?;
    conn.execute_batch(
        "INSERT INTO tasks (id, title, status, created_at, updated_at) VALUES (1, 'JDBC', 'todo', 10, 10);
         INSERT INTO sessions (id, task_id, agent, title, created_at, last_seen_at, state)
            VALUES (2, 1, 'claude', 'JDBC', 20, 20, 'exited');
         INSERT INTO notes (id, task_id, session_id, text, at, kind) VALUES (3, 1, 2, 'Keep JDBC', 30, 'decision');
         INSERT INTO evidence (id, task_id, label, passed, commit_sha, at) VALUES (4, 1, 'cargo test', 1, 'a82f3c1', 40);",
    )?;
    super::schema::migrate(&conn)?;
    let count = |sql: &str| -> rusqlite::Result<i64> { conn.query_row(sql, [], |r| r.get(0)) };
    assert_eq!(count("SELECT count(*) FROM tasks")?, 1, "data kept");
    assert_eq!(count("SELECT count(*) FROM notes")?, 1);
    assert_eq!(
        count("SELECT count(*) FROM links WHERE confidence = 'observed' AND replaced_at IS NULL")?,
        5,
        "session→task, note→task, note→session, evidence→task, evidence→commit"
    );
    Ok(())
}

#[test]
fn accepting_a_suggestion_makes_it_declared_and_dates_the_guess() -> anyhow::Result<()> {
    use super::{Confidence, NewLink, Relation};
    let store = Store::in_memory()?;
    let task = store.create_task("Webhook retries", None)?;
    let guess = store.link(&NewLink {
        from: Entity::new(EntityKind::PullRequest, "u/250"),
        relation: Relation::Implements,
        to: Entity::new(EntityKind::Task, task.id),
        confidence: Confidence::Inferred,
        source: "gh".into(),
        reason: Some("title shares webhook retries".into()),
        at: 10,
    })?;
    let accepted = store.accept_link(guess.id, 20)?;
    assert_eq!(
        (accepted.confidence, accepted.source.as_str()),
        (Confidence::Declared, "person")
    );
    assert_eq!(
        accepted.reason.as_deref(),
        Some("accepted: title shares webhook retries")
    );
    let task_entity = Entity::new(EntityKind::Task, task.id);
    assert_eq!(store.links_of(&task_entity)?.len(), 1, "one current link");
    assert_eq!(
        store.link_history(&task_entity)?.len(),
        2,
        "the guess stays, dated"
    );
    // Rejecting dates a suggestion out, kept in history.
    store.replace_link(accepted.id, 30)?;
    assert!(store.current_links()?.is_empty());
    Ok(())
}

#[test]
fn a_captured_note_keeps_its_message_and_a_proposal_can_be_confirmed() -> anyhow::Result<()> {
    use super::Origin;
    let store = Store::in_memory()?;
    let origin = Origin {
        session: "claude:a1".into(),
        file: "/sessions/a1.jsonl".into(),
        excerpt: "map NUMBER(p,0) to BIGINT".into(),
    };
    let note = store.remember(&NewNote {
        scope: &Scope::Project,
        kind: NoteKind::Decision,
        source: NoteSource::Declared,
        text: "NUMBER(p,0) is BIGINT",
        actor: Some("claude"),
        session_id: None,
        replaces: None,
        origin: Some(&origin),
    })?;
    assert_eq!(note.origin.as_ref(), Some(&origin));
    assert_eq!(
        crate::brain::status(&note, note.at),
        crate::brain::Status::Proposed
    );
    store.confirm_note(note.id)?;
    let confirmed = store
        .note(note.id)?
        .ok_or_else(|| anyhow::anyhow!("gone"))?;
    assert_eq!(confirmed.source, NoteSource::Verified);
    assert_eq!(
        crate::brain::status(&confirmed, note.at),
        crate::brain::Status::Confirmed
    );
    Ok(())
}

#[test]
fn the_database_records_when_a_task_is_done_whoever_marks_it() -> anyhow::Result<()> {
    use crate::store::TaskStatus;
    let store = Store::in_memory()?;
    let task = store.create_task("JDBC", None)?;
    assert_eq!(task.done_at, None);
    store.set_task_status(task.id, TaskStatus::Done)?;
    let done = store.get_task(task.id)?.and_then(|t| t.done_at);
    assert!(
        done.is_some_and(|at| (at - crate::time::now()).abs() < 5),
        "{done:?}"
    );
    // Renaming touches updated_at, never done_at.
    store.rename_task(task.id, "JDBC types")?;
    assert_eq!(store.get_task(task.id)?.and_then(|t| t.done_at), done);
    store.mirror_task(task.id, "JDBC types", TaskStatus::InProgress)?;
    assert_eq!(
        store.get_task(task.id)?.and_then(|t| t.done_at),
        None,
        "reopened"
    );
    Ok(())
}

#[test]
fn a_rejected_suggestion_never_comes_back() -> anyhow::Result<()> {
    use crate::store::{Confidence, NewLink};
    let store = Store::in_memory()?;
    let guess = NewLink {
        from: Entity::new(EntityKind::Commit, "a1b2c3d"),
        relation: Relation::Implements,
        to: Entity::new(EntityKind::Task, 3),
        confidence: Confidence::Inferred,
        source: "koon:words".into(),
        reason: Some("the commit and the task share “pool”, “timeout”".into()),
        at: 10,
    };
    let first = store
        .suggest_link(&guess)?
        .ok_or_else(|| anyhow::anyhow!("suggested"))?;
    assert!(
        store.suggest_link(&guess)?.is_none(),
        "an open suggestion is not doubled"
    );
    store.reject_link(first.id, 20)?;
    assert!(
        store.suggest_link(&NewLink { at: 30, ..guess })?.is_none(),
        "rejected for good"
    );
    assert!(store.current_links()?.is_empty());
    Ok(())
}
