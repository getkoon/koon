//! The Evidence Badge: what is known about a task's work, claims apart from proof.
//! Verified needs evidence koon ran or saw, passing, on the code as it is; what an agent
//! or a person said is only Claimed, and never turns into Verified by itself.

use crate::store::{Evidence, NoteSource, Task, TaskStatus};

/// What a task's work can be shown as, from the strongest proof to none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// Evidence koon ran or saw passes on the current code.
    Verified,
    /// Evidence koon ran or saw fails on the current code.
    Failing,
    /// Evidence exists, but the code changed since.
    Stale,
    /// Only said: declared evidence, an agent's claim, a task marked done.
    Claimed,
    NotVerified,
}

impl Badge {
    pub fn word(self) -> &'static str {
        match self {
            Self::Verified => "Verified",
            Self::Failing => "Failing",
            Self::Stale => "Stale",
            Self::Claimed => "Claimed",
            Self::NotVerified => "Not verified",
        }
    }
}

/// The badge of `task` from its evidence (newest first) and the code as it is now.
pub fn of(task: &Task, evidence: &[&Evidence], code: Option<(&str, &str)>) -> Badge {
    let facts = latest_per_label(
        evidence
            .iter()
            .copied()
            .filter(|e| e.source != NoteSource::Declared),
    );
    if !facts.is_empty() {
        let fresh = |e: &&Evidence| crate::memory::is_fresh(e, code);
        if facts.iter().any(|e| fresh(e) && !e.passed) {
            return Badge::Failing;
        }
        return if facts.iter().all(fresh) {
            Badge::Verified
        } else {
            Badge::Stale
        };
    }
    let declared = evidence.iter().any(|e| e.source == NoteSource::Declared);
    if declared || task.status == TaskStatus::Done {
        Badge::Claimed
    } else {
        Badge::NotVerified
    }
}

/// The newest evidence of each label: an older run of the same check is history.
fn latest_per_label<'a>(evidence: impl Iterator<Item = &'a Evidence>) -> Vec<&'a Evidence> {
    let mut out: Vec<&Evidence> = Vec::new();
    for e in evidence {
        match out.iter().position(|o| o.label == e.label) {
            Some(i) if (e.at, e.id) > (out[i].at, out[i].id) => out[i] = e,
            Some(_) => {}
            None => out.push(e),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Badge, of};
    use crate::store::{Evidence, NoteSource, Task, TaskStatus};

    const CODE: Option<(&str, &str)> = Some(("a82f3c1", "fp1"));

    fn task(status: TaskStatus) -> Task {
        Task {
            id: 3,
            title: "JDBC".into(),
            description: None,
            status,
            source: "local".into(),
            created_at: 0,
            updated_at: 0,
            done_at: None,
        }
    }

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

    fn badge(status: TaskStatus, evidence: &[Evidence]) -> Badge {
        let refs: Vec<&Evidence> = evidence.iter().collect();
        of(&task(status), &refs, CODE)
    }

    #[test]
    fn nothing_known_is_not_verified() {
        assert_eq!(badge(TaskStatus::InProgress, &[]), Badge::NotVerified);
    }

    #[test]
    fn a_task_marked_done_or_a_declared_pass_is_only_claimed() {
        assert_eq!(badge(TaskStatus::Done, &[]), Badge::Claimed);
        let said = evidence(
            1,
            "Agent says: all tests pass",
            true,
            "fp1",
            NoteSource::Declared,
        );
        assert_eq!(badge(TaskStatus::InProgress, &[said]), Badge::Claimed);
    }

    #[test]
    fn fresh_passing_evidence_koon_ran_or_saw_is_verified() {
        let ran = evidence(1, "Unit tests", true, "fp1", NoteSource::Verified);
        let seen = evidence(2, "cargo test", true, "fp1", NoteSource::Observed);
        assert_eq!(badge(TaskStatus::Done, &[ran, seen]), Badge::Verified);
    }

    #[test]
    fn changed_code_makes_it_stale() {
        let old = evidence(1, "Unit tests", true, "fp0", NoteSource::Verified);
        assert_eq!(badge(TaskStatus::InProgress, &[old]), Badge::Stale);
    }

    #[test]
    fn a_fresh_failure_is_failing_whatever_was_claimed() {
        let failed = evidence(2, "Lint", false, "fp1", NoteSource::Verified);
        let said = evidence(3, "Agent says: done", true, "fp1", NoteSource::Declared);
        assert_eq!(badge(TaskStatus::Done, &[failed, said]), Badge::Failing);
    }

    #[test]
    fn only_the_last_run_of_a_check_counts() {
        let failed_before = evidence(1, "Unit tests", false, "fp1", NoteSource::Verified);
        let passed_now = evidence(2, "Unit tests", true, "fp1", NoteSource::Verified);
        assert_eq!(
            badge(TaskStatus::InProgress, &[passed_now, failed_before]),
            Badge::Verified
        );
    }

    #[test]
    fn a_claim_never_turns_into_verified_by_itself() {
        let said = evidence(
            1,
            "Agent says: all tests pass",
            true,
            "fp1",
            NoteSource::Declared,
        );
        assert_ne!(badge(TaskStatus::Done, &[said]), Badge::Verified);
    }
}
