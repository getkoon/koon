//! Claude Code integration (P1): hooks, an MCP server, the status line, `koon init`.
//! Every entry point here must never break Claude Code: errors go to stderr and the
//! hook exits 0 so the session goes on.

mod checkpoint;
mod claims;
pub mod hooks;
pub mod init;
pub mod mcp;
pub mod statusline;

use std::path::{Path, PathBuf};

/// The directory Claude Code reports, else the current one.
pub fn dir_from(input: &serde_json::Value) -> PathBuf {
    input
        .get("cwd")
        .or_else(|| input.pointer("/workspace/current_dir"))
        .and_then(serde_json::Value::as_str)
        .map_or_else(
            || std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            PathBuf::from,
        )
}

/// Test runners whose success is recorded as observed evidence.
const RUNNERS: [&str; 14] = [
    "cargo test",
    "cargo nextest",
    "npm test",
    "npm run test",
    "pnpm test",
    "yarn test",
    "bun test",
    "pytest",
    "go test",
    "make test",
    "make verify",
    "vitest",
    "jest",
    "mvn test",
];

/// The part of a shell command that runs a test suite, if one does. Heredoc bodies are
/// text, not commands; a run piped into another command is left out, since the pipe's
/// status is the last command's and the tests' outcome is then unknown.
pub fn test_command(command: &str) -> Option<&str> {
    let mut heredoc_end: Option<String> = None;
    for line in command.lines() {
        if let Some(end) = &heredoc_end {
            if line.trim() == end {
                heredoc_end = None;
            }
            continue;
        }
        heredoc_end = heredoc_terminator(line);
        for chain in line
            .split(';')
            .flat_map(|c| c.split("&&"))
            .flat_map(|c| c.split("||"))
        {
            let mut piped = chain.split('|');
            let first = piped.next().unwrap_or_default().trim();
            if RUNNERS.iter().any(|r| first.starts_with(r)) && piped.next().is_none() {
                return Some(first);
            }
        }
    }
    None
}

/// The word that ends a heredoc started on this line (`<<'EOF'`, `<<EOF`, `<<-EOF`).
fn heredoc_terminator(line: &str) -> Option<String> {
    let rest = line
        .split_once("<<")?
        .1
        .trim_start_matches('-')
        .trim_start();
    let word: String = rest
        .trim_start_matches(['\'', '"'])
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!word.is_empty()).then_some(word)
}

/// Reads all of stdin as JSON (empty or invalid input becomes `null`).
pub fn read_stdin_json() -> serde_json::Value {
    let mut text = String::new();
    let _read = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text);
    serde_json::from_str(&text).unwrap_or(serde_json::Value::Null)
}

pub fn exists(path: &Path) -> bool {
    path.exists()
}

#[cfg(test)]
mod tests {
    use super::test_command;

    #[test]
    fn test_runners_are_recognised_and_named_by_what_ran() {
        assert_eq!(
            test_command("cargo test --all-targets"),
            Some("cargo test --all-targets")
        );
        assert_eq!(test_command("cd work && cargo test"), Some("cargo test"));
        assert_eq!(test_command("pytest -q"), Some("pytest -q"));
        assert_eq!(test_command("cargo build"), None);
        assert_eq!(test_command("echo cargo test is great"), None);
    }

    #[test]
    fn a_heredoc_is_text_not_a_command() {
        let script = "python3 - <<'EOF'\nprint('ok && cargo test')\nEOF\necho done";
        assert_eq!(test_command(script), None);
        let then = "python3 - <<'EOF'\nx = 1\nEOF\ncargo fmt && cargo test -q -p koon-engine";
        assert_eq!(test_command(then), Some("cargo test -q -p koon-engine"));
    }

    #[test]
    fn a_piped_run_says_nothing_about_its_outcome() {
        // `cargo test | tail` succeeds when tail does: the tests' outcome is unknown.
        assert_eq!(test_command("cargo test 2>&1 | tail -5"), None);
    }
}
