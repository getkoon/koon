//! Loop Stats: how long the five loops of the work take, measured on this machine from
//! what koon already keeps (tasks, sessions, notes, evidence, pull requests and their
//! links). For the person only: printed by `koon stats`, never sent.

use crate::delivery::PullRequest;
use koon_engine::store::{Evidence, Note, NoteSource, Session, SessionState, Task};

/// Only loops that started within this window count.
pub const WINDOW: i64 = 30 * 86_400;

/// Everything the loops are read from.
pub struct Facts<'a> {
    pub tasks: &'a [Task],
    pub sessions: &'a [Session],
    pub notes: &'a [Note],
    pub evidence: &'a [Evidence],
    pub pull_requests: &'a [PullRequest],
    /// `(task id, pull request url)`.
    pub pr_links: &'a [(i64, String)],
    pub now: i64,
}

/// One loop: its name and the durations measured, in seconds.
#[derive(Debug, PartialEq, Eq)]
pub struct Loop {
    pub name: &'static str,
    pub durations: Vec<i64>,
}

impl Loop {
    pub fn median(&self) -> Option<i64> {
        let mut d = self.durations.clone();
        d.sort_unstable();
        let mid = d.len() / 2;
        match d.len() {
            0 => None,
            n if n % 2 == 1 => Some(d[mid]),
            _ => Some((d[mid - 1] + d[mid]) / 2),
        }
    }
}

/// The five loops, each from the events that open and close it.
pub fn loops(f: &Facts<'_>) -> Vec<Loop> {
    let since = f.now - WINDOW;
    let recent = |start: i64| start >= since;
    let ended = || {
        f.sessions
            .iter()
            .filter(|s| s.state == SessionState::Exited && recent(s.last_seen_at))
    };
    vec![
        Loop {
            name: "Intent → execution",
            durations: intent_to_execution(f, &recent),
        },
        Loop {
            name: "Implementation → verification",
            durations: ended()
                .filter_map(|s| {
                    let ran = runs(f, s.task_id?).find(|e| e.at >= s.last_seen_at)?;
                    Some(ran.at - s.last_seen_at)
                })
                .collect(),
        },
        Loop {
            name: "Failure → fix",
            durations: failure_to_fix(f, &recent),
        },
        Loop {
            name: "Experience → knowledge",
            durations: ended()
                .filter_map(|s| {
                    let note = f
                        .notes
                        .iter()
                        .filter(|n| {
                            n.session_id == Some(s.id)
                                || (n.task_id.is_some() && n.task_id == s.task_id)
                        })
                        .filter(|n| n.at >= s.created_at)
                        .min_by_key(|n| n.at)?;
                    // Written while working: captured at once.
                    Some((note.at - s.last_seen_at).max(0))
                })
                .collect(),
        },
        Loop {
            name: "Delivery → closure",
            durations: delivery_to_closure(f, &recent),
        },
    ]
}

/// Results koon ran or saw, oldest first (a declared result is not a verification).
fn runs<'a>(f: &'a Facts<'_>, task_id: i64) -> impl Iterator<Item = &'a Evidence> {
    let mut runs: Vec<_> = f
        .evidence
        .iter()
        .filter(move |e| e.task_id == Some(task_id) && e.source != NoteSource::Declared)
        .collect();
    runs.sort_by_key(|e| (e.at, e.id));
    runs.into_iter()
}

fn intent_to_execution(f: &Facts<'_>, recent: &dyn Fn(i64) -> bool) -> Vec<i64> {
    f.tasks
        .iter()
        .filter(|t| recent(t.created_at))
        .filter_map(|t| {
            let first = f
                .sessions
                .iter()
                .filter(|s| s.task_id == Some(t.id))
                .map(|s| s.created_at)
                .min()?;
            Some((first - t.created_at).max(0))
        })
        .collect()
}

/// From the first failure of a red streak to the next pass of the same check.
fn failure_to_fix(f: &Facts<'_>, recent: &dyn Fn(i64) -> bool) -> Vec<i64> {
    let mut out = Vec::new();
    for task in f.tasks {
        let runs: Vec<_> = runs(f, task.id).collect();
        for (i, failed) in runs.iter().enumerate() {
            let same = |e: &&&Evidence| e.label == failed.label;
            let streak_start = runs[..i]
                .iter()
                .rev()
                .find(same)
                .is_none_or(|prev| prev.passed);
            if failed.passed || !streak_start || !recent(failed.at) {
                continue;
            }
            if let Some(fixed) = runs[i + 1..].iter().filter(same).find(|e| e.passed) {
                out.push(fixed.at - failed.at);
            }
        }
    }
    out
}

/// From a task's merged pull request to the moment the task was marked done.
fn delivery_to_closure(f: &Facts<'_>, recent: &dyn Fn(i64) -> bool) -> Vec<i64> {
    f.pr_links
        .iter()
        .filter_map(|(task_id, url)| {
            let merged = f.pull_requests.iter().find(|p| p.url == *url)?.merged_at?;
            let done = f.tasks.iter().find(|t| t.id == *task_id)?.done_at?;
            (recent(merged) && done >= merged).then(|| done - merged)
        })
        .collect()
}

