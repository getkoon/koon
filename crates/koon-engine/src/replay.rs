//! Work Replay: a task's steps in order, each from an observed fact, with the command
//! that opens its object as it was then; and where a check that passed started failing
//! (the commits in between are the suspects of the regression).

use crate::store::{Checkpoint, Evidence, Note, Session};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub at: i64,
    pub what: String,
    pub source: &'static str,
    /// Opens the object at that moment.
    pub open: String,
}

/// Everything known about a task's work, in order.
pub struct Facts<'a> {
    pub sessions: &'a [Session],
    pub checkpoints: &'a [Checkpoint],
    pub notes: &'a [Note],
    pub evidence: &'a [Evidence],
}

fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

pub fn steps(facts: &Facts<'_>) -> Vec<Step> {
    let mut out = Vec::new();
    for s in facts.sessions {
        let what = format!("{} {} started ({})", s.key(), s.title, s.agent);
        out.push(Step {
            at: s.created_at,
            what,
            source: "session",
            open: format!("koon session resume {}", s.key()),
        });
    }
    for c in facts.checkpoints {
        let files = if c.files.is_empty() {
            "no file".to_string()
        } else {
            c.files.join(", ")
        };
        let head = c.head.as_deref().map(short);
        let what = format!(
            "S-{} ended a turn: {files}, {} error(s)",
            c.session_id, c.errors
        );
        let open = head.map_or_else(|| "git log".to_string(), |h| format!("git show --stat {h}"));
        out.push(Step {
            at: c.at,
            what,
            source: "checkpoint",
            open,
        });
    }
    for n in facts.notes.iter().filter(|n| n.superseded_at.is_none()) {
        let what = format!(
            "{}: {}",
            n.kind.as_str().replace('_', " "),
            crate::fit::line(&n.text, 80)
        );
        out.push(Step {
            at: n.at,
            what,
            source: "memory",
            open: format!("koon memory --json | note #{}", n.id),
        });
    }
    for e in facts.evidence {
        let mark = if e.passed { "passed" } else { "failed" };
        let head = e.commit_sha.as_deref().map(short);
        let what = format!(
            "{} {mark}{}",
            e.label,
            head.map_or_else(String::new, |h| format!(" at {h}"))
        );
        let open = head.map_or_else(
            || "koon checks".to_string(),
            |h| format!("git checkout {h}"),
        );
        out.push(Step {
            at: e.at,
            what,
            source: "checks",
            open,
        });
    }
    out.sort_by_key(|s| s.at);
    out
}

/// A check that passed and then failed: the last passing commit and the first failing one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regression {
    pub label: String,
    pub good: String,
    pub bad: String,
}

impl Regression {
    /// The commits that came in between: the suspects.
    pub fn suspects(&self) -> String {
        format!(
            "git log --oneline {}..{}",
            short(&self.good),
            short(&self.bad)
        )
    }
}

/// The first time each check went from passing to failing, in the order it happened.
pub fn regressions(evidence: &[Evidence]) -> Vec<Regression> {
    let mut ordered: Vec<&Evidence> = evidence.iter().filter(|e| e.commit_sha.is_some()).collect();
    ordered.sort_by_key(|e| (e.at, e.id));
    let mut last_pass: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    let mut out = Vec::new();
    for e in ordered {
        let sha = e.commit_sha.as_deref().unwrap_or_default();
        if e.passed {
            last_pass.insert(&e.label, sha);
        } else if let Some(good) = last_pass.remove(e.label.as_str()) {
            out.push(Regression {
                label: e.label.clone(),
                good: good.to_string(),
                bad: sha.to_string(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NoteSource;

    fn evidence(id: i64, label: &str, passed: bool, sha: &str, at: i64) -> Evidence {
        Evidence {
            id,
            task_id: Some(1),
            branch: None,
            label: label.into(),
            passed,
            commit_sha: Some(sha.into()),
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
    fn a_check_that_passed_then_failed_names_its_good_and_bad_commits() {
        let runs = [
            evidence(1, "format", true, "aaaaaaa1", 10),
            evidence(2, "tests", true, "aaaaaaa1", 11),
            evidence(3, "format", true, "bbbbbbb2", 20),
            evidence(4, "format", false, "ccccccc3", 30),
            evidence(5, "format", false, "ddddddd4", 40),
            evidence(6, "tests", true, "ddddddd4", 41),
        ];
        let found = regressions(&runs);
        assert_eq!(
            found,
            [Regression {
                label: "format".into(),
                good: "bbbbbbb2".into(),
                bad: "ccccccc3".into()
            }]
        );
        assert_eq!(found[0].suspects(), "git log --oneline bbbbbbb..ccccccc");
    }

    #[test]
    fn steps_come_in_the_order_they_happened_with_how_to_open_them() {
        let runs = [
            evidence(2, "format", false, "ccccccc3", 30),
            evidence(1, "format", true, "bbbbbbb2", 20),
        ];
        let facts = Facts {
            sessions: &[],
            checkpoints: &[],
            notes: &[],
            evidence: &runs,
        };
        let replay = steps(&facts);
        assert_eq!(replay.iter().map(|s| s.at).collect::<Vec<_>>(), [20, 30]);
        assert_eq!(replay[1].open, "git checkout ccccccc");
    }
}
