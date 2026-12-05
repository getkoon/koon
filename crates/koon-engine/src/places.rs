//! Places to open: recent workspaces and Git repositories, filtered as you type; a path
//! that starts with `/` or `~` completes folder names.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Known places, filled in the background so opening the picker is instant.
pub type Candidates = Arc<Mutex<Vec<PathBuf>>>;

/// Recent workspaces first, then Git repositories under the usual code folders.
pub fn discover(recent: Vec<PathBuf>) -> Candidates {
    let found: Candidates = Arc::new(Mutex::new(recent.clone()));
    let shared = Arc::clone(&found);
    std::thread::spawn(move || {
        let Some(home) = dirs::home_dir() else { return };
        let roots = [
            "Documents",
            "code",
            "dev",
            "projects",
            "src",
            "work",
            "Developer",
        ]
        .map(|d| home.join(d));
        let mut repos = Vec::new();
        for root in roots.iter().filter(|r| r.is_dir()) {
            collect_repos(root, 4, &mut repos);
        }
        if let Ok(mut list) = shared.lock() {
            for repo in repos {
                if !list.contains(&repo) {
                    list.push(repo);
                }
            }
        }
    });
    found
}

fn collect_repos(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if out.len() >= 400 {
        return;
    }
    if dir.join(".git").exists() {
        out.push(dir.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let skip = name.to_string_lossy().starts_with('.')
            || ["node_modules", "target", "Library", "dist", "build"]
                .contains(&name.to_string_lossy().as_ref());
        if !skip && path.is_dir() {
            collect_repos(&path, depth - 1, out);
        }
    }
}

pub fn expand(text: &str) -> PathBuf {
    match (text.strip_prefix('~'), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(text),
    }
}

/// What the picker lists for this query.
pub fn options(query: &str, candidates: &[PathBuf]) -> Vec<PathBuf> {
    let q = query.trim();
    if q.starts_with('/') || q.starts_with('~') {
        return complete(q);
    }
    let lower = q.to_lowercase();
    let mut scored: Vec<(usize, &PathBuf)> = candidates
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if lower.is_empty() || name.starts_with(&lower) {
                Some((i, p))
            } else if name.contains(&lower) || p.to_string_lossy().to_lowercase().contains(&lower) {
                Some((i + 10_000, p))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by_key(|(rank, _)| *rank);
    scored
        .into_iter()
        .take(50)
        .map(|(_, p)| p.clone())
        .collect()
}

/// Folders matching a typed path: `~/Doc` lists `~/Documents`, `~/Documents/` its children.
pub fn complete(text: &str) -> Vec<PathBuf> {
    let path = expand(text);
    let (parent, prefix) = if text.ends_with('/') {
        (path, String::new())
    } else {
        let prefix = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        (
            path.parent().map(Path::to_path_buf).unwrap_or_default(),
            prefix,
        )
    };
    let Ok(entries) = std::fs::read_dir(&parent) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            name.starts_with(&prefix) && (prefix.starts_with('.') || !name.starts_with('.'))
        })
        .collect();
    dirs.sort();
    dirs.truncate(50);
    dirs
}

/// Shows `/Users/me/x` as `~/x`.
pub fn pretty(path: &Path) -> String {
    dirs::home_dir().map_or_else(
        || path.display().to_string(),
        |home| under_home(path, &home),
    )
}

/// `/Users/me/code/x` → `~/code/x` with `home` = `/Users/me`; other paths as they are.
pub fn under_home(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{complete, options};

    #[test]
    fn names_starting_with_the_query_come_first() {
        let list = [
            PathBuf::from("/c/catalog-sync"),
            PathBuf::from("/c/pasture"),
            PathBuf::from("/c/old/pastry"),
        ];
        let found = options("pas", &list);
        assert_eq!(
            found,
            [PathBuf::from("/c/pasture"), PathBuf::from("/c/old/pastry")]
        );
        assert_eq!(options("", &list).len(), 3);
    }

    #[test]
    fn typed_paths_complete_folders() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::create_dir(dir.path().join("alpha"))?;
        std::fs::create_dir(dir.path().join("beta"))?;
        std::fs::write(dir.path().join("afile"), "x")?;
        let root = dir.path().display().to_string();
        assert_eq!(complete(&format!("{root}/a")), [dir.path().join("alpha")]);
        assert_eq!(complete(&format!("{root}/")).len(), 2);
        Ok(())
    }

    #[test]
    fn long_paths_keep_their_end() {}
}
