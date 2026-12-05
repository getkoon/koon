//! ADR Export: a confirmed decision written as an Architecture Decision Record, the
//! format people already keep in their repository: context,
//! decision, consequences and the alternatives rejected (the dead ends of the same
//! work). koon writes the file only after it was shown; it never commits.

use crate::store::Note;

/// Where ADRs live in a repository.
pub const DIR: &str = "docs/adr";

/// What an ADR is written from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts<'a> {
    pub decision: &'a Note,
    /// The record's title (the decision, cut to one line).
    pub title: String,
    /// The work it was decided in: `T-3 JDBC types`, or the project.
    pub context: String,
    /// What was tried and failed on the same work: the alternatives rejected.
    pub dead_ends: Vec<&'a Note>,
    /// `2026-12-04`.
    pub date: String,
}

/// What a record says about its consequences until people write them: koon cannot
/// know them, and does not pretend to.
pub const CONSEQUENCES: &str =
    "To be written: what this decision makes easier, and what it makes harder.";

/// The next ADR number after the records already in the folder (`0007-title.md` → 8);
/// other files, dated notes included (`2024-01-05-notes.md`), do not count.
pub fn next_number(files: &[String]) -> u32 {
    files
        .iter()
        .filter_map(|f| {
            let (number, rest) = f.split_once('-')?;
            let record = number.len() == 4 && !rest.starts_with(|c: char| c.is_ascii_digit());
            record.then(|| number.parse::<u32>().ok()).flatten()
        })
        .max()
        .map_or(1, |n| n + 1)
}

/// A file name from a title: `0008-keep-the-jdbc-abstraction.md`.
pub fn file_name(number: u32, title: &str) -> String {
    let slug: String = title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|w| !w.is_empty())
        .take(8)
        .collect::<Vec<_>>()
        .join("-");
    let slug = if slug.is_empty() {
        "decision".to_string()
    } else {
        slug
    };
    format!("{number:04}-{slug}.md")
}

/// The ADR in Markdown, with the standard sections.
pub fn render(number: u32, facts: &Facts<'_>) -> String {
    let d = facts.decision;
    let mut out = format!(
        "# {number}. {}\n\nDate: {}\n\n## Status\n\nAccepted — recorded in koon from {} ({})\n",
        facts.title,
        facts.date,
        crate::brain::source(d),
        d.source.as_str()
    );
    out.push_str(&format!("\n## Context\n\n{}\n", facts.context));
    out.push_str(&format!("\n## Decision\n\n{}\n", d.text.trim()));
    out.push_str(&format!("\n## Consequences\n\n{CONSEQUENCES}\n"));
    out.push_str("\n## Alternatives rejected\n\n");
    if facts.dead_ends.is_empty() {
        out.push_str("None recorded.\n");
    }
    for dead in &facts.dead_ends {
        out.push_str(&format!(
            "- {} ({})\n",
            dead.text.trim(),
            crate::brain::source(dead)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Facts, file_name, next_number, render};
    use crate::store::{Note, NoteKind, NoteSource};

    fn note(id: i64, kind: NoteKind, text: &str) -> Note {
        Note {
            id,
            task_id: Some(3),
            branch: None,
            session_id: Some(6),
            kind,
            source: NoteSource::Verified,
            text: text.into(),
            actor: Some("claude".into()),
            at: 0,
            supersedes: None,
            superseded_at: None,
            recalled_at: None,
            in_card: false,
            origin: None,
        }
    }

    #[test]
    fn numbers_follow_the_files_already_there() {
        assert_eq!(next_number(&[]), 1);
        assert_eq!(
            next_number(&["0001-a.md".into(), "0007-b.md".into(), "README.md".into()]),
            8
        );
        assert_eq!(
            file_name(8, "Keep the JDBC abstraction!"),
            "0008-keep-the-jdbc-abstraction.md"
        );
    }

    #[test]
    fn an_adr_has_the_standard_sections_and_its_rejected_alternatives() {
        let decision = note(2, NoteKind::Decision, "Keep the JDBC abstraction");
        let dead = note(4, NoteKind::DeadEnd, "sqlx offline mode breaks CI");
        let facts = Facts {
            decision: &decision,
            title: "Keep the JDBC abstraction".into(),
            context: "T-3 JDBC types: support vendor types".into(),
            dead_ends: vec![&dead],
            date: "2026-12-04".into(),
        };
        let text = render(8, &facts);
        for expected in [
            "# 8. Keep the JDBC abstraction",
            "Date: 2026-12-04",
            "## Status\n\nAccepted — recorded in koon from claude in S-6 (verified)",
            "## Context\n\nT-3 JDBC types: support vendor types",
            "## Decision\n\nKeep the JDBC abstraction",
            "## Consequences\n\nTo be written",
            "## Alternatives rejected\n\n- sqlx offline mode breaks CI (claude in S-6)",
        ] {
            assert!(text.contains(expected), "missing {expected}:\n{text}");
        }
    }

    #[test]
    fn only_numbered_records_count_and_an_empty_title_still_names_a_file() {
        assert_eq!(
            next_number(&["2024-01-05-notes.md".into(), "0003-x.md".into()]),
            4
        );
        assert_eq!(file_name(8, "!!!"), "0008-decision.md");
    }
}
