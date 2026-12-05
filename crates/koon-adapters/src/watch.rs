//! What live agents are doing, from their own transcripts: Stuck Detection (an agent
//! going in circles) and Conflict Detection (two sessions writing the same files).
//! koon only reports: it never sends a key to an agent, never stops or merges anything.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::activity::{Activity, Step};

/// The last tool calls looked at for a loop.
pub const WINDOW: usize = 12;
/// The same call (tool and target) this many times in the window…
pub const REPEATS: usize = 4;
/// …with at least this many errors in the window, is a loop.
pub const REPEAT_ERRORS: usize = 2;
/// Or this many errors among the last `ERROR_WINDOW` steps, whatever the calls.
pub const ERRORS: usize = 4;
pub const ERROR_WINDOW: usize = 8;

/// An agent going in circles, with what shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loop {
    pub evidence: String,
}

/// Whether the end of a session looks like a loop (thresholds above, documented in
/// docs/agent-data.md).
pub fn stuck(activity: &Activity) -> Option<Loop> {
    let steps: Vec<&Step> = activity
        .events
        .iter()
        .map(|e| &e.step)
        .filter(|s| matches!(s, Step::Tool { .. } | Step::Error { .. }))
        .collect();
    let window: Vec<&&Step> = steps.iter().rev().take(WINDOW * 2).collect();
    let errors = window
        .iter()
        .filter(|s| matches!(s, Step::Error { .. }))
        .count();
    let mut calls: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for step in window
        .iter()
        .filter(|s| matches!(s, Step::Tool { .. }))
        .take(WINDOW)
    {
        if let Step::Tool { name, target } = step {
            *calls
                .entry((name.as_str(), target.as_deref().unwrap_or("")))
                .or_default() += 1;
        }
    }
    let repeated = calls
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .filter(|(_, count)| *count >= REPEATS && errors >= REPEAT_ERRORS);
    if let Some(((name, target), count)) = repeated {
        return Some(Loop {
            evidence: format!(
                "{name} {} {count}× in the last {WINDOW} calls, {errors} errors",
                koon_engine::fit::line(target, 60)
            ),
        });
    }
    let recent_errors = steps
        .iter()
        .rev()
        .take(ERROR_WINDOW)
        .filter(|s| matches!(s, Step::Error { .. }))
        .count();
    (recent_errors >= ERRORS).then(|| {
        let last = steps.iter().rev().find_map(|s| match s {
            Step::Error { text } => Some(text.as_str()),
            _ => None,
        });
        Loop {
            evidence: format!(
                "{recent_errors} errors in the last {ERROR_WINDOW} steps, last: {}",
                last.unwrap_or_default()
            ),
        }
    })
}

/// A live session as conflict detection sees it.
pub struct Writer<'a> {
    pub name: &'a str,
    pub cwd: &'a Path,
    pub files: &'a [String],
}

/// Files written by two live sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The file, relative to the sessions' folders when it lies inside them.
    pub file: String,
    /// `name (folder)` of each session writing it.
    pub sessions: Vec<String>,
}

/// A file as written by a session, keyed relative to its folder: two worktrees of the
/// same repository writing `src/a.rs` conflict at merge time.
fn key(cwd: &Path, file: &str) -> String {
    let path = PathBuf::from(file);
    let absolute = if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    };
    absolute.strip_prefix(cwd).map_or_else(
        |_| absolute.display().to_string(),
        |r| r.display().to_string(),
    )
}

pub fn conflicts(writers: &[Writer<'_>]) -> Vec<Conflict> {
    let mut by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for w in writers {
        let mut seen = std::collections::BTreeSet::new();
        for file in w.files.iter().map(|f| key(w.cwd, f)) {
            if seen.insert(file.clone()) {
                by_file
                    .entry(file)
                    .or_default()
                    .push(format!("{} ({})", w.name, w.cwd.display()));
            }
        }
    }
    by_file
        .into_iter()
        .filter(|(_, sessions)| sessions.len() > 1)
        .map(|(file, sessions)| Conflict { file, sessions })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Event;

    fn tool(target: &str) -> Event {
        Event {
            at: None,
            step: Step::Tool {
                name: "Bash".into(),
                target: Some(target.into()),
            },
        }
    }

    fn error() -> Event {
        Event {
            at: None,
            step: Step::Error {
                text: "error[E0425]".into(),
            },
        }
    }

    fn of(events: Vec<Event>) -> Activity {
        Activity {
            events,
            ..Activity::default()
        }
    }

    #[test]
    fn the_same_failing_call_again_and_again_is_a_loop() {
        let events = (0..4).flat_map(|_| [tool("cargo test"), error()]).collect();
        let found = stuck(&of(events));
        assert!(
            found.is_some_and(|l| l.evidence.contains("cargo test") && l.evidence.contains("4×"))
        );
    }

    #[test]
    fn running_the_tests_often_while_they_pass_is_not_a_loop() {
        let events = (0..6)
            .flat_map(|i| [tool("cargo test"), tool(&format!("edit {i}"))])
            .collect();
        assert_eq!(stuck(&of(events)), None);
    }

    #[test]
    fn many_errors_in_a_row_are_a_loop_whatever_the_calls() {
        let events = (0..4)
            .flat_map(|i| [tool(&format!("try {i}")), error()])
            .collect();
        assert!(stuck(&of(events)).is_some_and(|l| l.evidence.contains("4 errors")));
    }

    #[test]
    fn two_worktrees_writing_the_same_file_conflict_and_both_are_named() {
        let a = vec![
            "/w/one/src/pool.rs".to_string(),
            "/w/one/README.md".to_string(),
        ];
        let b = vec!["src/pool.rs".to_string()];
        let c = vec!["src/other.rs".to_string()];
        let found = conflicts(&[
            Writer {
                name: "claude “pool”",
                cwd: Path::new("/w/one"),
                files: &a,
            },
            Writer {
                name: "codex “retry”",
                cwd: Path::new("/w/two"),
                files: &b,
            },
            Writer {
                name: "claude “docs”",
                cwd: Path::new("/w/three"),
                files: &c,
            },
        ]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "src/pool.rs");
        assert_eq!(
            found[0].sessions,
            ["claude “pool” (/w/one)", "codex “retry” (/w/two)"]
        );
    }
}
