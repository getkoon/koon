//! Work Graph Intelligence: links koon infers, offered as suggestions with their reason —
//! never facts until the person accepts them. A commit is suggested to implement a task
//! when its subject shares at least two distinctive words with the task's title.
//! Precision measured on koon's own repository: docs/agent-data.md.

use std::collections::{BTreeSet, HashMap};

/// Words too common in commit subjects and task titles to mean anything.
const STOP: [&str; 24] = [
    "with", "from", "into", "that", "this", "when", "what", "their", "them", "then", "each",
    "only", "more", "same", "over", "under", "after", "before", "where", "which", "while", "feat",
    "fix", "chore",
];

/// A word shared by more task titles than this says nothing about one task.
const DISTINCTIVE_IN: usize = 3;
/// Shared distinctive words needed for a suggestion.
pub const SHARED: usize = 2;
/// …and the share of the task title's words they must cover (in percent): two generic
/// words of a long title (`pull`, `request`) say little.
pub const COVER: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub commit: String,
    pub task_id: i64,
    pub reason: String,
}

fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| {
            w.chars().count() >= 4
                && !STOP.contains(&w.as_str())
                && !w.chars().all(|c| c.is_ascii_digit())
        })
        // A plural's single `s` goes (`checks` → `check`), `awareness` keeps its `ss`.
        .map(|w| match w.strip_suffix('s') {
            Some(stem) if !stem.ends_with('s') => stem.to_string(),
            _ => w,
        })
        .collect()
}

/// For each commit, the task whose title shares the most distinctive words with its
/// subject (at least [`SHARED`]); ties give no suggestion.
pub fn commits_to_tasks(commits: &[(String, String)], tasks: &[(i64, String)]) -> Vec<Suggestion> {
    let titles: Vec<(i64, BTreeSet<String>)> =
        tasks.iter().map(|(id, t)| (*id, words(t))).collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (_, w) in &titles {
        for word in w {
            *seen.entry(word.as_str()).or_default() += 1;
        }
    }
    let distinctive = |w: &str| seen.get(w).is_some_and(|n| *n <= DISTINCTIVE_IN);
    let mut out = Vec::new();
    for (sha, subject) in commits {
        let subject_words = words(subject);
        let mut scored: Vec<(usize, i64, Vec<&String>)> = titles
            .iter()
            .map(|(id, title)| {
                let shared: Vec<&String> = title
                    .intersection(&subject_words)
                    .filter(|w| distinctive(w))
                    .collect();
                (shared.len(), *id, shared)
            })
            .filter(|(n, id, _)| {
                let size = titles
                    .iter()
                    .find(|(t, _)| t == id)
                    .map_or(usize::MAX, |(_, w)| w.len());
                *n >= SHARED && *n * 100 >= size * COVER
            })
            .collect();
        scored.sort_by_key(|(n, id, _)| (std::cmp::Reverse(*n), *id));
        let tie = scored.get(1).is_some_and(|second| second.0 == scored[0].0);
        if let Some((_, id, shared)) = scored.first().filter(|_| !tie) {
            let shared: Vec<&str> = shared.iter().map(|w| w.as_str()).collect();
            out.push(Suggestion {
                commit: sha.clone(),
                task_id: *id,
                reason: format!("the commit and the task share “{}”", shared.join("”, “")),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_goes_to_the_task_it_shares_distinctive_words_with() {
        let tasks = [
            (1, "Smart Ports and Environment Doctor".to_string()),
            (2, "Session Bookmarks: pin an exchange".to_string()),
            (3, "Environment radar".to_string()),
        ];
        let commits = [
            (
                "a1".to_string(),
                "feat: smart ports in the environment doctor".to_string(),
            ),
            (
                "b2".to_string(),
                "feat: pin bookmarks to a session exchange".to_string(),
            ),
            ("c3".to_string(), "chore: environment".to_string()),
        ];
        let found = commits_to_tasks(&commits, &tasks);
        assert_eq!(
            found
                .iter()
                .map(|s| (s.commit.as_str(), s.task_id))
                .collect::<Vec<_>>(),
            [("a1", 1), ("b2", 2)]
        );
        assert!(found[0].reason.contains("port"), "{}", found[0].reason);
    }

    #[test]
    fn two_generic_words_of_a_long_title_suggest_nothing() {
        let tasks = [(
            1,
            "Auto Link PR: ticket, branch and pull request".to_string(),
        )];
        let commits = [(
            "a".to_string(),
            "feat: CI Radar watches the pull requests".to_string(),
        )];
        assert!(commits_to_tasks(&commits, &tasks).is_empty());
    }

    #[test]
    fn a_tie_suggests_nothing() {
        let tasks = [
            (1, "Alpha beta gamma".to_string()),
            (2, "Alpha beta delta".to_string()),
        ];
        let commits = [("a".to_string(), "alpha beta".to_string())];
        assert!(commits_to_tasks(&commits, &tasks).is_empty());
    }
}
