//! Identity resolution: the same work has several names — T-3, TASK-20 (Backlog.md),
//! ABC-142 (Jira, Linear), `feat/ABC-142-jdbc`, a PR titled "ABC-142: JDBC types". One
//! resolver answers "which task is this?", with its reason and how sure it is. An exact
//! key is observed; shared title words are only inferred, never a fact.

use crate::store::{Confidence, ExternalRef, Task};

/// Words shorter than this say little about a task ("fix", "the", "add").
const MIN_WORD: usize = 4;

/// Title words a text must share with a task to suggest it.
const MIN_SHARED: usize = 2;

/// A task a text names, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub task_id: i64,
    /// The key found (`T-3`, `ABC-142`), or the shared words.
    pub key: String,
    pub confidence: Confidence,
    pub reason: String,
}

/// The tasks `text` (a branch name, a PR title, a commit message) names: exact keys
/// first, each task once; title words only when no key matched.
pub fn resolve(text: &str, issues: &[ExternalRef], tasks: &[Task]) -> Vec<Match> {
    let local = local_keys(text)
        .into_iter()
        .filter(|(id, _)| tasks.iter().any(|t| t.id == *id))
        .map(|(id, key)| exact(id, &key, text));
    let tracked = issues.iter().filter_map(|issue| {
        let task = issue.task_id?;
        names(text, &issue.key).then(|| exact(task, &issue.key, text))
    });
    let exact = once_per_task(local.chain(tracked));
    if !exact.is_empty() {
        return exact;
    }
    once_per_task(tasks.iter().filter_map(|t| by_words(text, t)))
}

/// The first match of each task, in order.
fn once_per_task(matches: impl Iterator<Item = Match>) -> Vec<Match> {
    let mut out: Vec<Match> = Vec::new();
    for m in matches {
        if !out.iter().any(|o| o.task_id == m.task_id) {
            out.push(m);
        }
    }
    out
}

/// The first task `text` names by an exact key (what a branch is about).
pub fn task_of(text: &str, issues: &[ExternalRef], tasks: &[Task]) -> Option<i64> {
    resolve(text, issues, tasks)
        .into_iter()
        .find(|m| !m.confidence.is_suggestion())
        .map(|m| m.task_id)
}

fn exact(task_id: i64, key: &str, text: &str) -> Match {
    Match {
        task_id,
        key: key.to_string(),
        confidence: Confidence::Observed,
        reason: format!("{text} names {key}"),
    }
}

/// `T-<n>` keys in `text` (koon's own task keys), case-insensitive.
fn local_keys(text: &str) -> Vec<(i64, String)> {
    let upper = text.to_uppercase();
    upper
        .match_indices("T-")
        .filter(|(i, _)| *i == 0 || !upper.as_bytes()[i - 1].is_ascii_alphanumeric())
        .filter_map(|(i, _)| {
            let digits: String = upper[i + 2..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let id = digits.parse().ok()?;
            Some((id, format!("T-{digits}")))
        })
        .collect()
}

/// Whether `text` contains `key` as a whole key: `ABC-142` in `feat/ABC-142-jdbc`, not
/// in `ABC-1420` nor `XABC-142`.
fn names(text: &str, key: &str) -> bool {
    let (text, key) = (text.to_uppercase(), key.to_uppercase());
    if key.is_empty() {
        return false;
    }
    text.match_indices(&key).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + key.len()..].chars().next();
        !before.is_some_and(|c| c.is_ascii_alphanumeric())
            && !after.is_some_and(|c| c.is_ascii_alphanumeric())
    })
}

/// A suggestion from title words: `feat/jdbc-number-types` and "JDBC NUMBER types".
fn by_words(text: &str, task: &Task) -> Option<Match> {
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= MIN_WORD)
            .map(str::to_string)
            .collect()
    };
    let in_text = words(text);
    let title = words(&task.title);
    let shared: Vec<&String> = title.iter().filter(|w| in_text.contains(w)).collect();
    // Most of the title must be there, and at least two words of it.
    let enough = shared.len() >= MIN_SHARED && shared.len() * 2 >= title.len();
    enough.then(|| {
        let key = shared
            .iter()
            .map(|w| w.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        Match {
            task_id: task.id,
            reason: format!("{text} shares \"{key}\" with T-{}", task.id),
            key,
            confidence: Confidence::Inferred,
        }
    })
}

