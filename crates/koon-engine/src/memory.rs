//! The resume card: a short, structured summary handed to the next session (you or any
//! agent). Most important first — where you left off, then what was decided and what
//! failed — because models read the start of a context best (see: Context
//! Efficiency). Kept under ~400 tokens; replaced notes never appear (newest wins).

use crate::store::{Evidence, ExternalRef, Note, NoteKind, PlanStep, Session, Task};
use crate::time;

/// Rough token count: about four characters per token.
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

pub const TOKEN_BUDGET: usize = 400;
const ITEM_CHARS: usize = 140;

/// Everything the card is built from.
pub struct CardInput<'a> {
    pub task: Option<&'a Task>,
    pub issue: Option<&'a ExternalRef>,
    pub branch: Option<&'a str>,
    pub plan: &'a [PlanStep],
    pub notes: &'a [Note],
    /// Project notes the person chose for the next card.
    pub project: &'a [Note],
    pub evidence: &'a [Evidence],
    pub sessions: &'a [&'a Session],
    /// Current `(commit, fingerprint)`, to tell fresh evidence from stale.
    pub code: Option<(&'a str, &'a str)>,
    /// Notes whose named file changed since (Note Freshness, from Git).
    pub stale: &'a [crate::freshness::Stale],
    /// Unfinished issues blocking the task (Dependency Awareness).
    pub blockers: &'a [crate::store::Blocker],
    /// The last Automatic Checkpoint of the task (what the last agent turn left).
    pub checkpoint: Option<&'a crate::store::Checkpoint>,
    pub now: i64,
}

/// Is this evidence about the code as it is now?
pub fn is_fresh(evidence: &Evidence, code: Option<(&str, &str)>) -> bool {
    match (code, &evidence.commit_sha, &evidence.fingerprint) {
        (Some((sha, fp)), Some(e_sha), Some(e_fp)) => sha == e_sha && fp == e_fp,
        _ => false,
    }
}

fn short(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    crate::fit::start(line, ITEM_CHARS)
}

/// Notes of a kind still in force: not replaced, not dormant.
fn live(notes: &[Note], kind: NoteKind, now: i64) -> Vec<&Note> {
    notes
        .iter()
        .filter(|n| n.kind == kind && n.superseded_at.is_none() && !crate::brain::dormant(n, now))
        .collect()
}

/// The card as Markdown-friendly plain text.
pub fn card(input: &CardInput<'_>) -> String {
    fitted(input).text
}

/// A card and what it weighs (Context Budget).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub text: String,
    /// Estimated with [`estimate_tokens`]: an order of magnitude, not a bill.
    pub tokens: usize,
    /// The lines left out to fit [`TOKEN_BUDGET`], least important first.
    pub dropped: Vec<String>,
}

