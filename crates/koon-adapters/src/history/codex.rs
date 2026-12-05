//! Codex: `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` (first line `session_meta` with
//! the id and cwd) and `~/.codex/session_index.jsonl` (the thread names).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::read::{Exchange, Speaker, content_text, edges};
use super::{AgentSession, modified};
use crate::agents::AgentKind;

pub fn scan(root: &Path) -> Vec<AgentSession> {
    let names = thread_names(&root.join("session_index.jsonl"));
    let mut stack = vec![root.join("sessions")];
    let mut found = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "jsonl")
                && let Some(session) = parse(&path, &names)
            {
                found.push(session);
            }
        }
    }
    found
}

fn thread_names(index: &Path) -> HashMap<String, String> {
    std::fs::read_to_string(index)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| {
            Some((
                v.get("id")?.as_str()?.to_string(),
                v.get("thread_name")?.as_str()?.to_string(),
            ))
        })
        .collect()
}

fn parse(file: &Path, names: &HashMap<String, String>) -> Option<AgentSession> {
    let (head, _) = edges(file)?;
    let meta: serde_json::Value = serde_json::from_str(head.first()?).ok()?;
    if meta.get("type")?.as_str()? != "session_meta" {
        return None;
    }
    let payload = meta.get("payload")?;
    let id = payload.get("id")?.as_str()?.to_string();
    let cwd = PathBuf::from(payload.get("cwd")?.as_str()?);
    let branch = payload
        .get("git")
        .and_then(|g| g.get("branch"))
        .and_then(|b| b.as_str())
        .map(str::to_string);
    let first_prompt = head.iter().find_map(|l| {
        message(l)
            .filter(|m| m.speaker == Speaker::You)
            .map(|m| m.text)
    });
    let title = names.get(&id).cloned().or(first_prompt)?;
    Some(AgentSession {
        agent: AgentKind::Codex,
        id,
        cwd,
        title: koon_engine::fit::line(&title, 120),
        branch,
        updated_at: modified(file)?,
        file: file.to_path_buf(),
    })
}

/// `response_item` messages from the user or the assistant, as plain text.
pub fn message(line: &str) -> Option<Exchange> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let payload = value.get("payload")?;
    if payload.get("type")?.as_str()? != "message" {
        return None;
    }
    let speaker = match payload.get("role")?.as_str()? {
        "user" => Speaker::You,
        "assistant" => Speaker::Agent,
        _ => return None,
    };
    let text = content_text(payload.get("content")?)?;
    Some(Exchange { speaker, text })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::scan;

    #[test]
    fn sessions_take_the_thread_name_and_the_cwd() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let day = root.path().join("sessions/2026/12/02");
        std::fs::create_dir_all(&day)?;
        let mut file = std::fs::File::create(day.join("rollout-x.jsonl"))?;
        writeln!(
            file,
            r#"{{"type":"session_meta","payload":{{"id":"019f","cwd":"/code/y","git":{{"branch":"main"}}}}}}"#
        )?;
        writeln!(
            file,
            r#"{{"type":"response_item","payload":{{"type":"message","role":"user","content":[{{"type":"input_text","text":"rename the crate"}}]}}}}"#
        )?;
        let sessions = scan(root.path());
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].title, "rename the crate");
        assert_eq!(sessions[0].branch.as_deref(), Some("main"));

        std::fs::write(
            root.path().join("session_index.jsonl"),
            r#"{"id":"019f","thread_name":"Rename the crate","updated_at":"x"}"#,
        )?;
        assert_eq!(scan(root.path())[0].title, "Rename the crate");
        Ok(())
    }
}