/// `45 s`, `12 min`, `3.5 h`, `2.1 d`.
pub fn span(seconds: i64) -> String {
    match seconds {
        s if s < 60 => format!("{s} s"),
        s if s < 3_600 => format!("{} min", s / 60),
        s if s < 86_400 => format!("{:.1} h", s as f64 / 3_600.0),
        s => format!("{:.1} d", s as f64 / 86_400.0),
    }
}

/// What `koon stats` prints.
pub fn report(loops: &[Loop]) -> String {
    let mut out = format!(
        "Your loops over the last {} days — medians, from this machine only, sent nowhere\n",
        WINDOW / 86_400,
    );
    for l in loops {
        let value = match l.median() {
            Some(m) => format!("{:<9} ({} measured)", span(m), l.durations.len()),
            None => "no data yet".to_string(),
        };
        out.push_str(&format!("  {:<31}{value}\n", l.name));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Facts, Loop, loops, report, span};
    use crate::delivery::{Checks, PrState, PullRequest};
    use koon_engine::store::{Evidence, NoteSource, Session, SessionState, Task, TaskStatus};

    const NOW: i64 = 100 * 86_400;

    fn task(id: i64, created_at: i64, status: TaskStatus, done_at: Option<i64>) -> Task {
        Task {
            id,
            title: "t".into(),
            description: None,
            status,
            source: "local".into(),
            created_at,
            // Edited long after: a later change must not move "done".
            updated_at: created_at + 900_000,
            done_at,
        }
    }

    fn session(id: i64, task_id: i64, created_at: i64, ended: i64) -> Session {
        Session {
            id,
            task_id: Some(task_id),
            agent: "claude".into(),
            title: "s".into(),
            created_at,
            last_seen_at: ended,
            pid: None,
            exit_code: Some(0),
            state: SessionState::Exited,
            native_ref: None,
            archived: false,
        }
    }

    fn run(id: i64, label: &str, passed: bool, at: i64) -> Evidence {
        Evidence {
            id,
            task_id: Some(1),
            branch: None,
            label: label.into(),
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
    fn each_loop_is_measured_from_the_events_that_open_and_close_it() {
        let t0 = NOW - 86_400;
        let tasks = [task(1, t0, TaskStatus::Done, Some(t0 + 9_000))];
        let sessions = [session(1, 1, t0 + 600, t0 + 3_600)];
        let evidence = [
            run(1, "tests", false, t0 + 3_660),
            run(2, "tests", false, t0 + 3_700),
            run(3, "tests", true, t0 + 4_260),
        ];
        let prs = [PullRequest {
            number: 7,
            title: "T-1".into(),
            state: PrState::Merged,
            url: "u/7".into(),
            head: "feat/T-1".into(),
            head_sha: None,
            created_at: None,
            merged_at: Some(t0 + 7_200),
            merge_sha: None,
            review: None,
            merge: None,
            checks: Checks::default(),
            fetched_at: 0,
        }];
        let facts = Facts {
            tasks: &tasks,
            sessions: &sessions,
            notes: &[],
            evidence: &evidence,
            pull_requests: &prs,
            pr_links: &[(1, "u/7".into())],
            now: NOW,
        };
        let medians: Vec<_> = loops(&facts).iter().map(Loop::median).collect();
        assert_eq!(
            medians,
            [Some(600), Some(60), Some(600), None, Some(1_800)],
            "intent, verification, red streak to green (one streak), no note, merge to done"
        );
    }

    #[test]
    fn medians_and_the_report_say_when_there_is_nothing() {
        let l = Loop {
            name: "Failure → fix",
            durations: vec![60, 600, 7_200, 30],
        };
        assert_eq!(l.median(), Some(330));
        assert_eq!(span(330), "5 min");
        assert_eq!(span(5_400), "1.5 h");
        let text = report(&[
            l,
            Loop {
                name: "Delivery → closure",
                durations: Vec::new(),
            },
        ]);
        assert!(
            text.contains("Failure → fix")
                && text.contains("5 min")
                && text.contains("(4 measured)"),
            "{text}"
        );
        assert!(
            text.contains("Delivery → closure") && text.contains("no data yet"),
            "{text}"
        );
        assert!(text.contains("sent nowhere"));
    }

    #[test]
    fn a_note_after_a_session_is_the_experience_turned_knowledge() {
        let t0 = NOW - 86_400;
        let tasks = [task(1, t0, TaskStatus::InProgress, None)];
        let sessions = [
            session(1, 1, t0, t0 + 600),
            session(2, 1, t0 + 1_000, t0 + 2_000),
        ];
        let note = |at| koon_engine::store::Note {
            id: at,
            task_id: Some(1),
            branch: None,
            session_id: None,
            kind: koon_engine::store::NoteKind::Decision,
            source: NoteSource::Declared,
            text: "x".into(),
            actor: Some("me".into()),
            at,
            supersedes: None,
            superseded_at: None,
            recalled_at: None,
            in_card: false,
            origin: None,
        };
        // Written 300 s after the first session ended; during the second one.
        let notes = [note(t0 + 900), note(t0 + 1_500)];
        let facts = Facts {
            tasks: &tasks,
            sessions: &sessions,
            notes: &notes,
            evidence: &[],
            pull_requests: &[],
            pr_links: &[],
            now: NOW,
        };
        let knowledge = loops(&facts)
            .into_iter()
            .find(|l| l.name == "Experience → knowledge");
        assert_eq!(knowledge.map(|l| l.durations), Some(vec![300, 0]));
    }
}
