//! Test history and regressions: a check that passed before and fails now deserves
//! attention; the runs of a task show the trend. Only evidence koon ran or saw counts —
//! a claim is no run.

use crate::store::{Evidence, NoteSource};

/// A check that passed on an earlier run and fails on its latest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regression {
    pub check: String,
    /// The commit of the last passing run.
    pub passed_at: Option<String>,
    pub failed_at: Option<String>,
}

/// Runs of the checks, newest first (claims left out).
pub fn runs<'a>(evidence: &[&'a Evidence]) -> Vec<&'a Evidence> {
    let mut list: Vec<&Evidence> = evidence
        .iter()
        .copied()
        .filter(|e| e.source != NoteSource::Declared)
        .collect();
    list.sort_by_key(|e| std::cmp::Reverse((e.at, e.id)));
    list
}

/// Checks whose latest run fails after an earlier run passed.
pub fn regressions(evidence: &[&Evidence]) -> Vec<Regression> {
    let runs = runs(evidence);
    let mut found: Vec<Regression> = Vec::new();
    for latest in &runs {
        if found.iter().any(|r| r.check == latest.label) || latest.passed {
            continue;
        }
        let is_latest = runs
            .iter()
            .find(|e| e.label == latest.label)
            .is_some_and(|e| e.id == latest.id);
        let passed_before = runs
            .iter()
            .filter(|e| e.label == latest.label && (e.at, e.id) < (latest.at, latest.id))
            .find(|e| e.passed);
        if let (true, Some(before)) = (is_latest, passed_before) {
            found.push(Regression {
                check: latest.label.clone(),
                passed_at: before.commit_sha.clone(),
                failed_at: latest.commit_sha.clone(),
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{regressions, runs};
    use crate::store::{Evidence, NoteSource};

    fn run(id: i64, label: &str, passed: bool, sha: &str) -> Evidence {
        Evidence {
            id,
            task_id: Some(3),
            branch: None,
            label: label.into(),
            passed,
            commit_sha: Some(sha.into()),
            fingerprint: Some("fp".into()),
            at: id * 10,
            source: NoteSource::Verified,
            duration_ms: Some(1_000),
            counts: None,
            output: None,
            exit_code: None,
        }
    }

    fn of(list: &[Evidence]) -> Vec<super::Regression> {
        let refs: Vec<&Evidence> = list.iter().collect();
        regressions(&refs)
    }

    #[test]
    fn a_pass_then_a_fail_is_a_regression_with_both_commits() {
        let found = of(&[
            run(1, "Unit tests", true, "aaa"),
            run(2, "Unit tests", false, "bbb"),
        ]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].check, "Unit tests");
        assert_eq!(
            (found[0].passed_at.as_deref(), found[0].failed_at.as_deref()),
            (Some("aaa"), Some("bbb"))
        );
    }

    #[test]
    fn never_passing_or_fixed_again_is_no_regression() {
        assert!(of(&[run(1, "Lint", false, "a"), run(2, "Lint", false, "b")]).is_empty());
        assert!(
            of(&[
                run(1, "Lint", true, "a"),
                run(2, "Lint", false, "b"),
                run(3, "Lint", true, "c")
            ])
            .is_empty()
        );
    }

    #[test]
    fn a_claim_is_no_run() {
        let mut said = run(1, "Unit tests", true, "a");
        said.source = NoteSource::Declared;
        assert!(of(&[said, run(2, "Unit tests", false, "b")]).is_empty());
        let list = [run(1, "Build", true, "a"), run(2, "Lint", false, "b")];
        let refs: Vec<&Evidence> = list.iter().collect();
        assert_eq!(runs(&refs).first().map(|e| e.id), Some(2), "newest first");
    }
}
