//! Failure Handoff: from a failing check to its fix in one key. The agent gets a compact
//! block — the check, its command and exit code, the commit, the failing tests and the
//! lines that matter — pasted, never submitted: koon prepares, the person sends.

use crate::store::Evidence;

/// Words that mark where a failure is told in a runner's output.
const MARKERS: [&str; 8] = [
    "FAILED", "failed", "error", "Error", "panicked", "assert", "✕", "FAIL",
];

/// The block handed to the agent.
pub fn block(task_key: &str, evidence: &Evidence, command: Option<&str>, lines: usize) -> String {
    let output = evidence.output.as_deref().unwrap_or_default();
    let mut out = format!("Failure on {task_key}: {}", evidence.label);
    if let Some(command) = command {
        out.push_str(&format!("\nCommand: {command}"));
    }
    let exit = evidence
        .exit_code
        .map_or_else(|| "unknown".to_string(), |c| c.to_string());
    let commit: String = evidence
        .commit_sha
        .as_deref()
        .unwrap_or("?")
        .chars()
        .take(7)
        .collect();
    out.push_str(&format!("\nExit code: {exit} · at commit {commit}"));
    if let Some((passed, total)) = evidence.counts {
        out.push_str(&format!(" · {passed}/{total} passed"));
    }
    let failing = failing_tests(output);
    if !failing.is_empty() {
        out.push_str("\nFailing tests:");
        for name in &failing {
            out.push_str(&format!("\n- {name}"));
        }
    }
    let relevant = relevant(output, lines);
    if !relevant.is_empty() {
        out.push_str("\nOutput (trimmed to the failure):\n```\n");
        out.push_str(&relevant.join("\n"));
        out.push_str("\n```");
    }
    out
}

/// Names of the failing tests: cargo (`test a::b ... FAILED`), pytest (`FAILED t.py::x`),
/// jest and vitest (`✕ name`).
pub fn failing_tests(output: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in output.lines().map(str::trim) {
        let name = line
            .strip_prefix("test ")
            .and_then(|rest| rest.strip_suffix(" ... FAILED"))
            .or_else(|| {
                line.strip_prefix("FAILED ")
                    .map(|r| r.split(" - ").next().unwrap_or(r))
            })
            .or_else(|| line.strip_prefix("✕ "));
        if let Some(name) = name.map(str::trim).filter(|n| !n.is_empty())
            && !names.iter().any(|n| n == name)
        {
            names.push(name.to_string());
        }
    }
    names
}

/// At most `limit` lines, from the first that tells the failure; the end of the output
/// when none does.
pub fn relevant(output: &str, limit: usize) -> Vec<&str> {
    let lines: Vec<&str> = output.lines().collect();
    let start = lines
        .iter()
        .position(|l| MARKERS.iter().any(|m| l.contains(m)))
        .unwrap_or_else(|| lines.len().saturating_sub(limit));
    lines[start..].iter().take(limit).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::{block, failing_tests, relevant};
    use crate::store::{Evidence, NoteSource};

    const CARGO: &str = "running 3 tests\ntest parser::ok ... ok\ntest parser::number_scale ... FAILED\n\
        test parser::empty ... ok\n\nfailures:\n\n---- parser::number_scale stdout ----\n\
        thread 'parser::number_scale' panicked at src/parser.rs:42:9:\nassertion `left == right` failed\n  left: 2\n right: 4\n\n\
        test result: FAILED. 2 passed; 1 failed; 0 ignored";

    fn failed(output: &str) -> Evidence {
        Evidence {
            id: 1,
            task_id: Some(3),
            branch: None,
            label: "Unit tests".into(),
            passed: false,
            commit_sha: Some("a82f3c1aaaa".into()),
            fingerprint: Some("fp".into()),
            at: 0,
            source: NoteSource::Verified,
            duration_ms: Some(900),
            counts: Some((2, 3)),
            output: Some(output.into()),
            exit_code: Some(101),
        }
    }

    #[test]
    fn the_block_names_the_check_command_exit_commit_and_failing_tests() {
        let text = block("T-3", &failed(CARGO), Some("cargo test"), 40);
        for expected in [
            "Failure on T-3: Unit tests",
            "Command: cargo test",
            "Exit code: 101 · at commit a82f3c1 · 2/3 passed",
            "- parser::number_scale",
            "panicked at src/parser.rs:42:9",
        ] {
            assert!(text.contains(expected), "missing {expected}:\n{text}");
        }
        assert!(
            !text.contains("parser::ok"),
            "passing tests are left out:\n{text}"
        );
    }

    #[test]
    fn failing_tests_are_read_from_cargo_pytest_and_jest() {
        assert_eq!(failing_tests(CARGO), ["parser::number_scale"]);
        let pytest = "FAILED tests/test_db.py::test_scale - AssertionError: 2 != 4";
        assert_eq!(failing_tests(pytest), ["tests/test_db.py::test_scale"]);
        assert_eq!(
            failing_tests("  ✕ rounds numbers (3 ms)"),
            ["rounds numbers (3 ms)"]
        );
    }

    #[test]
    fn the_output_is_trimmed_to_the_failure_and_the_limit() {
        let noise: String = (0..200).map(|i| format!("compiling crate {i}\n")).collect();
        let output = format!("{noise}error[E0308]: mismatched types\n --> src/a.rs:1:1\nmore");
        let lines = relevant(&output, 2);
        assert_eq!(
            lines,
            ["error[E0308]: mismatched types", " --> src/a.rs:1:1"]
        );
        assert_eq!(relevant("a\nb\nc", 2), ["b", "c"], "no marker: the end");
    }
}
