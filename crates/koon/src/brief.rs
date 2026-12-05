//! Morning Brief: what changed since the person last worked here, line by line, each
//! from an observed fact with its source and the command that opens it. Nothing is
//! generated or summarised.

use crate::app::Data;
use koon_engine::store::{Checkpoint, NoteKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub at: i64,
    pub what: String,
    /// Where the fact comes from: `git`, `memory`, `checks`, `checkpoint`, `github`.
    pub source: &'static str,
    /// The command that opens the object.
    pub open: String,
    /// The task the fact belongs to, when it belongs to one.
    pub task: Option<i64>,
}

/// A gap without any session longer than this ends a sitting: the brief starts after it.
pub const SITTING_GAP: i64 = 3 * 3_600;

/// The time the brief starts from: the last time a session of this workspace was seen
/// before `now` minus `quiet` seconds (the person's previous sitting), else a day ago.
pub fn since(data: &Data, now: i64, quiet: i64) -> i64 {
    data.sessions
        .iter()
        .map(|s| s.last_seen_at)
        .filter(|at| *at < now - quiet)
        .max()
        .unwrap_or(now - 86_400)
}

/// Everything observed after `since`, newest first.
pub fn items(data: &Data, checkpoints: &[Checkpoint], since: i64) -> Vec<Item> {
    let task_key =
        |id: Option<i64>| id.map_or_else(|| "project".to_string(), |id| format!("T-{id}"));
    let mut out: Vec<Item> = Vec::new();
    for (sha, at, subject) in data.branch_commits.iter().filter(|(_, at, _)| *at > since) {
        let short = sha.get(..7).unwrap_or(sha);
        out.push(Item {
            at: *at,
            what: format!("commit {short} {subject}"),
            source: "git",
            open: format!("git show {short}"),
            task: None,
        });
    }
    for n in data
        .notes
        .iter()
        .chain(&data.branch_notes)
        .chain(&data.project_notes)
        .filter(|n| n.at > since && n.superseded_at.is_none())
    {
        if !matches!(
            n.kind,
            NoteKind::Decision | NoteKind::DeadEnd | NoteKind::Next
        ) {
            continue;
        }
        let key = task_key(n.task_id);
        let what = format!(
            "{} on {key}: {}",
            n.kind.as_str().replace('_', " "),
            koon_engine::fit::line(&n.text, 80)
        );
        let open = n.task_id.map_or_else(
            || "koon memory".to_string(),
            |id| format!("koon memory T-{id}"),
        );
        out.push(Item {
            at: n.at,
            what,
            source: "memory",
            open,
            task: n.task_id,
        });
    }
    for e in data.evidence.iter().filter(|e| e.at > since) {
        let mark = if e.passed { "passed" } else { "failed" };
        let open = format!("koon task show {}", task_key(e.task_id));
        out.push(Item {
            at: e.at,
            what: format!("{} {mark} on {}", e.label, task_key(e.task_id)),
            source: "checks",
            open,
            task: e.task_id,
        });
    }
    for c in checkpoints.iter().filter(|c| c.at > since) {
        let what = format!(
            "S-{} ended a turn: {} file(s) written, {} error(s)",
            c.session_id,
            c.files.len(),
            c.errors
        );
        out.push(Item {
            at: c.at,
            what,
            source: "checkpoint",
            open: format!("koon task show {}", task_key(c.task_id)),
            task: c.task_id,
        });
    }
    for pr in &data.pull_requests {
        if let Some(at) = pr.merged_at.filter(|at| *at > since) {
            out.push(Item {
                at,
                what: format!("PR #{} merged: {}", pr.number, pr.title),
                source: "github",
                open: pr.url.clone(),
                task: None,
            });
        }
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.at));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_engine::store::{Note, NoteSource};

    fn note(at: i64, kind: NoteKind) -> Note {
        Note {
            id: at,
            task_id: Some(3),
            branch: None,
            session_id: None,
            kind,
            source: NoteSource::Declared,
            text: "Keep the pool".into(),
            actor: None,
            at,
            supersedes: None,
            superseded_at: None,
            recalled_at: None,
            in_card: false,
            origin: None,
        }
    }

    #[test]
    fn only_what_happened_since_with_its_source_and_how_to_open_it() {
        let data = Data {
            branch_commits: vec![
                ("abcdef123".into(), 50, "fix pool".into()),
                ("0000000".into(), 5, "old".into()),
            ],
            notes: vec![
                note(60, NoteKind::Decision),
                note(70, NoteKind::Note),
                note(1, NoteKind::DeadEnd),
            ],
            ..Data::default()
        };
        let brief = items(&data, &[], 10);
        let lines: Vec<(&str, &str, &str)> = brief
            .iter()
            .map(|i| (i.what.as_str(), i.source, i.open.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                (
                    "decision on T-3: Keep the pool",
                    "memory",
                    "koon memory T-3"
                ),
                ("commit abcdef1 fix pool", "git", "git show abcdef1"),
            ],
            "newest first, plain notes and old facts left out"
        );
    }

    #[test]
    fn the_brief_starts_at_the_previous_sitting() {
        let data = Data::default();
        assert_eq!(
            since(&data, 100_000, 3_600),
            100_000 - 86_400,
            "a day back when no session"
        );
    }
}
