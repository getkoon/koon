//! Cursor: `~/.cursor/projects/<path>/agent-transcripts/<id>/<id>.jsonl`, one
//! `{role, message: {content}}` per line — no timestamp, no folder beyond the project
//! name (the path with `/` turned into `-`). Read only: title = first prompt, time = the
//! file's last write (docs/agent-data.md).

use std::path::{Path, PathBuf};

use super::read::{Exchange, Speaker, content_text, edges};
use super::{AgentSession, modified};
use crate::agents::AgentKind;

/// `root` is `~/.cursor/projects`.
pub fn scan(root: &Path) -> Vec<AgentSession> {
    let mut found = Vec::new();
    for project in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let Some(cwd) = unflatten(&project.file_name().to_string_lossy()) else {
            continue;
        };
        let transcripts = project.path().join("agent-transcripts");
        for chat in std::fs::read_dir(transcripts)
            .into_iter()
            .flatten()
            .flatten()
        {
            let id = chat.file_name().to_string_lossy().into_owned();
            let file = chat.path().join(format!("{id}.jsonl"));
            if let Some(session) = parse(&file, &id, &cwd) {
                found.push(session);
            }
        }
    }
    found
}

/// `Users-me-Documents-my-app` → `/Users/me/Documents/my-app`: each `-` is a `/` or a
/// `-` of a name; the folder that exists on disk decides. `None` when none does.
pub fn unflatten(name: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = name.split('-').filter(|p| !p.is_empty()).collect();
    walk(&PathBuf::from("/"), &parts)
}

fn walk(base: &Path, parts: &[&str]) -> Option<PathBuf> {
    if parts.is_empty() {
        return Some(base.to_path_buf());
    }
    // Longest folder name first: `my-app` before `my`.
    (1..=parts.len()).rev().find_map(|n| {
        let candidate = base.join(parts[..n].join("-"));
        candidate
            .is_dir()
            .then(|| walk(&candidate, &parts[n..]))
            .flatten()
    })
}

fn parse(file: &Path, id: &str, cwd: &Path) -> Option<AgentSession> {
    let (head, _) = edges(file)?;
    let title = head
        .iter()
        .filter_map(|l| message(l))
        .find(|m| m.speaker == Speaker::You)
        .map(|m| first_line(&m.text))?;
    Some(AgentSession {
        agent: AgentKind::Cursor,
        id: id.to_string(),
        cwd: cwd.to_path_buf(),
        title,
        branch: None,
        updated_at: modified(file)?,
        file: file.to_path_buf(),
    })
}

/// The first line, without the `<user_query>` wrapper Cursor puts around prompts.
fn first_line(text: &str) -> String {
    let text = text
        .replace("<user_query>", "")
        .replace("</user_query>", "");
    koon_engine::fit::line(text.trim().lines().next().unwrap_or_default(), 120)
}

pub fn message(line: &str) -> Option<Exchange> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let speaker = match value.get("role")?.as_str()? {
        "user" => Speaker::You,
        "assistant" => Speaker::Agent,
        _ => return None,
    };
    // Cursor wraps what the person typed in `<user_query>`: unwrapped before reading.
    let content = value.get("message")?.get("content")?.to_string();
    let content: serde_json::Value = serde_json::from_str(
        &content
            .replace("<user_query>", "")
            .replace("</user_query>", ""),
    )
    .ok()?;
    let text = content_text(&content)?;
    Some(Exchange { speaker, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_transcript_becomes_a_session_with_its_first_prompt() -> anyhow::Result<()> {
        let home = tempfile::tempdir()?;
        let app = home.path().join("my-app");
        std::fs::create_dir_all(&app)?;
        let flat = app
            .display()
            .to_string()
            .trim_start_matches('/')
            .replace('/', "-");
        let chat = home
            .path()
            .join("projects")
            .join(&flat)
            .join("agent-transcripts")
            .join("c1");
        std::fs::create_dir_all(&chat)?;
        std::fs::write(
            chat.join("c1.jsonl"),
            "{\"role\":\"user\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"<user_query>\\nFix the build\\n</user_query>\"}]}}\n{\"role\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Done\"}]}}\n",
        )?;
        let found = scan(&home.path().join("projects"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Fix the build");
        assert_eq!(found[0].cwd, app, "the dash inside my-app stays a dash");
        assert_eq!(found[0].agent, AgentKind::Cursor);
        Ok(())
    }

    #[test]
    fn a_project_whose_folder_is_gone_is_left_out() {
        assert_eq!(unflatten("Nowhere-at-all-xyz"), None);
    }
}