/// Parses `S-6`, `s6` or `6`.
pub fn parse_id(text: &str, prefix: char) -> anyhow::Result<i64> {
    let trimmed = text.trim();
    let digits = trimmed
        .strip_prefix(prefix)
        .or_else(|| trimmed.strip_prefix(prefix.to_ascii_lowercase()))
        .map_or(trimmed, |rest| rest.trim_start_matches('-'));
    digits
        .parse()
        .map_err(|_| anyhow::anyhow!("'{text}' is not a valid id like {prefix}-3"))
}

#[cfg(test)]
mod tests {
    use super::{Match, resolve, task_of};
    use crate::store::{Confidence, ExternalRef, StatusCategory, Task, TaskStatus};

    fn task(id: i64, title: &str) -> Task {
        Task {
            id,
            title: title.into(),
            description: None,
            status: TaskStatus::Todo,
            source: "local".into(),
            created_at: 0,
            updated_at: 0,
            done_at: None,
        }
    }

    fn issue(task_id: i64, key: &str) -> ExternalRef {
        ExternalRef {
            id: task_id,
            task_id: Some(task_id),
            provider: "jira".into(),
            key: key.into(),
            title: String::new(),
            status: String::new(),
            status_category: StatusCategory::Todo,
            priority: None,
            url: None,
            updated_at: None,
            fetched_at: 0,
        }
    }

    fn ids(found: &[Match]) -> Vec<(i64, Confidence)> {
        found.iter().map(|m| (m.task_id, m.confidence)).collect()
    }

    #[test]
    fn keys_are_found_in_branches_pr_titles_and_commit_messages() {
        let tasks = [task(3, "Parser"), task(20, "Checks"), task(7, "JDBC types")];
        let issues = [issue(7, "ABC-142"), issue(20, "TASK-20")];
        for (text, want) in [
            ("feat/T-3-parser", 3),
            ("t-3", 3),
            ("ABC-142: JDBC number types", 7),
            ("fix(abc-142): rounding", 7),
            ("task-20 discovery", 20),
        ] {
            assert_eq!(task_of(text, &issues, &tasks), Some(want), "{text}");
        }
        for text in ["feat/ABT-3", "main", "ABC-1420 other", "XABC-142"] {
            assert_eq!(task_of(text, &issues, &tasks), None, "{text}");
        }
    }

    #[test]
    fn a_key_match_says_why_and_is_observed() {
        let found = resolve(
            "feat/ABC-142-jdbc",
            &[issue(7, "ABC-142")],
            &[task(7, "JDBC")],
        );
        assert_eq!(ids(&found), [(7, Confidence::Observed)]);
        assert_eq!(found[0].reason, "feat/ABC-142-jdbc names ABC-142");
    }

    #[test]
    fn shared_title_words_are_only_a_suggestion() {
        let tasks = [task(7, "JDBC number types"), task(8, "Webhook retries")];
        let found = resolve("feat/jdbc-number-mapping", &[], &tasks);
        assert_eq!(ids(&found), [(7, Confidence::Inferred)]);
        assert!(
            found[0].reason.contains("jdbc number"),
            "{}",
            found[0].reason
        );
        assert_eq!(
            task_of("feat/jdbc-number-mapping", &[], &tasks),
            None,
            "never a fact"
        );
    }

    #[test]
    fn an_exact_key_silences_the_guesses() {
        let tasks = [task(3, "Parser rewrite"), task(9, "Parser rewrite tests")];
        assert_eq!(
            ids(&resolve("feat/T-3-parser-rewrite", &[], &tasks)),
            [(3, Confidence::Observed)]
        );
    }

    #[test]
    fn a_key_for_a_task_that_does_not_exist_names_nothing() {
        assert!(resolve("feat/T-99", &[], &[task(3, "x")]).is_empty());
    }
}
