//! OpenCode keeps one JSON file per message under
//! `~/.local/share/opencode/storage/message/<session>/`: assistant messages carry
//! `tokens` and `cost` as OpenCode computed them.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{Activity, Event, Step, Tokens};

/// The folder of a session's messages.
pub fn session_dir(session: &str) -> Option<PathBuf> {
    Some(
        dirs::home_dir()?
            .join(".local/share/opencode/storage/message")
            .join(session),
    )
}

/// `dir` is the session's message folder.
pub fn read(dir: &Path) -> Option<Activity> {
    let mut out = Activity::default();
    let mut cost = 0.0;
    let mut priced = false;
    // The newest message says whose turn it is: `(created ms, turn over)`.
    let mut newest: Option<(i64, bool)> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let Some(v) = std::fs::read_to_string(entry.path())
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        else {
            continue;
        };
        let created = v
            .pointer("/time/created")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let assistant = v.get("role").and_then(Value::as_str) == Some("assistant");
        // A finished answer that does not go on with tool calls ends the turn.
        let over = assistant
            && v.pointer("/time/completed").is_some()
            && v.get("finish")
                .and_then(Value::as_str)
                .is_some_and(|f| f != "tool-calls");
        if newest.is_none_or(|(at, _)| created >= at) {
            newest = Some((created, over));
        }
        if !assistant {
            continue;
        }
        if let Some(model) = v.get("modelID").and_then(Value::as_str) {
            out.model(model);
        }
        if let Some(t) = v.get("tokens") {
            let n = |p: &str| t.pointer(p).and_then(Value::as_u64).unwrap_or(0);
            out.tokens = out.tokens.plus(Tokens {
                input: n("/input"),
                output: n("/output"),
                cache_read: n("/cache/read"),
                cache_write: n("/cache/write"),
                reasoning: n("/reasoning"),
            });
        }
        if let Some(c) = v.get("cost").and_then(Value::as_f64) {
            cost += c;
            priced = true;
        }
    }
    out.cost = priced.then_some(cost);
    if let Some((created, over)) = newest {
        let step = if over {
            Step::TurnEnded
        } else {
            Step::TurnStarted
        };
        out.events.push(Event {
            at: Some(created / 1000),
            step,
        });
    }
    Some(out)
}