/// The card, its weight and the lines dropped to fit the budget.
pub fn fitted(input: &CardInput<'_>) -> Card {
    let mut out = vec![title(input)];
    if let Some(goal) = input.task.and_then(|t| t.description.as_deref()).map(short) {
        out.push(format!("Goal       {goal}"));
    }
    if let Some(next) = next_step(input) {
        out.push(format!("Next       {next}"));
    }
    let header = out.join("\n");
    let footer = footer(input);
    // Drop the least important lines until the budget fits.
    let mut kept: Vec<(usize, String)> = sections(input);
    let mut dropped = Vec::new();
    loop {
        let body: Vec<&str> = kept.iter().map(|(_, l)| l.as_str()).collect();
        let text = [header.as_str(), &body.join("\n"), footer.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let tokens = estimate_tokens(&text);
        if tokens <= TOKEN_BUDGET || kept.is_empty() {
            return Card {
                text,
                tokens,
                dropped,
            };
        }
        let worst = kept
            .iter()
            .enumerate()
            .max_by_key(|(i, (rank, _))| (*rank, *i))
            .map(|(i, _)| i)
            .unwrap_or(0);
        dropped.push(kept.remove(worst).1);
    }
}

fn title(input: &CardInput<'_>) -> String {
    match (input.issue, input.task, input.branch) {
        (Some(issue), _, _) => format!(
            "# {} · {} ({} · {})",
            issue.key, issue.title, issue.provider, issue.status
        ),
        (None, Some(task), _) => format!(
            "# {} · {} ({})",
            task.key(),
            task.title,
            task.status.label()
        ),
        (None, None, Some(branch)) => format!("# Branch {branch}"),
        (None, None, None) => "# Work in progress".to_string(),
    }
}

/// The latest "next" note, else the first unchecked plan step.
fn next_step(input: &CardInput<'_>) -> Option<String> {
    live(input.notes, NoteKind::Next, input.now)
        .first()
        .map(|n| short(&n.text))
        .or_else(|| {
            input
                .plan
                .iter()
                .find(|s| !s.done)
                .map(|s| format!("{} (plan)", short(&s.text)))
        })
}

/// Body lines with a rank: lower is more important, dropped last.
fn sections(input: &CardInput<'_>) -> Vec<(usize, String)> {
    let mut lines = Vec::new();
    let mut push = |label: &str, rank: usize, items: Vec<String>| {
        for (i, item) in items.into_iter().enumerate() {
            let head = if i == 0 {
                format!("{label:<11}")
            } else {
                " ".repeat(11)
            };
            lines.push((rank + i, format!("{head}{item}")));
        }
    };
    let who = |n: &Note| {
        let actor = n
            .actor
            .as_deref()
            .map_or_else(String::new, |a| format!("{a}, "));
        let stale = crate::freshness::file_of(input.stale, n.id).map_or_else(String::new, |file| {
            format!(" — {}", crate::freshness::warning(file))
        });
        format!(" ({actor}{}){stale}", time::ago(n.at, input.now))
    };
    push(
        "Decided",
        10,
        live(input.notes, NoteKind::Decision, input.now)
            .iter()
            .take(5)
            .map(|n| format!("{}{}", short(&n.text), who(n)))
            .collect(),
    );
    push(
        "Project",
        15,
        input
            .project
            .iter()
            .filter(|n| n.superseded_at.is_none())
            .map(|n| format!("{} {}", n.kind.as_str().replace('_', " "), short(&n.text)))
            .collect(),
    );
    push(
        "Blocked by",
        5,
        input
            .blockers
            .iter()
            .map(|b| {
                format!(
                    "{} {} ({})",
                    b.key,
                    b.title.as_deref().map(short).unwrap_or_default(),
                    b.source
                )
            })
            .collect(),
    );
    push(
        "Last turn",
        12,
        input
            .checkpoint
            .map(|c| last_turn(c, input.now))
            .into_iter()
            .collect(),
    );
    push(
        "Don't redo",
        20,
        live(input.notes, NoteKind::DeadEnd, input.now)
            .iter()
            .take(5)
            .map(|n| format!("{}{}", short(&n.text), who(n)))
            .collect(),
    );
    let verified = input
        .evidence
        .iter()
        .take(3)
        .map(|e| {
            let mark = if e.passed { "passed" } else { "FAILED" };
            let sha = e
                .commit_sha
                .as_deref()
                .map_or("?", |s| s.get(..7).unwrap_or(s));
            let freshness = if is_fresh(e, input.code) {
                "current"
            } else {
                "stale: code changed since"
            };
            format!("{} {mark} @ {sha} ({freshness})", short(&e.label))
        })
        .collect();
    push("Verified", 30, verified);
    push(
        "Found",
        40,
        live(input.notes, NoteKind::Finding, input.now)
            .iter()
            .take(3)
            .map(|n| short(&n.text))
            .collect(),
    );
    push(
        "Notes",
        50,
        live(input.notes, NoteKind::Note, input.now)
            .iter()
            .take(2)
            .map(|n| short(&n.text))
            .collect(),
    );
    lines
}

/// `3 files written (a.rs, b.rs…), 1 error · at 1a2b3c4 · 2 files changed (5 min ago)`.
fn last_turn(c: &crate::store::Checkpoint, now: i64) -> String {
    let mut parts = Vec::new();
    if !c.files.is_empty() {
        let names: Vec<&str> = c
            .files
            .iter()
            .rev()
            .take(3)
            .map(|f| f.rsplit('/').next().unwrap_or(f))
            .collect();
        let more = if c.files.len() > 3 { "…" } else { "" };
        parts.push(format!(
            "{} file(s) written ({}{more})",
            c.files.len(),
            names.join(", ")
        ));
    }
    if c.errors > 0 {
        parts.push(format!("{} error(s)", c.errors));
    }
    if let Some(head) = &c.head {
        parts.push(format!("at {}", head.get(..7).unwrap_or(head)));
    }
    if let Some(changes) = &c.changes {
        parts.push(changes.clone());
    }
    format!("{} ({})", parts.join(" · "), time::ago(c.at, now))
}

fn footer(input: &CardInput<'_>) -> String {
    let agents: Vec<&str> = input
        .sessions
        .iter()
        .rev()
        .map(|s| s.agent.as_str())
        .collect();
    let replaced = input
        .notes
        .iter()
        .filter(|n| n.superseded_at.is_some())
        .count();
    let mut parts = Vec::new();
    if !agents.is_empty() {
        parts.push(format!(
            "{} session(s): {}",
            agents.len(),
            agents.join(" → ")
        ));
    }
    if replaced > 0 {
        parts.push(format!("{replaced} replaced note(s) hidden"));
    }
    if let Some(url) = input.issue.and_then(|i| i.url.as_deref()) {
        parts.push(url.to_string());
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("Sources    {}", parts.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::{CardInput, TOKEN_BUDGET, card, estimate_tokens};
    use crate::store::{Evidence, Note, NoteKind, NoteSource, PlanStep, Task, TaskStatus};

    fn task() -> Task {
        Task {
            id: 3,
            title: "JDBC types".into(),
            description: Some("Support vendor types".into()),
            status: TaskStatus::InProgress,
            source: "local".into(),
            created_at: 0,
            updated_at: 0,
            done_at: None,
        }
    }

    fn note(id: i64, kind: NoteKind, text: &str, superseded: bool) -> Note {
        Note {
            id,
            task_id: Some(3),
            branch: None,
            session_id: None,
            kind,
            source: NoteSource::Declared,
            text: text.into(),
            actor: Some("claude".into()),
            at: 1000 - id,
            supersedes: None,
            superseded_at: superseded.then_some(5),
            recalled_at: None,
            in_card: false,
            origin: None,
        }
    }

    fn evidence(sha: &str, fp: &str) -> Evidence {
        Evidence {
            id: 1,
            task_id: Some(3),
            branch: None,
            label: "cargo test".into(),
            passed: true,
            commit_sha: Some(sha.into()),
            fingerprint: Some(fp.into()),
            at: 900,
            source: crate::store::NoteSource::Declared,
            duration_ms: None,
            counts: None,
            output: None,
            exit_code: None,
        }
    }

    #[test]
    fn chosen_project_notes_join_the_card_and_dormant_discoveries_leave_it() {
        let t = task();
        let now = 100 * crate::brain::DORMANT_AFTER;
        let mut old = note(
            5,
            NoteKind::Finding,
            "The legacy driver pads CHAR columns",
            false,
        );
        old.at = 0;
        let notes = vec![
            note(2, NoteKind::Decision, "Keep the JDBC abstraction", false),
            old,
        ];
        let mut chosen = note(
            9,
            NoteKind::Decision,
            "SQLite is the source of truth",
            false,
        );
        chosen.in_card = true;
        let project = [chosen];
        let input = CardInput {
            project: &project,
            task: Some(&t),
            issue: None,
            branch: None,
            plan: &[],
            notes: &notes,
            evidence: &[],
            sessions: &[],
            code: None,
            stale: &[],
            checkpoint: None,
            blockers: &[],
            now,
        };
        let text = card(&input);
        assert!(
            text.contains("Project    decision SQLite is the source of truth"),
            "{text}"
        );
        assert!(
            !text.contains("pads CHAR"),
            "dormant: out of the card\n{text}"
        );
    }

    #[test]
    fn card_puts_next_first_hides_replaced_notes_and_marks_stale_evidence() {
        let t = task();
        let notes = vec![
            note(1, NoteKind::Next, "Resolve NUMBER(p,s)", false),
            note(2, NoteKind::Decision, "Keep the JDBC abstraction", false),
            note(3, NoteKind::Decision, "Use a generic TypeMap", true),
            note(4, NoteKind::DeadEnd, "sqlx offline mode breaks CI", false),
        ];
        let plan = [PlanStep {
            id: 1,
            task_id: 3,
            position: 1,
            text: "Inspect".into(),
            done: false,
        }];
        let ev = [evidence("a82f3c1aaaa", "fp1")];
        let input = CardInput {
            project: &[],
            task: Some(&t),
            issue: None,
            branch: None,
            plan: &plan,
            notes: &notes,
            evidence: &ev,
            sessions: &[],
            code: Some(("a82f3c1aaaa", "fp2")),
            stale: &[],
            checkpoint: None,
            blockers: &[],
            now: 1000,
        };
        let text = card(&input);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with("# T-3 · JDBC types"));
        assert_eq!(lines[1], "Goal       Support vendor types");
        assert_eq!(
            lines[2], "Next       Resolve NUMBER(p,s)",
            "the latest next note wins over the plan"
        );
        assert!(
            text.contains("Keep the JDBC abstraction") && !text.contains("generic TypeMap"),
            "{text}"
        );
        assert!(text.contains("sqlx offline mode breaks CI"));
        assert!(text.contains("stale: code changed since"), "{text}");
        assert!(text.contains("1 replaced note(s) hidden"));
    }

    #[test]
    fn card_stays_under_budget_by_dropping_the_least_important_lines() {
        let t = task();
        let long = "x".repeat(200);
        let notes: Vec<Note> = (0..40)
            .map(|i| {
                note(
                    i,
                    if i % 2 == 0 {
                        NoteKind::Decision
                    } else {
                        NoteKind::Finding
                    },
                    &format!("{i} {long}"),
                    false,
                )
            })
            .collect();
        let input = CardInput {
            project: &[],
            task: Some(&t),
            issue: None,
            branch: None,
            plan: &[],
            notes: &notes,
            evidence: &[],
            sessions: &[],
            code: None,
            stale: &[],
            checkpoint: None,
            blockers: &[],
            now: 1000,
        };
        let text = card(&input);
        assert!(
            estimate_tokens(&text) <= TOKEN_BUDGET,
            "{} tokens",
            estimate_tokens(&text)
        );
        assert!(
            text.contains("Decided"),
            "decisions are kept before findings: {text}"
        );
    }

    #[test]
    fn the_card_says_its_weight_and_what_it_dropped_to_fit() {
        let t = task();
        let project: Vec<Note> = (0..30)
            .map(|i| {
                note(
                    i,
                    NoteKind::Finding,
                    &format!("{i} {}", "y".repeat(130)),
                    false,
                )
            })
            .collect();
        let input = CardInput {
            project: &project,
            task: Some(&t),
            issue: None,
            branch: None,
            plan: &[],
            notes: &[],
            evidence: &[],
            sessions: &[],
            code: None,
            stale: &[],
            checkpoint: None,
            blockers: &[],
            now: 0,
        };
        let fitted = super::fitted(&input);
        assert_eq!(
            fitted.tokens,
            estimate_tokens(&fitted.text),
            "the weight is the card's"
        );
        assert!(fitted.tokens <= TOKEN_BUDGET);
        assert!(
            !fitted.dropped.is_empty(),
            "what was left out to fit is listed"
        );
        assert!(
            fitted
                .dropped
                .iter()
                .all(|d| !fitted.text.contains(d.as_str()))
        );
    }

    #[test]
    fn a_note_whose_file_changed_is_marked_in_the_card() {
        let notes = [note(
            4,
            NoteKind::Decision,
            "src/store.rs owns the schema",
            false,
        )];
        let stale = [crate::freshness::Stale {
            note: 4,
            file: "src/store.rs".to_string(),
        }];
        let input = CardInput {
            project: &[],
            task: Some(&task()),
            issue: None,
            branch: None,
            plan: &[],
            notes: &notes,
            evidence: &[],
            sessions: &[],
            code: None,
            stale: &stale,
            checkpoint: None,
            blockers: &[],
            now: 0,
        };
        let text = card(&input);
        assert!(
            text.contains("src/store.rs owns the schema")
                && text.contains("may be stale — src/store.rs changed, check before relying on it"),
            "{text}"
        );
    }

    #[test]
    fn without_plan_or_notes_the_card_is_just_the_title() {
        let t = Task {
            description: None,
            ..task()
        };
        let input = CardInput {
            project: &[],
            task: Some(&t),
            issue: None,
            branch: None,
            plan: &[],
            notes: &[],
            evidence: &[],
            sessions: &[],
            code: None,
            stale: &[],
            checkpoint: None,
            blockers: &[],
            now: 0,
        };
        assert_eq!(card(&input), "# T-3 · JDBC types (In progress)");
    }
}
