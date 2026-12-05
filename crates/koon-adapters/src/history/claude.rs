//! Claude Code: `~/.claude/projects/<encoded cwd>/<session id>.jsonl`.

use std::path::{Path, PathBuf};

use super::read::{Exchange, Speaker, content_text, edges};
use super::{AgentSession, modified};
use crate::agents::AgentKind;

pub fn scan(root: &Path) -> Vec<AgentSession> {
    let Ok(projects) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let files: Vec<PathBuf> = projects
        .flatten()
        .filter(|p| p.path().is_dir())
        .flat_map(|p| std::fs::read_dir(p.path()).into_iter().flatten().flatten())
        .map(|f| f.path())
        .filter(|f| f.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    // Reading is I/O bound: a few threads, each on its own slice of files.
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let chunk = files.len().div_ceil(workers).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(chunk)
            .map(|slice| {
                scope.spawn(move || slice.iter().filter_map(|f| parse(f)).collect::<Vec<_>>())
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .flatten()
            .collect()
    })
}

fn parse(file: &Path) -> Option<AgentSession> {
    let id = file.file_stem()?.to_string_lossy().into_owned();
    let (head, tail) = edges(file)?;
    // Only lines that can hold what we need are decoded: tool output lines can be huge.
    let values = |lines: &[String]| -> Vec<serde_json::Value> {
        lines
            .iter()
            .filter(|l| {
                l.contains("\"type\":\"user\"")
                    || l.contains("-title\"")
                    || (l.contains("\"cwd\"") && l.len() < 4096)
            })
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    };
    let (head, tail) = (values(&head), values(&tail));
    let first_with = |key: &str| {
        head.iter()
            .find_map(|v| v.get(key).and_then(|c| c.as_str()).map(str::to_string))
    };
    let cwd = PathBuf::from(first_with("cwd")?);
    let branch = first_with("gitBranch").filter(|b| !b.is_empty() && b != "HEAD");
    let first_prompt = head.iter().find_map(user_text);
    let latest = |kind: &str, key: &str| {
        tail.iter()
            .chain(head.iter())
            .rev()
            .filter(|v| v.get("type").and_then(|t| t.as_str()) == Some(kind))
            .find_map(|v| v.get(key).and_then(|t| t.as_str()).map(str::to_string))
    };
    let title = latest("custom-title", "customTitle")
        .or_else(|| latest("ai-title", "aiTitle"))
        .or(first_prompt)?;
    Some(AgentSession {
        agent: AgentKind::Claude,
        id,
        cwd,
        title: koon_engine::fit::line(&title, 120),
        branch,
        updated_at: modified(file)?,
        file: file.to_path_buf(),
    })
}

fn user_text(value: &serde_json::Value) -> Option<String> {
    if value.get("type")?.as_str()? != "user" {
        return None;
    }
    content_text(value.get("message")?.get("content")?)
}

/// A user or assistant message as plain text (tool calls and results are left out).
pub fn message(line: &str) -> Option<Exchange> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let speaker = match value.get("type")?.as_str()? {
        "user" => Speaker::You,
        "assistant" => Speaker::Agent,
        _ => return None,
    };
    let text = content_text(value.get("message")?.get("content")?)?;
    Some(Exchange { speaker, text })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::{message, parse};
    use crate::history::Speaker;

    fn session_file(lines: &[&str]) -> anyhow::Result<(tempfile::TempDir, std::path::PathBuf)> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("abc-123.jsonl");
        let mut file = std::fs::File::create(&path)?;
        for line in lines {
            writeln!(file, "{line}")?;
        }
        Ok((dir, path))
    }

    #[test]
    fn title_prefers_the_custom_one_then_the_ai_one_then_the_first_prompt() -> anyhow::Result<()> {
        let user = r#"{"type":"user","cwd":"/code/x","gitBranch":"feat/a","message":{"role":"user","content":"fix the   login"}}"#;
        let caveat = r#"{"type":"user","cwd":"/code/x","message":{"role":"user","content":"<local-command-caveat>x</local-command-caveat>"}}"#;
        let ai = r#"{"type":"ai-title","aiTitle":"Login fix"}"#;
        let custom = r#"{"type":"custom-title","customTitle":"T-3 Login"}"#;

        let (_d, path) = session_file(&[caveat, user])?;
        let s = parse(&path).ok_or_else(|| anyhow::anyhow!("not parsed"))?;
        assert_eq!(s.title, "fix the login");
        assert_eq!(s.id, "abc-123");
        assert_eq!(s.cwd, std::path::PathBuf::from("/code/x"));
        assert_eq!(s.branch.as_deref(), Some("feat/a"));

        let (_d, path) = session_file(&[user, ai])?;
        assert_eq!(parse(&path).map(|s| s.title), Some("Login fix".into()));
        let (_d, path) = session_file(&[user, custom, ai])?;
        assert_eq!(parse(&path).map(|s| s.title), Some("T-3 Login".into()));
        Ok(())
    }

    #[test]
    fn a_file_without_any_prompt_is_not_a_session() -> anyhow::Result<()> {
        let (_d, path) = session_file(&[r#"{"type":"file-history-snapshot"}"#])?;
        assert!(parse(&path).is_none());
        Ok(())
    }

    #[test]
    fn messages_keep_text_and_drop_tool_parts() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash"},{"type":"text","text":"Done."}]}}"#;
        let m = message(line).map(|m| (m.speaker, m.text));
        assert_eq!(m, Some((Speaker::Agent, "Done.".into())));
        let tool_only =
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"ok"}]}}"#;
        assert!(message(tool_only).is_none());
    }
}
