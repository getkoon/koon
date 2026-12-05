//! `koon cloud`: agent sessions running in the cloud, shown with their source and
//! read-only. Codex Cloud is read through the `codex` CLI, which keeps its own
//! credentials: koon reads no token and sends nothing anywhere (docs/agent-data.md).

use anyhow::Result;
use serde_json::Value;

/// A cloud task as listed by its agent.
#[derive(Debug, PartialEq, Eq)]
pub struct CloudTask {
    pub id: String,
    pub title: String,
    pub status: String,
}

/// `codex cloud list --json` gives `{tasks: [...], cursor}`. Field names are read
/// tolerantly: the listing was verified on an account with no task yet.
pub fn parse(json: &str) -> Option<Vec<CloudTask>> {
    let value: Value = serde_json::from_str(json).ok()?;
    let text = |t: &Value, keys: &[&str]| {
        keys.iter()
            .find_map(|k| t.get(*k).and_then(Value::as_str))
            .unwrap_or("?")
            .to_string()
    };
    Some(
        value
            .get("tasks")?
            .as_array()?
            .iter()
            .map(|t| CloudTask {
                id: text(t, &["id", "task_id"]),
                title: text(t, &["title", "name"]),
                status: text(t, &["status", "state"]),
            })
            .collect(),
    )
}

pub fn run() -> Result<()> {
    println!("Codex Cloud (read through `codex cloud list`, its credentials stay in codex)");
    if koon::agents::find_in_path("codex").is_none() {
        println!("  codex is not installed");
    } else {
        let out = std::process::Command::new("codex")
            .args(["cloud", "list", "--json"])
            .output();
        match out
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| parse(&String::from_utf8_lossy(&o.stdout)))
        {
            None => println!("  not readable (not signed in to Codex Cloud?)"),
            Some(tasks) if tasks.is_empty() => println!("  no cloud task"),
            Some(tasks) => {
                for t in tasks {
                    println!(
                        "  {}  {}  {}   see: codex cloud diff {}",
                        t.status, t.title, t.id, t.id
                    );
                }
                println!(
                    "  read-only here: `codex cloud apply <id>` brings a task's changes, run by you"
                );
            }
        }
    }
    println!("\nClaude Code cloud sessions");
    println!("  no listing command: attach with `claude --cloud <id or url>`,");
    println!("  bring one here with `claude --teleport <id>`");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_tasks_are_read_with_their_status_and_an_empty_list_is_empty() {
        assert_eq!(parse(r#"{"tasks":[],"cursor":null}"#), Some(vec![]));
        let tasks = parse(r#"{"tasks":[{"id":"t1","title":"Fix CI","status":"ready"}]}"#);
        assert_eq!(
            tasks,
            Some(vec![CloudTask {
                id: "t1".into(),
                title: "Fix CI".into(),
                status: "ready".into()
            }])
        );
        assert_eq!(parse("not json"), None);
    }
}
