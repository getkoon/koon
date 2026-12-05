//! Codex rollouts: `token_count` events carry the running total (the last one counts),
//! `function_call` / `custom_tool_call` items the tool calls (patches name their files),
//! `function_call_output` the results (a non-zero exit code is an error).

use serde_json::Value;

use super::{Activity, Event, Step, Tokens};

pub fn parse(lines: impl Iterator<Item = String>) -> Activity {
    let mut out = Activity::default();
    for line in lines {
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let at = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(koon_engine::time::parse_iso);
        let Some(p) = v.get("payload") else { continue };
        match (
            v.get("type").and_then(Value::as_str),
            p.get("type").and_then(Value::as_str),
        ) {
            (Some("turn_context"), _) => {
                if let Some(model) = p.get("model").and_then(Value::as_str) {
                    out.model(model);
                }
            }
            (_, Some("token_count")) => {
                if let Some(total) = p.pointer("/info/total_token_usage") {
                    out.tokens = totals(total);
                }
            }
            (_, Some("task_started")) => out.events.push(Event {
                at,
                step: Step::TurnStarted,
            }),
            (_, Some("task_complete" | "turn_aborted")) => out.events.push(Event {
                at,
                step: Step::TurnEnded,
            }),
            (_, Some("function_call" | "custom_tool_call")) => call(&mut out, p, at),
            (_, Some("function_call_output" | "custom_tool_call_output")) => {
                output(&mut out, p, at)
            }
            (_, Some("message")) if p.get("role").and_then(Value::as_str) == Some("user") => {
                out.events.push(Event {
                    at,
                    step: Step::Prompt,
                });
            }
            _ => {}
        }
    }
    out
}

fn totals(total: &Value) -> Tokens {
    let n = |k: &str| total.get(k).and_then(Value::as_u64).unwrap_or(0);
    let cached = n("cached_input_tokens");
    let written = n("cache_write_input_tokens");
    Tokens {
        // Codex counts cached tokens inside the input (cache writes assumed so too:
        // never seen non-zero), so the total stays Codex's own `total_tokens`.
        input: n("input_tokens").saturating_sub(cached + written),
        output: n("output_tokens").saturating_sub(n("reasoning_output_tokens")),
        cache_read: cached,
        cache_write: written,
        reasoning: n("reasoning_output_tokens"),
    }
}

fn call(out: &mut Activity, p: &Value, at: Option<i64>) {
    let name = p
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("tool")
        .to_string();
    let text = p
        .get("arguments")
        .or_else(|| p.get("input"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let files = super::patched_files(&text.replace("\\n", "\n"));
    for f in &files {
        out.wrote(f);
    }
    let command = serde_json::from_str::<Value>(text).ok().and_then(|args| {
        match args.get("command").or_else(|| args.get("cmd")) {
            Some(Value::Array(parts)) => Some(
                parts
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            Some(Value::String(c)) => Some(c.clone()),
            _ => None,
        }
    });
    let target = command.or_else(|| files.first().cloned());
    let name = if target
        .as_deref()
        .is_some_and(|t| !files.contains(&t.to_string()))
        && name != "apply_patch"
    {
        "shell".to_string()
    } else {
        name
    };
    out.events.push(Event {
        at,
        step: Step::Tool { name, target },
    });
}

fn output(out: &mut Activity, p: &Value, at: Option<i64>) {
    let text = match p.get("output") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => return,
    };
    let failed = ["Exit code: ", "exit code: ", "Process exited with code "]
        .iter()
        .find_map(|m| text.split(m).nth(1))
        .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|code| code.parse::<i64>().ok())
        .is_some_and(|code| code != 0);
    if failed {
        out.events.push(Event {
            at,
            step: Step::Error {
                text: koon_engine::fit::line(&text, 160),
            },
        });
    }
}
