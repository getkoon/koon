//! Note Freshness: a note that names a file may be wrong once that file changed. Which
//! file changed, and when, comes from Git commits only — never guessed from the text or
//! from modification times.

use std::collections::BTreeMap;
use std::path::Path;

use crate::store::Note;

/// A note and the file it names that changed after it was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stale {
    pub note: i64,
    pub file: String,
}

/// The file a note names that changed since it was written, if any.
pub fn file_of(stale: &[Stale], note: i64) -> Option<&str> {
    stale
        .iter()
        .find(|s| s.note == note)
        .map(|s| s.file.as_str())
}

/// The paths a text names: `src/store.rs`, `Cargo.toml` — tokens with a slash or an
/// extension, trimmed of quotes and punctuation; URLs are not paths.
pub fn mentioned(text: &str) -> Vec<String> {
    let mut paths: Vec<String> = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| "`'\"()[]{},;:!?".contains(c)))
        .map(|w| w.trim_end_matches('.'))
        .filter(|w| !w.contains("://") && looks_like_path(w))
        .map(str::to_string)
        .collect();
    paths.dedup();
    paths
}

fn looks_like_path(word: &str) -> bool {
    let name = word.rsplit('/').next().unwrap_or(word);
    // `Cargo.toml`, not `v1.2` nor `e.g`.
    let min_stem = if word.contains('/') { 1 } else { 2 };
    let extension = name.rsplit_once('.').is_some_and(|(stem, ext)| {
        stem.len() >= min_stem
            && (1..=5).contains(&ext.len())
            && ext.starts_with(|c: char| c.is_ascii_alphabetic())
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
    });
    word.len() > 2 && (word.contains('/') || extension) && !word.starts_with('-')
}

/// The live notes whose named file was committed to after the note, given each file's
/// last commit time.
pub fn stale(notes: &[&Note], last_commit: &BTreeMap<String, i64>) -> Vec<Stale> {
    notes
        .iter()
        .filter(|n| n.superseded_at.is_none())
        .filter_map(|n| {
            let changed = mentioned(&n.text)
                .into_iter()
                .find(|p| last_commit.get(p).is_some_and(|at| *at > n.at))?;
            Some(Stale {
                note: n.id,
                file: changed,
            })
        })
        .collect()
}

/// `stale`, asking Git when each named file (that exists here) was last committed.
pub fn from_git(root: &Path, notes: &[&Note]) -> Vec<Stale> {
    let mut files: Vec<String> = notes
        .iter()
        .filter(|n| n.superseded_at.is_none())
        .flat_map(|n| mentioned(&n.text))
        .filter(|p| root.join(p).is_file())
        .collect();
    files.sort();
    files.dedup();
    // One git call for every file named, whatever their number.
    stale(notes, &crate::git::last_commits(root, &files))
}

/// What a card or a note line says about a stale note.
pub fn warning(file: &str) -> String {
    format!("may be stale — {file} changed, check before relying on it")
}

#[cfg(test)]
mod tests {
    use super::{mentioned, stale};
    use crate::store::{Note, NoteKind, NoteSource};

    fn note(id: i64, text: &str, at: i64) -> Note {
        Note {
            id,
            task_id: Some(1),
            branch: None,
            session_id: None,
            kind: NoteKind::Decision,
            source: NoteSource::Declared,
            text: text.into(),
            actor: Some("me".into()),
            at,
            supersedes: None,
            superseded_at: None,
            recalled_at: None,
            in_card: false,
            origin: None,
        }
    }

    #[test]
    fn paths_are_read_from_the_text() {
        assert_eq!(
            mentioned(
                "Keep `src/store.rs` small; see Cargo.toml. Docs at https://x.io/a.html, v1.2 e.g."
            ),
            ["src/store.rs", "Cargo.toml"]
        );
        assert!(mentioned("Use SQLite for local persistence").is_empty());
    }

    #[test]
    fn a_note_is_stale_once_its_file_is_committed_to_after_it() {
        let older = note(1, "src/store.rs owns the schema", 100);
        let newer = note(2, "src/store.rs owns the schema", 300);
        let other = note(3, "nothing named here", 100);
        let commits = [("src/store.rs".to_string(), 200)].into_iter().collect();
        assert_eq!(
            stale(&[&older, &newer, &other], &commits),
            [super::Stale {
                note: 1,
                file: "src/store.rs".to_string()
            }]
        );
    }

    #[test]
    fn freshness_comes_from_the_files_last_commit() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let git = |args: &[&str], date: &str| -> anyhow::Result<()> {
            let ok = std::process::Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@e")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@e")
                .env("GIT_COMMITTER_DATE", date)
                .env("GIT_AUTHOR_DATE", date)
                .status()?
                .success();
            anyhow::ensure!(ok, "git {args:?}");
            Ok(())
        };
        git(&["init", "-q"], "@0")?;
        std::fs::create_dir_all(dir.path().join("src"))?;
        std::fs::write(dir.path().join("src/store.rs"), "a")?;
        git(&["add", "."], "@0")?;
        git(&["commit", "-qm", "a"], "@1000 +0000")?;
        std::fs::write(dir.path().join("src/other.rs"), "b")?;
        git(&["add", "."], "@0")?;
        git(&["commit", "-qm", "b"], "@3000 +0000")?;
        std::fs::write(dir.path().join("src/store.rs"), "a2")?;
        git(&["commit", "-qam", "c"], "@1500 +0000")?;
        // One call answers for every file: its newest commit.
        let times =
            crate::git::last_commits(dir.path(), &["src/store.rs".into(), "src/other.rs".into()]);
        assert_eq!(times.get("src/store.rs"), Some(&1500));
        assert_eq!(times.get("src/other.rs"), Some(&3000));
        let before = note(1, "src/store.rs owns the schema", 500);
        let after = note(2, "src/store.rs owns the schema", 2_000);
        let missing = note(3, "src/gone.rs was split", 500);
        let named = [&before, &after, &missing];
        assert_eq!(
            super::from_git(dir.path(), &named),
            [super::Stale {
                note: 1,
                file: "src/store.rs".to_string()
            }]
        );
        Ok(())
    }
}
