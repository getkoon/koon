//! Sessions waiting for the person in every known project: each workspace database
//! holds what the hooks recorded there. Databases are only read, never created.

use std::path::{Path, PathBuf};

use koon_engine::store::{Store, Waiting};

/// Waiting sessions of these workspaces, oldest first. A database that cannot be read
/// as is (older schema, locked) is skipped: its sessions show at the next scan, and the
/// workspace's own `koon` will migrate it.
pub fn gather(data_dir: &Path, workspaces: &[PathBuf]) -> Vec<Waiting> {
    let mut all: Vec<Waiting> = workspaces
        .iter()
        .map(|root| koon_engine::paths::workspace_db(data_dir, root))
        .filter(|db| db.is_file())
        .filter_map(|db| Store::open_read_only(&db).ok())
        .filter_map(|store| store.waiting().ok())
        .flatten()
        .collect();
    all.sort_by_key(|w| w.at);
    all
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::gather;
    use koon_engine::store::{NewSession, Reason, Store};

    #[test]
    fn waiting_sessions_of_every_project_without_creating_databases() -> anyhow::Result<()> {
        let data = tempfile::tempdir()?;
        let (a, b, unknown) = (
            PathBuf::from("/code/a"),
            PathBuf::from("/code/b"),
            PathBuf::from("/code/c"),
        );
        for (root, native, reason) in [(&a, "n-a", Reason::Permission), (&b, "n-b", Reason::Idle)] {
            let (store, _) = Store::open(&koon_engine::paths::workspace_db(data.path(), root))?;
            let id = store
                .create_session(&NewSession {
                    agent: "claude",
                    title: "t",
                    task_id: None,
                    pid: None,
                    native_ref: Some(native),
                })?
                .id;
            store.set_attention(id, reason, None)?;
        }
        let waiting = gather(data.path(), &[a, b, unknown.clone()]);
        assert_eq!(waiting.len(), 2);
        assert!(
            !koon_engine::paths::workspace_db(data.path(), &unknown).exists(),
            "no database created"
        );
        Ok(())
    }
}
