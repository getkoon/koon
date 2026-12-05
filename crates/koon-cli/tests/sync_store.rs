//! A background sync result reaches the local cache; a failure keeps the cache.

use std::sync::mpsc;

use koon::context::Context;
use koon::store::TaskStatus;
use koon::trackers::sync::SyncResult;
use koon::trackers::{Issue, Provider};

fn issue(key: &str) -> Issue {
    Issue {
        provider: Provider::Linear,
        key: key.into(),
        title: format!("Title {key}"),
        status: "In Progress".into(),
        category: TaskStatus::InProgress,
        priority: None,
        url: None,
        updated_at: None,
        blocked_by: Vec::new(),
    }
}

#[test]
fn results_are_stored_and_failures_keep_the_last_copy() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    // Built by hand, in memory: nothing touches the real data or config folders.
    let mut ctx = Context {
        settings: koon::settings::Settings::default(),
        workspace: koon::workspace::Workspace::detect(dir.path())?,
        store: koon::store::Store::in_memory()?,
        registry: koon::store::Registry::in_memory()?,
        notices: Vec::new(),
        first_time: false,
        sync_rx: None,
        delivery_rx: None,
        delivery_due: None,
        delivery_failures: 0,
        syncing: Vec::new(),
        backlog: None,
    };

    let (tx, rx) = mpsc::channel();
    tx.send(SyncResult {
        provider: Provider::Linear,
        result: Ok(vec![issue("ORB-1"), issue("ORB-2")]),
    })?;
    drop(tx);
    ctx.sync_rx = Some(rx);
    ctx.syncing = vec![Provider::Linear];
    let errors = ctx.collect_sync();
    assert_eq!(errors, Some(Vec::new()), "success is quiet");
    assert!(ctx.sync_rx.is_none() && ctx.syncing.is_empty());
    assert_eq!(ctx.store.issues()?.len(), 2);

    let (tx, rx) = mpsc::channel();
    tx.send(SyncResult {
        provider: Provider::Linear,
        result: Err("Linear answered 503".into()),
    })?;
    drop(tx);
    ctx.sync_rx = Some(rx);
    let errors = ctx.collect_sync();
    assert_eq!(errors, Some(vec!["Linear answered 503".to_string()]));
    assert_eq!(ctx.store.issues()?.len(), 2, "the local copy is kept");
    let state = ctx.store.sync_states()?;
    assert!(state[0].last_ok_at.is_some() && state[0].last_error.is_some());
    Ok(())
}
