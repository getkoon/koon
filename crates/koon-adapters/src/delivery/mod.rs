//! Delivery: where a task's work stands beyond the machine — its pull request, CI,
//! review and merge — read from GitHub with `gh` (never written to), kept with the time
//! it was read so an offline koon still says what it last knew.

pub mod github;
pub mod handoff;
pub mod pr;
pub mod review;

use serde::Deserialize;

pub use koon_engine::pulls::{Checks, Failing, PrState, PullRequest};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhPr {
    number: i64,
    title: String,
    state: String,
    #[serde(default)]
    is_draft: bool,
    url: String,
    head_ref_name: String,
    #[serde(default)]
    head_ref_oid: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    merged_at: Option<String>,
    #[serde(default)]
    merge_commit: Option<GhCommit>,
    #[serde(default)]
    review_decision: Option<String>,
    #[serde(default)]
    merge_state_status: Option<String>,
    #[serde(default)]
    status_check_rollup: Vec<GhCheck>,
}

#[derive(Deserialize)]
struct GhCommit {
    oid: String,
}

/// A CheckRun (`name`, `status`, `conclusion`) or a StatusContext (`context`, `state`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhCheck {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    context: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    state: Option<String>,
    /// A CheckRun's job page.
    #[serde(default)]
    details_url: Option<String>,
    /// A StatusContext's page.
    #[serde(default)]
    target_url: Option<String>,
}

/// The pull requests in `gh pr list --json …` output, read at `now`.
pub fn parse(json: &str, now: i64) -> anyhow::Result<Vec<PullRequest>> {
    let list: Vec<GhPr> = serde_json::from_str(json)?;
    Ok(list.into_iter().map(|pr| from_gh(pr, now)).collect())
}

fn from_gh(pr: GhPr, now: i64) -> PullRequest {
    let state = match (pr.state.as_str(), pr.is_draft) {
        ("MERGED", _) => PrState::Merged,
        ("CLOSED", _) => PrState::Closed,
        (_, true) => PrState::Draft,
        _ => PrState::Open,
    };
    PullRequest {
        number: pr.number,
        title: pr.title,
        state,
        url: pr.url,
        head: pr.head_ref_name,
        head_sha: pr.head_ref_oid.filter(|s| !s.is_empty()),
        created_at: pr
            .created_at
            .as_deref()
            .and_then(koon_engine::time::parse_iso),
        merged_at: pr
            .merged_at
            .as_deref()
            .and_then(koon_engine::time::parse_iso),
        merge_sha: pr.merge_commit.map(|c| c.oid).filter(|s| !s.is_empty()),
        review: pr.review_decision.filter(|r| !r.is_empty()),
        merge: pr.merge_state_status.filter(|m| !m.is_empty()),
        checks: checks(&pr.status_check_rollup),
        fetched_at: now,
    }
}

fn checks(rollup: &[GhCheck]) -> Checks {
    let mut out = Checks::default();
    for check in rollup {
        let name = check
            .name
            .clone()
            .or_else(|| check.context.clone())
            .unwrap_or_default();
        let verdict = check
            .conclusion
            .as_deref()
            .or(check.state.as_deref())
            .unwrap_or_default();
        let done = check.status.as_deref().is_none_or(|s| s == "COMPLETED");
        match verdict {
            "SUCCESS" | "NEUTRAL" | "SKIPPED" if done => out.passed += 1,
            "FAILURE" | "ERROR" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED"
            | "STARTUP_FAILURE"
                if done =>
            {
                out.failed += 1;
                let url = check
                    .details_url
                    .clone()
                    .or_else(|| check.target_url.clone());
                out.failing.push(Failing { name, url });
            }
            _ => out.pending += 1,
        }
    }
    out
}

/// One step of the delivery line: a word and how it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub text: String,
    pub state: StepState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Done,
    Failed,
    Waiting,
    Todo,
}

fn step(text: impl Into<String>, state: StepState) -> Step {
    Step {
        text: text.into(),
        state,
    }
}

/// The pull request part of a task's delivery line: the PR, its CI, review and merge.
pub fn pr_steps(pr: &PullRequest) -> Vec<Step> {
    let pr_state = match pr.state {
        PrState::Merged => StepState::Done,
        PrState::Closed => StepState::Failed,
        PrState::Open | PrState::Draft => StepState::Waiting,
    };
    let mut steps = vec![step(
        format!("Pull request #{} {}", pr.number, pr.state.word()),
        pr_state,
    )];
    let c = &pr.checks;
    steps.push(match (c.failed, c.pending, c.passed) {
        (0, 0, 0) => step("CI none", StepState::Todo),
        (f, _, _) if f > 0 => step("CI", StepState::Failed),
        (_, p, _) if p > 0 => step("CI running", StepState::Waiting),
        _ => step("CI", StepState::Done),
    });
    steps.push(match pr.review.as_deref() {
        Some("APPROVED") => step("Review", StepState::Done),
        Some("CHANGES_REQUESTED") => step("Review: changes requested", StepState::Failed),
        _ => step("Review", StepState::Todo),
    });
    steps.push(match (pr.state, pr.merge.as_deref()) {
        (PrState::Merged, _) => step("Merged", StepState::Done),
        (PrState::Closed, _) => step("Closed without merge", StepState::Failed),
        (_, Some("CLEAN" | "HAS_HOOKS")) => step("Ready to merge", StepState::Waiting),
        (_, Some("DIRTY")) => step("Merge conflicts", StepState::Failed),
        (_, Some("BEHIND")) => step("Behind its base", StepState::Waiting),
        (_, Some("BLOCKED" | "UNSTABLE")) => step("Merge blocked", StepState::Failed),
        _ => step("Merge", StepState::Todo),
    });
    steps
}

