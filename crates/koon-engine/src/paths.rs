//! Where local state lives. Nothing is ever written inside the user's repository.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Environment variable that overrides the data directory (used by tests).
pub const DATA_DIR_ENV: &str = "KOON_DATA_DIR";
/// Environment variable that overrides the config directory (used by tests).
pub const CONFIG_DIR_ENV: &str = "KOON_CONFIG_DIR";

/// `~/.local/share/koon` unless `KOON_DATA_DIR` is set.
pub fn data_dir() -> Result<PathBuf> {
    from_env_or_home(DATA_DIR_ENV, &[".local", "share", "koon"])
}

/// `~/.config/koon` unless `KOON_CONFIG_DIR` is set.
pub fn config_dir() -> Result<PathBuf> {
    from_env_or_home(CONFIG_DIR_ENV, &[".config", "koon"])
}

/// The product was called `koon`: its folders move to `koon` once, at the first start.
/// Nothing is overwritten — when both exist, both are left as they are. Returns what moved.
pub fn migrate_legacy(home: &Path) -> Result<Vec<PathBuf>> {
    let pairs = [
        (
            home.join(".local/share/work"),
            home.join(".local/share/koon"),
        ),
        (home.join(".config/work"), home.join(".config/koon")),
    ];
    let mut moved = Vec::new();
    for (old, new) in pairs {
        if old.is_dir() && !new.exists() {
            if let Some(parent) = new.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::rename(&old, &new)
                .with_context(|| format!("cannot move {} to {}", old.display(), new.display()))?;
            moved.push(new);
        }
    }
    Ok(moved)
}

fn from_env_or_home(var: &str, parts: &[&str]) -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os(var) {
        return Ok(PathBuf::from(dir));
    }
    let home = dirs::home_dir().context("cannot find the home directory")?;
    Ok(parts.iter().fold(home, |acc, part| acc.join(part)))
}

/// Database file of one workspace, keyed by a stable hash of its canonical path.
pub fn workspace_db(data_dir: &Path, workspace_path: &Path) -> PathBuf {
    let key = fnv1a(workspace_path.to_string_lossy().as_bytes());
    data_dir
        .join("workspaces")
        .join(format!("{key:016x}.sqlite"))
}

/// The registry of known workspaces (recent projects).
pub fn registry_db(data_dir: &Path) -> PathBuf {
    data_dir.join("registry.sqlite")
}

/// Stable 64-bit fingerprint of some bytes.
pub fn fingerprint(bytes: &[u8]) -> u64 {
    fnv1a(bytes)
}

/// FNV-1a 64-bit: stable across Rust versions, unlike `DefaultHasher`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// The log of errors (details of what notices summed up), in the data directory.
pub fn log_file(data_dir: &Path) -> PathBuf {
    data_dir.join("koon.log")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{fnv1a, workspace_db};

    #[test]
    fn hash_is_stable() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn two_workspaces_get_two_files() {
        let data = Path::new("/data");
        let a = workspace_db(data, Path::new("/code/a"));
        let b = workspace_db(data, Path::new("/code/b"));
        assert_ne!(a, b);
        assert!(a.starts_with("/data/workspaces"));
    }

    #[test]
    fn the_old_work_folders_move_to_koon_once_and_never_overwrite() -> anyhow::Result<()> {
        let home = tempfile::tempdir()?;
        let old = home.path().join(".local/share/work");
        std::fs::create_dir_all(old.join("workspaces"))?;
        std::fs::write(old.join("registry.sqlite"), b"old")?;
        std::fs::create_dir_all(home.path().join(".config/work"))?;
        let moved = super::migrate_legacy(home.path())?;
        assert_eq!(moved.len(), 2);
        assert_eq!(
            std::fs::read(home.path().join(".local/share/koon/registry.sqlite"))?,
            b"old"
        );
        assert!(!old.exists());
        // Both present: nothing is touched.
        std::fs::create_dir_all(&old)?;
        assert!(super::migrate_legacy(home.path())?.is_empty());
        assert!(old.exists());
        Ok(())
    }
}
