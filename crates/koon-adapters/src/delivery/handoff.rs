//! Failed CI to Agent: the failing job, its step, the error lines and the commit, as a
//! block for the agent that wrote the code — pasted, never submitted, never posted.

use super::Failing;

/// The block for a failing CI job, from `gh run view <run> --log-failed`.
pub fn block(
    task_key: &str,
    failing: &Failing,
    head_sha: Option<&str>,
    log: &str,
    lines: usize,
) -> String {
    let parsed: Vec<(String, String)> = log.lines().map(split).collect();
    // The step where the error shows, else the last one that ran.
    let step = parsed
        .iter()
        .find(|(_, text)| is_error(text))
        .or_else(|| parsed.last())
        .map(|(step, _)| step.clone())
        .filter(|s| !s.is_empty());
    let text: String = parsed
        .iter()
        .map(|(_, t)| t.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let commit: String = head_sha.unwrap_or("?").chars().take(7).collect();
    let mut out = format!("CI failure on {task_key}: {}", failing.name);
    if let Some(step) = step {
        out.push_str(&format!(" · step \"{step}\""));
    }
    out.push_str(&format!(" · at commit {commit}"));
    if let Some(url) = &failing.url {
        out.push_str(&format!("\nJob: {url}"));
    }
    let relevant = koon_engine::verify::handoff::relevant(&text, lines);
    if !relevant.is_empty() {
        out.push_str("\nOutput (trimmed to the failure):\n```\n");
        out.push_str(&relevant.join("\n"));
        out.push_str("\n```");
    }
    out
}

fn is_error(text: &str) -> bool {
    ["error", "Error", "FAILED", "failed", "panicked", "assert"]
        .iter()
        .any(|m| text.contains(m))
}

/// `job<TAB>step<TAB>2026-12-03T10:00:00.1234567Z text` → (step, text).
fn split(line: &str) -> (String, String) {
    let mut parts = line.splitn(3, '\t');
    let (Some(_job), Some(step), Some(rest)) = (parts.next(), parts.next(), parts.next()) else {
        return (String::new(), line.to_string());
    };
    let text = match rest.split_once(' ') {
        Some((stamp, text)) if stamp.ends_with('Z') && stamp.contains('T') => text,
        _ => rest,
    };
    (step.to_string(), text.to_string())
}

#[cfg(test)]
mod tests {
    use super::block;
    use crate::delivery::Failing;

    const LOG: &str = "build-linux\tSet up job\t2026-12-03T10:00:00.1Z Runner ready\n\
        build-linux\tRun cargo test\t2026-12-03T10:01:00.1Z running 3 tests\n\
        build-linux\tRun cargo test\t2026-12-03T10:01:02.1Z test parser::scale ... FAILED\n\
        build-linux\tRun cargo test\t2026-12-03T10:01:02.2Z thread 'parser::scale' panicked at src/parser.rs:42:9\n\
        build-linux\tRun cargo test\t2026-12-03T10:01:03.0Z error: test failed";

    #[test]
    fn the_block_has_job_step_error_lines_and_commit() {
        let failing = Failing {
            name: "build-linux".into(),
            url: Some("https://github.com/o/r/actions/runs/901/job/77".into()),
        };
        let text = block("ABC-142", &failing, Some("c0ffee1aaaa"), LOG, 40);
        for expected in [
            "CI failure on ABC-142: build-linux · step \"Run cargo test\" · at commit c0ffee1",
            "Job: https://github.com/o/r/actions/runs/901/job/77",
            "test parser::scale ... FAILED",
            "panicked at src/parser.rs:42:9",
        ] {
            assert!(text.contains(expected), "missing {expected}:\n{text}");
        }
        assert!(
            !text.contains("2026-12-03T10:01"),
            "timestamps dropped:\n{text}"
        );
        assert!(
            !text.contains("Runner ready"),
            "trimmed to the failure:\n{text}"
        );
    }
}
