//! Reading the start and the end of large JSONL files, and the last exchanges.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::agents::AgentKind;

/// Bytes read at each end of a session file.
pub const EDGE: u64 = 48 * 1024;

/// Complete lines in the first `EDGE` bytes and in the last `EDGE` bytes.
pub fn edges(path: &Path) -> Option<(Vec<String>, Vec<String>)> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut head = Vec::new();
    file.by_ref().take(EDGE).read_to_end(&mut head).ok()?;
    let head_lines = complete_lines(&head, false, len > EDGE);
    if len <= EDGE {
        return Some((head_lines.clone(), head_lines));
    }
    file.seek(SeekFrom::Start(len.saturating_sub(EDGE))).ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    Some((head_lines, complete_lines(&tail, true, false)))
}

/// Drops a partial first line (when cut at the start) and a partial last line.
fn complete_lines(bytes: &[u8], cut_start: bool, cut_end: bool) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines: Vec<&str> = text.lines().collect();
    if cut_start && !lines.is_empty() {
        lines.remove(0);
    }
    if cut_end && !text.ends_with('\n') {
        lines.pop();
    }
    lines.into_iter().map(str::to_string).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    You,
    Agent,
}

/// One message of the conversation, as plain text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exchange {
    pub speaker: Speaker,
    pub text: String,
}

/// How far back the preview looks: long tool outputs can fill the end of a file.
const PEEK_WINDOWS: [u64; 3] = [EDGE, 512 * 1024, 4 * 1024 * 1024];

/// The last messages of a session file (Quick Peek), oldest first, at most `count`.
pub fn peek(agent: AgentKind, file: &Path, count: usize) -> Vec<Exchange> {
    let mut messages = Vec::new();
    for window in PEEK_WINDOWS {
        let Some(lines) = tail(file, window) else {
            return Vec::new();
        };
        messages = lines
            .iter()
            .filter_map(|line| match agent {
                AgentKind::Claude => super::claude::message(line),
                AgentKind::Cursor => super::cursor::message(line),
                AgentKind::Codex | AgentKind::OpenCode => super::codex::message(line),
            })
            .collect();
        if messages.len() >= count {
            break;
        }
    }
    let skip = messages.len().saturating_sub(count);
    messages.into_iter().skip(skip).collect()
}

/// Complete lines in the last `window` bytes of a file.
fn tail(path: &Path, window: u64) -> Option<Vec<String>> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(window)))
        .ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(complete_lines(&bytes, len > window, false))
}

/// Text of a message `content`: a string, or the `text` parts of a list.
pub fn content_text(content: &serde_json::Value) -> Option<String> {
    let text = match content {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(parts) => parts
            .iter()
            .filter(|p| {
                matches!(
                    p.get("type").and_then(|t| t.as_str()),
                    Some("text" | "input_text" | "output_text")
                )
            })
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    let trimmed = text.trim();
    // Command wrappers, caveats and injected context are not what the person typed.
    (!trimmed.is_empty() && !trimmed.starts_with('<')).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::{EDGE, peek};
    use crate::agents::AgentKind;

    #[test]
    fn peek_looks_further_back_when_the_end_is_tool_output() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("s.jsonl");
        let mut file = std::fs::File::create(&path)?;
        writeln!(
            file,
            r#"{{"type":"user","message":{{"content":"first question"}}}}"#
        )?;
        writeln!(
            file,
            r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"an answer"}}]}}}}"#
        )?;
        let big = "x".repeat(usize::try_from(EDGE)? * 2);
        writeln!(
            file,
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","content":"{big}"}}]}}}}"#
        )?;
        let messages = peek(AgentKind::Claude, &path, 2);
        let texts: Vec<_> = messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts, ["first question", "an answer"]);
        Ok(())
    }
}
