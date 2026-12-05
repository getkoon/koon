//! Claude Code transcripts: `message.usage` on each assistant line (one response can
//! span several lines with the same id: counted once), `tool_use` items, `tool_result`
//! items marked `is_error`.

use std::collections::HashSet;

use serde_json::Value;

use super::{Activity, Event, Step, Tokens};

/// Tools that write a file, and the input key that names it.
const WRITERS: [&str; 4] = ["Write", "Edit", "MultiEdit", "NotebookEdit"];

pub fn parse(lines: impl Iterator<Item = String>) -> Activity {
    let mut out = Activity::default();
    let mut counted: HashSet<String> = HashSet::new();
    for line in lines {
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let at = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(koon_engine::time::parse_iso);
        let Some(message) = v.get("message") else {
            continue;
        };
        match v.get("type").and_then(Value::as_str) {
            Some("assistant") => assistant(&mut out, message, at, &mut counted),
            Some("user") => user(&mut out, message, at),
            _ => {}
        }
    }
    out
}

fn assistant(out: &mut Activity, message: &Value, at: Option<i64>, counted: &mut HashSet<String>) {
    if let Some(model) = message.get("model").and_then(Value::as_str) {
        out.model(model);
    }
    let id = message
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if let Some(usage) = message.get("usage")
        && (id.is_empty() || counted.insert(id))
    {
        let n = |k: &str| usage.get(k).and_then(Value::as_u64).unwrap_or(0);
        out.tokens = out.tokens.plus(Tokens {
            input: n("input_tokens"),
            output: n("output_tokens"),
            cache_read: n("cache_read_input_tokens"),
            cache_write: n("cache_creation_input_tokens"),
            reasoning: 0,
        });
    }
    let items = message
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for item in items.filter(|i| i.get("type").and_then(Value::as_str) == Some("tool_use")) {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("tool")
            .to_string();
        let input = item.get("input");
        let field = |k: &str| {
            input
                .and_then(|i| i.get(k))
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let target = if WRITERS.contains(&name.as_str()) {
            let file = field("file_path").or_else(|| field("notebook_path"));
            if let Some(f) = &file {
                out.wrote(f);
            }
            file
        } else {
            field("command").or_else(|| field("file_path"))
        };
        out.events.push(Event {
            at,
            step: Step::Tool { name, target },
        });
    }
}

fn user(out: &mut Activity, message: &Value, at: Option<i64>) {
    match message.get("content") {
        Some(Value::String(_)) => out.events.push(Event {
            at,
            step: Step::Prompt,
        }),
        Some(Value::Array(items)) => {
            for item in items {
                let error = item.get("type").and_then(Value::as_str) == Some("tool_result")
                    && item.get("is_error").and_then(Value::as_bool) == Some(true);
                if error {
                    let text =
                        crate::history::content_text(item.get("content").unwrap_or(&Value::Null))
                            .unwrap_or_default();
                    out.events.push(Event {
                        at,
                        step: Step::Error {
                            text: koon_engine::fit::line(&text, 160),
                        },
                    });
                }
                if item.get("type").and_then(Value::as_str) == Some("text") {
                    out.events.push(Event {
                        at,
                        step: Step::Prompt,
                    });
                }
            }
        }
        _ => {}
    }
}
