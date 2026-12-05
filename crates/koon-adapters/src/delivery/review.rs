//! Review Inbox: the review threads on the person's pull requests that still need an
//! answer, read with a GraphQL query through `gh api` (a read), and the block that gives
//! them, with their place in the diff, to the agent of the task.

use serde_json::Value;

pub use koon_engine::pulls::Thread;

/// The query for the review threads of one pull request (read-only).
pub const QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { reviewThreads(first: 50) { nodes { isResolved path line comments(first: 1) { nodes { author { login } body diffHunk url } } } } } } }";

/// Owner and name of the repository of a pull request URL (`github.com/<o>/<r>/pull/n`).
pub fn repository(pr_url: &str) -> Option<(String, String)> {
    let rest = pr_url.split("github.com/").nth(1)?;
    let mut parts = rest.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    (!owner.is_empty() && !name.is_empty()).then(|| (owner.to_string(), name.to_string()))
}

/// The unresolved threads in a GraphQL answer; resolved ones are left out.
pub fn parse(pr_url: &str, json: &str) -> anyhow::Result<Vec<Thread>> {
    let value: Value = serde_json::from_str(json)?;
    let nodes = value
        .pointer("/data/repository/pullRequest/reviewThreads/nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("no review threads in the answer"))?;
    Ok(nodes
        .iter()
        .filter(|n| n.get("isResolved").and_then(Value::as_bool) == Some(false))
        .filter_map(|n| {
            let first = n.pointer("/comments/nodes/0")?;
            let text = |v: &Value, p: &str| {
                v.pointer(p)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            Some(Thread {
                pr_url: pr_url.to_string(),
                path: text(n, "/path"),
                line: n.get("line").and_then(Value::as_i64),
                author: text(first, "/author/login"),
                body: text(first, "/body"),
                hunk: text(first, "/diffHunk"),
                url: text(first, "/url"),
            })
        })
        .collect())
}

/// The block for the agent: each comment with its file:line and its diff hunk.
pub fn block(task_key: &str, pr_number: i64, threads: &[&Thread]) -> String {
    let mut out = format!(
        "Review comments to answer on PR #{pr_number} ({task_key}), {} unresolved:",
        threads.len()
    );
    for (i, t) in threads.iter().enumerate() {
        let place = t
            .line
            .map_or_else(|| t.path.clone(), |l| format!("{}:{l}", t.path));
        out.push_str(&format!(
            "\n\n{}. {place} — {}: {}",
            i + 1,
            t.author,
            t.body.trim()
        ));
        if !t.hunk.trim().is_empty() {
            out.push_str(&format!("\n```diff\n{}\n```", t.hunk.trim_end()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{block, parse, repository};

    const ANSWER: &str = r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"nodes":[
      {"isResolved":false,"path":"src/parser.rs","line":42,"comments":{"nodes":[
        {"author":{"login":"alice"},"body":"Keep the scale here.","diffHunk":"@@ -40,3 +40,4 @@\n-let s = 0;\n+let s = p.scale;","url":"https://github.com/o/r/pull/248#r1"}]}},
      {"isResolved":true,"path":"README.md","line":3,"comments":{"nodes":[
        {"author":{"login":"bob"},"body":"Typo","diffHunk":"","url":"u2"}]}}]}}}}}"#;

    #[test]
    fn unresolved_threads_are_read_with_file_line_and_hunk() -> anyhow::Result<()> {
        let threads = parse("https://github.com/o/r/pull/248", ANSWER)?;
        assert_eq!(threads.len(), 1, "the resolved thread is left out");
        assert_eq!(
            (threads[0].path.as_str(), threads[0].line),
            ("src/parser.rs", Some(42))
        );
        assert_eq!(threads[0].author, "alice");
        Ok(())
    }

    #[test]
    fn the_block_gives_each_comment_its_place_and_hunk() -> anyhow::Result<()> {
        let threads = parse("u", ANSWER)?;
        let refs: Vec<_> = threads.iter().collect();
        let text = block("ABC-142", 248, &refs);
        assert!(
            text.starts_with("Review comments to answer on PR #248 (ABC-142), 1 unresolved:"),
            "{text}"
        );
        assert!(
            text.contains("1. src/parser.rs:42 — alice: Keep the scale here."),
            "{text}"
        );
        assert!(text.contains("```diff\n@@ -40,3 +40,4 @@"), "{text}");
        Ok(())
    }

    #[test]
    fn the_repository_comes_from_the_pull_request_url() {
        assert_eq!(
            repository("https://github.com/acme/shop/pull/7"),
            Some(("acme".into(), "shop".into()))
        );
        assert_eq!(repository("https://example.com/x"), None);
    }
}