/// Ties each pull request to the tasks its branch or title names, in the Work Graph: an
/// exact key is observed, shared title words only a suggestion.
pub fn link(
    store: &koon_engine::store::Store,
    prs: &[PullRequest],
    now: i64,
) -> anyhow::Result<()> {
    use koon_engine::store::{Entity, EntityKind, NewLink};
    let (issues, tasks) = (store.issues()?, store.list_tasks()?);
    for pr in prs {
        let mut named = koon_engine::identity::resolve(&pr.head, &issues, &tasks);
        named.extend(koon_engine::identity::resolve(&pr.title, &issues, &tasks));
        let mut seen: Vec<i64> = Vec::new();
        for m in named {
            if seen.contains(&m.task_id) {
                continue;
            }
            seen.push(m.task_id);
            store.link(&NewLink {
                from: koon_engine::store::pulls::entity(pr),
                relation: koon_engine::store::pulls::IMPLEMENTS,
                to: Entity::new(EntityKind::Task, m.task_id),
                confidence: m.confidence,
                source: "gh".to_string(),
                reason: Some(m.reason.clone()),
                at: now,
            })?;
        }
    }
    Ok(())
}

/// Keeps what a read of GitHub gave: the pull requests and their links, or the reason
/// they could not be read (said later with the age of what is known; never a notice).
pub fn keep(store: &koon_engine::store::Store, read: github::Read, now: i64) -> anyhow::Result<()> {
    match read {
        Ok(fetched) => {
            store.save_pull_requests(&fetched.prs)?;
            for (pr_url, threads) in &fetched.threads {
                store.replace_review_threads(pr_url, threads)?;
            }
            link(store, &fetched.prs, now)?;
            store.set_sync_result(PROVIDER, None)
        }
        Err(github::Unread::NoGh) => Ok(()),
        Err(github::Unread::Failed(message)) => store.set_sync_result(PROVIDER, Some(&message)),
    }
}

/// The sync state's name for GitHub reads.
pub const PROVIDER: &str = "github";

/// CI Radar pacing. One `gh pr list` is one GraphQL call (GitHub allows 5 000 an hour);
/// koon makes at most one a minute, and only while it has something to watch.
const WHILE_RUNNING: std::time::Duration = std::time::Duration::from_secs(60);
const WHILE_OPEN: std::time::Duration = std::time::Duration::from_secs(300);
/// After failed reads (offline, rate limited), the wait doubles up to this.
const BACKOFF_MAX: std::time::Duration = std::time::Duration::from_secs(900);

/// When to read the pull requests again: every minute while checks run on an open one,
/// every five while some are open, never when all are merged or closed (the next tracker
/// sync looks again). Each failed read in a row doubles the wait, up to 15 minutes.
pub fn next_poll(prs: &[PullRequest], failures: u32) -> Option<std::time::Duration> {
    let open: Vec<&PullRequest> = prs
        .iter()
        .filter(|p| matches!(p.state, PrState::Open | PrState::Draft))
        .collect();
    if open.is_empty() {
        return None;
    }
    let base = if open.iter().any(|p| p.checks.pending > 0) {
        WHILE_RUNNING
    } else {
        WHILE_OPEN
    };
    let factor = 2u32.saturating_pow(failures.min(8));
    Some((base * factor).min(BACKOFF_MAX.max(base)))
}

#[cfg(test)]
mod tests {
    use super::{PrState, StepState, keep, parse, pr_steps};
    use koon_engine::store::{Confidence, Store};

    fn fetched(prs: Vec<super::PullRequest>) -> super::github::Fetched {
        super::github::Fetched {
            prs,
            threads: Vec::new(),
        }
    }

