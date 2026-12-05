//! Smart PR: a pull request's title and description written from facts — the ticket,
//! the commits, the files changed, the evidence koon holds and the decisions recorded —
//! each with where it comes from.

/// What a pull request draft is written from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub key: String,
    pub title: String,
    /// The ticket's page, when it has one.
    pub url: Option<String>,
    /// `(short sha, subject)`, oldest first.
    pub commits: Vec<(String, String)>,
    /// `git diff --stat`'s last line: `3 files changed, 40 insertions(+), 2 deletions(-)`.
    pub stat: String,
    /// `✓ Unit tests 48/48 @ a82f3c1 (verified by koon, current)`.
    pub evidence: Vec<String>,
    /// `Keep the JDBC abstraction (declared by claude)`.
    pub decisions: Vec<String>,
}

/// The title and the body of the pull request.
pub fn draft(facts: &Facts) -> (String, String) {
    let title = format!("{}: {}", facts.key, facts.title);
    let mut body = String::from("## Ticket\n");
    body.push_str(&match &facts.url {
        Some(url) => format!("{} — {} ({url})\n", facts.key, facts.title),
        None => format!("{} — {}\n", facts.key, facts.title),
    });
    body.push_str("\n## Changes\n");
    for (sha, subject) in &facts.commits {
        body.push_str(&format!("- {sha} {subject}\n"));
    }
    if !facts.stat.trim().is_empty() {
        body.push_str(&format!("\n{}\n", facts.stat.trim()));
    }
    body.push_str("\n## Verification\n");
    if facts.evidence.is_empty() {
        body.push_str("No check recorded by koon yet.\n");
    }
    for line in &facts.evidence {
        body.push_str(&format!("- {line}\n"));
    }
    if !facts.decisions.is_empty() {
        body.push_str("\n## Decisions\n");
        for line in &facts.decisions {
            body.push_str(&format!("- {line}\n"));
        }
    }
    body.push_str("\n---\nDrafted by koon from the ticket, the commits, the evidence and the recorded decisions.\n");
    (title, body)
}

#[cfg(test)]
mod tests {
    use super::{Facts, draft};

    #[test]
    fn the_draft_has_ticket_commits_evidence_and_decisions_with_sources() {
        let facts = Facts {
            key: "ABC-142".into(),
            title: "JDBC number types".into(),
            url: Some("https://acme.atlassian.net/browse/ABC-142".into()),
            commits: vec![
                ("a1b2c3d".into(), "feat: keep the scale".into()),
                ("e4f5a6b".into(), "test: NUMBER(10,2)".into()),
            ],
            stat: " 3 files changed, 40 insertions(+), 2 deletions(-)".into(),
            evidence: vec!["✓ Unit tests 48/48 @ e4f5a6b (verified by koon, current)".into()],
            decisions: vec!["Keep the JDBC abstraction (declared by claude)".into()],
        };
        let (title, body) = draft(&facts);
        assert_eq!(title, "ABC-142: JDBC number types");
        for expected in [
            "## Ticket\nABC-142 — JDBC number types (https://acme.atlassian.net/browse/ABC-142)",
            "- a1b2c3d feat: keep the scale",
            "3 files changed, 40 insertions(+), 2 deletions(-)",
            "## Verification\n- ✓ Unit tests 48/48 @ e4f5a6b (verified by koon, current)",
            "## Decisions\n- Keep the JDBC abstraction (declared by claude)",
            "Drafted by koon",
        ] {
            assert!(body.contains(expected), "missing {expected}:\n{body}");
        }
    }

    #[test]
    fn without_evidence_the_draft_says_so() {
        let (_, body) = draft(&Facts {
            key: "T-3".into(),
            title: "x".into(),
            ..Facts::default()
        });
        assert!(body.contains("No check recorded by koon yet."), "{body}");
        assert!(!body.contains("## Decisions"));
    }
}
