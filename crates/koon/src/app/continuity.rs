//! Cross-Agent Context and Context Diff: switching agent keeps the context — the last
//! exchanges quoted as they were, never summarised by a model — and resuming says what
//! changed since, from observed facts only (Git, notes, evidence).

use super::Data;
use koon_adapters::history::{Exchange, Speaker};
use koon_engine::store::{NoteKind, NoteSource};

/// How many of the last exchanges are quoted to the next agent.
pub const EXCHANGES: usize = 6;

/// The longest piece of one exchange quoted to the next agent.
const QUOTE_CELLS: usize = 400;

/// What the next agent is told when it continues another one's work.
pub fn continue_prompt(
    from: &str,
    title: &str,
    exchanges: &[Exchange],
    stat: Option<&str>,
) -> String {
    let mut out = format!(
        "Continue the work of a {from} session, \"{title}\". Its last exchanges, quoted as they were:\n"
    );
    if exchanges.is_empty() {
        out.push_str("\n(no exchange could be read from its conversation)\n");
    }
    for e in exchanges {
        let who = match e.speaker {
            Speaker::You => "you",
            Speaker::Agent => from,
        };
        out.push_str(&format!(
            "\n> {who}: {}",
            koon_engine::fit::line(&e.text, QUOTE_CELLS)
        ));
    }
    // Said as it is: when Git cannot tell, the next agent is told so.
    let stat = stat.unwrap_or("unknown (git could not say: check git status)");
    out.push_str(&format!(
        "\n\nCurrent changes: {stat}.\nRead the code before acting on any of this."
    ));
    out
}

/// What changed since `since` (a session's last activity), from facts koon observed:
/// commits on the branch, decisions and dead ends written, and the checks' turn.
pub fn since(data: &Data, task_id: Option<i64>, since: i64) -> Vec<String> {
    let mut facts = Vec::new();
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    let commits = data
        .branch_commits
        .iter()
        .filter(|(_, at, _)| *at > since)
        .count();
    if commits > 0 {
        facts.push(plural(commits, "commit"));
    }
    let notes: Vec<_> = data
        .project_notes
        .iter()
        .chain(task_id.into_iter().flat_map(|id| data.notes_of(id)))
        .filter(|n| n.at > since && n.superseded_at.is_none())
        .collect();
    for (kind, word) in [
        (NoteKind::Decision, "decision"),
        (NoteKind::DeadEnd, "dead end"),
    ] {
        let n = notes.iter().filter(|x| x.kind == kind).count();
        if n > 0 {
            facts.push(plural(n, word));
        }
    }
    if let Some(turn) = task_id.and_then(|id| checks_turn(data, id, since)) {
        facts.push(turn);
    }
    facts
}

/// `tests now failing` / `tests now passing` when the checks changed side since then.
fn checks_turn(data: &Data, task_id: i64, since: i64) -> Option<String> {
    let runs: Vec<_> = data
        .evidence_of(task_id)
        .filter(|e| e.source != NoteSource::Declared)
        .collect();
    let latest = |after: bool| {
        runs.iter()
            .filter(|e| (e.at > since) == after)
            .max_by_key(|e| (e.at, e.id))
            .map(|e| e.passed)
    };
    match (latest(false), latest(true)?) {
        (Some(true) | None, false) => Some("checks now failing".into()),
        (Some(false), true) => Some("checks now passing".into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{continue_prompt, since};
    use crate::app::Data;
    use koon_adapters::history::{Exchange, Speaker};
    use koon_engine::store::{Note, NoteKind, NoteSource};

    #[test]
    fn the_next_agent_gets_quotes_and_the_diff_stat_never_a_summary() {
        let exchanges = [
            Exchange {
                speaker: Speaker::You,
                text: "Map NUMBER(p,0)?".into(),
            },
            Exchange {
                speaker: Speaker::Agent,
                text: "To BIGINT; DECIMAL otherwise.".into(),
            },
        ];
        let text = continue_prompt(
            "Claude Code",
            "JDBC types",
            &exchanges,
            Some("2 files changed, 9 insertions(+)"),
        );
        assert!(text.contains("> you: Map NUMBER(p,0)?"), "{text}");
        assert!(
            text.contains("> Claude Code: To BIGINT; DECIMAL otherwise."),
            "{text}"
        );
        assert!(
            text.contains("Current changes: 2 files changed, 9 insertions(+)."),
            "{text}"
        );
        assert!(text.contains("quoted as they were"));
    }

    fn note(id: i64, kind: NoteKind, at: i64) -> Note {
        Note {
            id,
            task_id: None,
            branch: None,
            session_id: None,
            kind,
            source: NoteSource::Declared,
            text: "x".into(),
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
    fn resuming_says_what_changed_from_facts() {
        let data = Data {
            branch_commits: vec![
                ("a".into(), 200, "x".into()),
                ("b".into(), 300, "y".into()),
                ("c".into(), 50, "z".into()),
            ],
            project_notes: vec![
                note(1, NoteKind::Decision, 250),
                note(2, NoteKind::Decision, 10),
                note(3, NoteKind::DeadEnd, 260),
            ],
            ..Data::default()
        };
        assert_eq!(
            since(&data, None, 100),
            ["2 commits", "1 decision", "1 dead end"]
        );
        assert!(since(&data, None, 1_000).is_empty(), "nothing since");
    }
}

#[cfg(test)]
mod stat_tests {
    #[test]
    fn new_files_count_and_a_git_failure_is_said() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        assert_eq!(
            koon_engine::git::working_stat(dir.path()),
            None,
            "not a repository"
        );
        let prompt = super::continue_prompt("Codex", "x", &[], None);
        assert!(prompt.contains("Current changes: unknown"), "{prompt}");
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(["-c", "user.email=t@t", "-c", "user.name=t"])
                .args(args)
                .current_dir(dir.path())
                .output()
        };
        git(&["init", "-q"])?;
        git(&["commit", "-q", "--allow-empty", "-m", "init"])?;
        std::fs::write(dir.path().join("new.rs"), "fn main() {}")?;
        assert_eq!(
            koon_engine::git::working_stat(dir.path()).as_deref(),
            Some("1 new file(s) not tracked yet")
        );
        Ok(())
    }
}

#[cfg(test)]
mod turn_tests {
    use crate::app::Data;
    use koon_engine::store::{Evidence, NoteSource};

    fn run(id: i64, passed: bool, at: i64) -> Evidence {
        Evidence {
            id,
            task_id: Some(3),
            branch: None,
            label: "tests".into(),
            passed,
            commit_sha: None,
            fingerprint: None,
            at,
            source: NoteSource::Verified,
            duration_ms: None,
            counts: None,
            output: None,
            exit_code: None,
        }
    }

    #[test]
    fn resuming_says_when_the_checks_turned_either_way() {
        let failing = Data {
            evidence: vec![run(1, true, 50), run(2, false, 200)],
            ..Data::default()
        };
        assert_eq!(super::since(&failing, Some(3), 100), ["checks now failing"]);
        let passing = Data {
            evidence: vec![run(1, false, 50), run(2, true, 200)],
            ..Data::default()
        };
        assert_eq!(super::since(&passing, Some(3), 100), ["checks now passing"]);
        let same = Data {
            evidence: vec![run(1, true, 50), run(2, true, 200)],
            ..Data::default()
        };
        assert!(
            super::since(&same, Some(3), 100).is_empty(),
            "no turn, nothing said"
        );
    }
}