    #[test]
    fn a_pr_is_linked_to_the_task_its_branch_or_title_names() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        let jdbc = store.create_task("JDBC number types", None)?;
        let docs = store.create_task("Webhook retries documentation", None)?;
        let json = format!(
            r#"[{{"number":248,"title":"JDBC: keep the scale","state":"OPEN","url":"u/248","headRefName":"feat/T-{}-scale"}},
                {{"number":250,"title":"Webhook retries documentation pass","state":"OPEN","url":"u/250","headRefName":"wip"}}]"#,
            jdbc.id
        );
        keep(&store, Ok(fetched(parse(&json, 100)?)), 100)?;
        let links = store.pull_request_links()?;
        assert!(
            links.contains(&(jdbc.id, "u/248".into(), Confidence::Observed)),
            "{links:?}"
        );
        assert!(
            links.contains(&(docs.id, "u/250".into(), Confidence::Inferred)),
            "a guess: {links:?}"
        );
        // Read again later: still one link each, the cache updated.
        keep(&store, Ok(fetched(parse(&json, 200)?)), 200)?;
        assert_eq!(store.pull_request_links()?.len(), 2);
        assert_eq!(store.pull_requests()?[0].fetched_at, 200);
        Ok(())
    }

    #[test]
    fn ci_is_watched_while_it_runs_and_left_alone_once_merged() -> anyhow::Result<()> {
        use std::time::Duration;
        let mut prs = parse(GH, 100)?;
        assert_eq!(
            super::next_poll(&prs, 0),
            Some(Duration::from_secs(60)),
            "a check runs"
        );
        prs[0].checks.pending = 0;
        assert_eq!(
            super::next_poll(&prs, 0),
            Some(Duration::from_secs(300)),
            "open, quiet"
        );
        assert_eq!(
            super::next_poll(&prs, 1),
            Some(Duration::from_secs(600)),
            "backoff"
        );
        assert_eq!(
            super::next_poll(&prs, 9),
            Some(Duration::from_secs(900)),
            "capped"
        );
        prs[0].state = PrState::Merged;
        assert_eq!(
            super::next_poll(&prs, 0),
            None,
            "nothing open: polling stops"
        );
        Ok(())
    }

    #[test]
    fn a_failed_read_keeps_what_was_known_and_says_why() -> anyhow::Result<()> {
        let store = Store::in_memory()?;
        keep(&store, Ok(fetched(parse(GH, 100)?)), 100)?;
        keep(
            &store,
            Err(super::github::Unread::Failed("offline".into())),
            200,
        )?;
        assert_eq!(store.pull_requests()?.len(), 2, "kept");
        let state = store
            .sync_states()?
            .into_iter()
            .find(|s| s.provider == super::PROVIDER);
        assert_eq!(state.and_then(|s| s.last_error).as_deref(), Some("offline"));
        Ok(())
    }

    const GH: &str = r#"[
      {"number":248,"title":"ABC-142: JDBC number types","state":"OPEN","isDraft":false,
       "url":"https://github.com/o/r/pull/248","headRefName":"feat/ABC-142-jdbc",
       "reviewDecision":"REVIEW_REQUIRED","mergeStateStatus":"BLOCKED",
       "statusCheckRollup":[
         {"__typename":"CheckRun","name":"build-linux","status":"COMPLETED","conclusion":"FAILURE",
          "detailsUrl":"https://github.com/o/r/actions/runs/901/job/77"},
         {"__typename":"CheckRun","name":"lint","status":"COMPLETED","conclusion":"SUCCESS"},
         {"__typename":"StatusContext","context":"ci/docs","state":"PENDING"}]},
      {"number":231,"title":"Docs","state":"MERGED","isDraft":false,"url":"https://github.com/o/r/pull/231",
       "headRefName":"docs","reviewDecision":"","mergeStateStatus":"","statusCheckRollup":[]}
    ]"#;

    #[test]
    fn gh_output_is_read_with_ci_review_and_merge() -> anyhow::Result<()> {
        let prs = parse(GH, 100)?;
        assert_eq!(prs.len(), 2);
        let pr = &prs[0];
        assert_eq!(
            (pr.number, pr.state, pr.head.as_str()),
            (248, PrState::Open, "feat/ABC-142-jdbc")
        );
        assert_eq!(
            (pr.checks.passed, pr.checks.failed, pr.checks.pending),
            (1, 1, 1)
        );
        let failing: Vec<&str> = pr.checks.failing.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(failing, ["build-linux"]);
        assert_eq!(pr.checks.failing[0].run_id(), Some("901"));
        assert_eq!(prs[1].review, None, "an empty decision is none");
        Ok(())
    }

    #[test]
    fn the_delivery_line_reads_pr_ci_review_and_merge() -> anyhow::Result<()> {
        let prs = parse(GH, 100)?;
        let words: Vec<(String, StepState)> = pr_steps(&prs[0])
            .into_iter()
            .map(|s| (s.text, s.state))
            .collect();
        assert_eq!(
            words,
            [
                ("Pull request #248 open".into(), StepState::Waiting),
                ("CI".into(), StepState::Failed),
                ("Review".into(), StepState::Todo),
                ("Merge blocked".into(), StepState::Failed),
            ]
        );
        let merged: Vec<String> = pr_steps(&prs[1]).into_iter().map(|s| s.text).collect();
        assert_eq!(
            merged,
            ["Pull request #231 merged", "CI none", "Review", "Merged"]
        );
        Ok(())
    }
}
