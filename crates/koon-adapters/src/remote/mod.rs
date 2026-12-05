//! Remote writes, only after review. "Never write silently to Jira or Linear": every
//! change koon would make outside the machine — a ticket's status, a comment, a pull
//! request — is listed exactly in a preview first, and sent only when the person presses
//! Enter there. The type system holds the line: `publish` takes an `Approved` plan, and
//! only `approve` makes one — called from the preview's Enter, nowhere else (a test
//! checks it). Every write is recorded with what came of it.

mod record;
pub mod writers;

pub use record::Written;

/// One change koon would make on a remote service, exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// A ticket's status: from what it is to what it would become.
    Status {
        provider: String,
        key: String,
        before: String,
        after: String,
    },
    /// A comment added to a ticket, in full.
    Comment {
        provider: String,
        key: String,
        text: String,
    },
    /// A new file in the repository (an ADR): shown whole, never overwriting, never committed.
    File { path: String, content: String },
    /// A symbolic link in the repository (a skill exposed to another agent): the
    /// original is never touched; removing the link undoes it.
    Link { path: String, target: String },
    /// A Backlog.md decision, created with its CLI.
    BacklogDecision {
        title: String,
        context: String,
        decision: String,
        consequences: String,
        alternatives: String,
    },
    /// A pull request created with this exact command.
    PullRequest {
        title: String,
        body: String,
        base: String,
        head: String,
    },
}

impl Change {
    /// What it changes, for the preview and the record: `Jira ABC-142 · status`.
    pub fn target(&self) -> String {
        match self {
            Self::Status { provider, key, .. } => format!("{provider} {key} · status"),
            Self::Comment { provider, key, .. } => format!("{provider} {key} · new comment"),
            Self::PullRequest { head, .. } => format!("GitHub · new pull request from {head}"),
            Self::File { path, .. } => format!("new file {path} (not committed)"),
            Self::Link { path, .. } => format!("new link {path} (rm {path} undoes it)"),
            Self::BacklogDecision { title, .. } => format!("Backlog.md · new decision \"{title}\""),
        }
    }
}

/// Changes reviewed together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub changes: Vec<Change>,
}

/// A plan the person approved in the preview. Only `approve` makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approved {
    plan: Plan,
}

impl Approved {
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
}

/// The person approved this plan, shown to them in full. Only an interface calls it, once
/// the person has confirmed: nothing in koon itself approves a plan on their behalf.
pub fn approve(plan: Plan) -> Approved {
    Approved { plan }
}

/// What came of one remote write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The service answered that it was done.
    Confirmed,
    /// The service answered that it was not, and why.
    Failed(String),
    /// No answer (the network dropped): it may or may not have happened.
    Unknown(String),
}

impl Outcome {
    pub fn word(&self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Failed(_) => "failed",
            Self::Unknown(_) => "unknown",
        }
    }
}

/// Something that can carry out a change (a tracker's API, gh, the backlog CLI).
pub trait Writer {
    fn write(&self, change: &Change) -> Outcome;
}

/// Sends an approved plan, change by change, and records each outcome locally.
pub fn publish(
    approved: &Approved,
    writer: &dyn Writer,
    store: &koon_engine::store::Store,
    now: i64,
) -> anyhow::Result<Vec<(Change, Outcome)>> {
    let mut results = Vec::new();
    for change in &approved.plan.changes {
        let outcome = writer.write(change);
        record::record(store, change, &outcome, now)?;
        results.push((change.clone(), outcome));
    }
    Ok(results)
}

