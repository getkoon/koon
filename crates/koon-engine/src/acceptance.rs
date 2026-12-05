//! Acceptance criteria and the Definition of Done: what a ticket says "done" means, next
//! to the evidence. Criteria are read from a Backlog.md task file or a ticket's
//! description (a Markdown checklist); the project's Definition of Done is its checks —
//! each must pass on the code as it is.

use crate::checks::Check;
use crate::store::{Evidence, NoteSource};

/// One acceptance criterion, as its source writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Criterion {
    pub text: String,
    /// Checked in its source (`- [x]`).
    pub checked: bool,
}

/// The heading of Backlog.md's criteria section.
const SECTION: &str = "## Acceptance Criteria";

/// Criteria of a Backlog.md task file: the checklist under "## Acceptance Criteria".
pub fn from_backlog(file: &str) -> Vec<Criterion> {
    let Some(start) = file.find(SECTION) else {
        return Vec::new();
    };
    let section = &file[start + SECTION.len()..];
    let end = section.find("\n## ").unwrap_or(section.len());
    checklist(&section[..end])
}

/// Every `- [ ]` / `- [x]` line of a text (a ticket's description), `#1` numbers dropped.
pub fn checklist(text: &str) -> Vec<Criterion> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim_start().strip_prefix(['-', '*'])?.trim_start();
            let (checked, rest) = if let Some(rest) = line.strip_prefix("[ ]") {
                (false, rest)
            } else {
                (
                    true,
                    line.strip_prefix("[x]")
                        .or_else(|| line.strip_prefix("[X]"))?,
                )
            };
            let rest = rest.trim();
            // Backlog.md numbers its criteria: `#1 Text`.
            let rest = match rest.strip_prefix('#') {
                Some(numbered) => numbered
                    .trim_start_matches(|c: char| c.is_ascii_digit())
                    .trim(),
                None => rest,
            };
            (!rest.is_empty()).then(|| Criterion {
                text: rest.to_string(),
                checked,
            })
        })
        .collect()
}

/// Where a check stands on a task, from its latest evidence koon ran or saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Passing,
    Failing,
    Stale,
    NotRun,
}

impl CheckState {
    pub fn word(self) -> &'static str {
        match self {
            Self::Passing => "passing",
            Self::Failing => "failing",
            Self::Stale => "stale",
            Self::NotRun => "not run",
        }
    }
}

/// The state of the check named `name`, from `evidence` (newest first).
pub fn check_state(name: &str, evidence: &[&Evidence], code: Option<(&str, &str)>) -> CheckState {
    let latest = evidence
        .iter()
        .filter(|e| e.label == name && e.source != NoteSource::Declared)
        .max_by_key(|e| (e.at, e.id));
    match latest {
        None => CheckState::NotRun,
        Some(e) if !crate::memory::is_fresh(e, code) => CheckState::Stale,
        Some(e) if e.passed => CheckState::Passing,
        Some(_) => CheckState::Failing,
    }
}

/// The Definition of Done items not met: every project check must pass on the current
/// code. Each gap says which check and why (`Lint failing`).
pub fn done_gaps(
    checks: &[Check],
    evidence: &[&Evidence],
    code: Option<(&str, &str)>,
) -> Vec<String> {
    checks
        .iter()
        .filter_map(|c| match check_state(&c.name, evidence, code) {
            CheckState::Passing => None,
            state => Some(format!("{} {}", c.name, state.word())),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{CheckState, Criterion, check_state, checklist, done_gaps, from_backlog};
    use crate::checks::{Check, Kind};
    use crate::store::{Evidence, NoteSource};

    const FILE: &str = "---\nid: TASK-61\n---\n## Description\n- [ ] not a criterion\n\n\
        ## Acceptance Criteria\n<!-- AC:BEGIN -->\n- [x] #1 Running Verify records evidence\n\
        - [ ] #2 Results appear live in a pane\n<!-- AC:END -->\n\n## Definition of Done\n- [ ] #1 docs\n";

    fn evidence(id: i64, label: &str, passed: bool, fp: &str, source: NoteSource) -> Evidence {
        Evidence {
            id,
            task_id: Some(3),
            branch: None,
            label: label.into(),
            passed,
            commit_sha: Some("a82f3c1".into()),
            fingerprint: Some(fp.into()),
            at: id,
            source,
            duration_ms: None,
            counts: None,
            output: None,
            exit_code: None,
        }
    }

    #[test]
    fn backlog_criteria_are_read_from_their_section_only() {
        assert_eq!(
            from_backlog(FILE),
            [
                Criterion {
                    text: "Running Verify records evidence".into(),
                    checked: true
                },
                Criterion {
                    text: "Results appear live in a pane".into(),
                    checked: false
                },
            ]
        );
        assert!(from_backlog("## Description\nnothing").is_empty());
    }

    #[test]
    fn a_tickets_description_checklist_is_read() {
        let text = "Steps:\n* [ ] Map NUMBER(p,s)\n- [X] Keep the JDBC abstraction\n- plain bullet";
        let found = checklist(text);
        assert_eq!(found.len(), 2);
        assert!(found[1].checked && !found[0].checked);
    }

    #[test]
    fn a_checks_state_comes_from_its_latest_proof_never_from_a_claim() {
        let code = Some(("a82f3c1", "fp1"));
        let list = [
            evidence(1, "Unit tests", false, "fp1", NoteSource::Verified),
            evidence(2, "Unit tests", true, "fp1", NoteSource::Verified),
            evidence(3, "Lint", true, "fp1", NoteSource::Declared),
            evidence(4, "Build", true, "fp0", NoteSource::Observed),
        ];
        let refs: Vec<&Evidence> = list.iter().collect();
        assert_eq!(check_state("Unit tests", &refs, code), CheckState::Passing);
        assert_eq!(
            check_state("Lint", &refs, code),
            CheckState::NotRun,
            "said, not run"
        );
        assert_eq!(check_state("Build", &refs, code), CheckState::Stale);
    }

    #[test]
    fn done_gaps_list_each_check_not_passing_with_why() {
        let checks = [
            Check::new("Build", "cargo build", Kind::Build),
            Check::new("Unit tests", "cargo test", Kind::Test),
            Check::new("Lint", "cargo clippy", Kind::Lint),
        ];
        let list = [
            evidence(1, "Build", true, "fp1", NoteSource::Verified),
            evidence(2, "Unit tests", false, "fp1", NoteSource::Verified),
        ];
        let refs: Vec<&Evidence> = list.iter().collect();
        assert_eq!(
            done_gaps(&checks, &refs, Some(("a82f3c1", "fp1"))),
            ["Unit tests failing", "Lint not run"]
        );
    }
}