/// The preview of a plan, line by line: target, before → after, the whole comment.
pub fn preview(plan: &Plan) -> Vec<String> {
    let mut lines = Vec::new();
    for change in &plan.changes {
        lines.push(change.target());
        match change {
            Change::Status { before, after, .. } => lines.push(format!("  {before} → {after}")),
            Change::Comment { text, .. } => lines.extend(text.lines().map(|l| format!("  │ {l}"))),
            Change::PullRequest {
                title,
                body,
                base,
                head,
            } => {
                lines.push(format!(
                    "  gh pr create --base {base} --head {head} --title {title:?} --body-file -"
                ));
                lines.extend(body.lines().map(|l| format!("  │ {l}")));
            }
            Change::File { content, .. } => {
                lines.extend(content.lines().map(|l| format!("  + {l}")))
            }
            Change::Link { path, target } => lines.push(format!("  + {path} -> {target}")),
            Change::BacklogDecision {
                context,
                decision,
                consequences,
                alternatives,
                ..
            } => {
                for (label, text) in [
                    ("context", context),
                    ("decision", decision),
                    ("consequences", consequences),
                    ("alternatives", alternatives),
                ] {
                    lines.push(format!("  --{label} {text:?}"));
                }
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::{Change, Outcome, Plan, Writer, approve, preview, publish};
    use koon_engine::store::Store;

    /// Writes nothing anywhere: answers as told, and remembers what it was asked.
    struct Fake {
        answer: Outcome,
        asked: std::cell::RefCell<Vec<Change>>,
    }

    impl Writer for Fake {
        fn write(&self, change: &Change) -> Outcome {
            self.asked.borrow_mut().push(change.clone());
            self.answer.clone()
        }
    }

    fn plan() -> Plan {
        Plan {
            changes: vec![
                Change::Status {
                    provider: "Jira".into(),
                    key: "ABC-142".into(),
                    before: "In Review".into(),
                    after: "Done".into(),
                },
                Change::Comment {
                    provider: "Jira".into(),
                    key: "ABC-142".into(),
                    text: "Merged in #248.\nUnit tests 48/48 @ abc1234".into(),
                },
            ],
        }
    }

    #[test]
    fn the_preview_shows_before_after_and_the_whole_comment() {
        assert_eq!(
            preview(&plan()),
            [
                "Jira ABC-142 · status",
                "  In Review → Done",
                "Jira ABC-142 · new comment",
                "  │ Merged in #248.",
                "  │ Unit tests 48/48 @ abc1234",
            ]
        );
    }

    #[test]
    fn an_approved_plan_is_sent_change_by_change_and_each_outcome_is_recorded() -> anyhow::Result<()>
    {
        let store = Store::in_memory()?;
        for (answer, word) in [
            (Outcome::Confirmed, "confirmed"),
            (Outcome::Failed("403 Forbidden".into()), "failed"),
            (Outcome::Unknown("timed out".into()), "unknown"),
        ] {
            let fake = Fake {
                answer,
                asked: std::cell::RefCell::new(Vec::new()),
            };
            let results = publish(&approve(plan()), &fake, &store, 100)?;
            assert_eq!(fake.asked.borrow().len(), 2);
            assert!(results.iter().all(|(_, o)| o.word() == word));
        }
        let written = store.writes()?;
        assert_eq!(written.len(), 6);
        assert!(
            written
                .iter()
                .any(|w| w.outcome == "failed" && w.message.as_deref() == Some("403 Forbidden"))
        );
        Ok(())
    }

    #[test]
    fn nothing_in_koon_approves_a_plan_by_itself() -> anyhow::Result<()> {
        // A fitness function: no code of koon, in any crate, approves a plan; an interface
        // does, once the person has confirmed it.
        let mut calls = Vec::new();
        let crates = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut stack = vec![crates];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir)? {
                let path = entry?.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path)?;
                    let code = text.split("#[cfg(test)]").next().unwrap_or_default();
                    for _ in code.matches("remote::approve(") {
                        calls.push(path.display().to_string());
                    }
                }
            }
        }
        assert!(
            calls.is_empty(),
            "koon never approves a plan by itself: {calls:?}"
        );
        Ok(())
    }
}

/// What koon would write elsewhere, with its title: shown in full until the person agrees
/// (Sync Preview).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncPreview {
    pub title: String,
    pub plan: Plan,
}
