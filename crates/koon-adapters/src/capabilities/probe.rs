//! The on-demand MCP probe: does a server start, and which tools does it list? A local
//! server gets its configured environment plus only what a program needs to run (PATH,
//! HOME, TMPDIR, locale) — never koon's other variables (tokens, keys); a remote one is
//! asked without any credential, so a sign-in it needs shows as such. Run only after the
//! person saw the exact command and agreed.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::mcp::{Server, Transport};

/// How long a server has to answer.
const WAIT: Duration = Duration::from_secs(15);

const INITIALIZE: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"koon-probe","version":"1"}}}"#;
const INITIALIZED: &str = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
const TOOLS: &str = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;

/// What the probe found, as one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Started and listed its tools.
    Tools(Vec<String>),
    /// Answered `initialize` (a remote server lists tools only in a session).
    Answers,
    NeedsSignIn,
    Failed(String),
}

impl Outcome {
    pub fn line(&self, name: &str) -> String {
        match self {
            Self::Tools(tools) if tools.is_empty() => format!("{name}: starts, lists no tool"),
            Self::Tools(tools) => format!(
                "{name}: starts, {} tools — {}",
                tools.len(),
                tools.join(", ")
            ),
            Self::Answers => format!("{name}: answers"),
            Self::NeedsSignIn => format!("{name}: needs a sign-in (asked without credentials)"),
            Self::Failed(why) => format!("{name}: does not start — {why}"),
        }
    }
}

/// Variables of koon's own environment a local server may see.
const PASSED: [&str; 5] = ["PATH", "HOME", "TMPDIR", "LANG", "USER"];

pub fn probe(server: &Server) -> Outcome {
    let parent: Vec<(String, String)> = std::env::vars().collect();
    let parent: Vec<(&str, &str)> = parent
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    probe_with(server, &parent)
}

/// The probe, given koon's environment (`parent`): only `PASSED` of it reaches the server.
pub fn probe_with(server: &Server, parent: &[(&str, &str)]) -> Outcome {
    match &server.transport {
        Transport::Stdio { command, args, env } => {
            let allowed = parent.iter().filter(|(k, _)| PASSED.contains(k)).copied();
            let configured = env.iter().map(|(k, v)| (k.as_str(), v.0.as_str()));
            stdio(
                command,
                args,
                &allowed.chain(configured).collect::<Vec<_>>(),
            )
        }
        Transport::Remote { url } => remote(url),
    }
}

/// The command line a probe runs, as shown before it runs.
pub fn shown(server: &Server) -> String {
    match &server.transport {
        Transport::Stdio { command, args, .. } => std::iter::once(command)
            .chain(args)
            .map(|a| koon_engine::quote::shell(a))
            .collect::<Vec<_>>()
            .join(" "),
        Transport::Remote { url } => format!("POST initialize to {url}, without credentials"),
    }
}

fn stdio(command: &str, args: &[String], env: &[(&str, &str)]) -> Outcome {
    let child = Command::new(command)
        .args(args)
        .env_clear()
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(err) => return Outcome::Failed(err.to_string()),
    };
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Outcome::Failed("no pipes".into());
    };
    // Lines arrive on a thread, so a silent server cannot hold the probe.
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    let deadline = Instant::now() + WAIT;
    let reply = |id: u64| -> Option<serde_json::Value> {
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let line = rx.recv_timeout(left).ok()?;
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            if value.get("id").and_then(serde_json::Value::as_u64) == Some(id) {
                return Some(value);
            }
        }
        None
    };
    let outcome = (|| {
        writeln!(stdin, "{INITIALIZE}").ok()?;
        reply(1)?;
        writeln!(stdin, "{INITIALIZED}\n{TOOLS}").ok()?;
        Some(tools(&reply(2)?))
    })();
    let _killed = child.kill();
    let _reaped = child.wait();
    outcome.unwrap_or_else(|| Outcome::Failed(format!("no answer within {} s", WAIT.as_secs())))
}

fn tools(reply: &serde_json::Value) -> Outcome {
    let names = reply
        .pointer("/result/tools")
        .and_then(serde_json::Value::as_array)
        .map(|tools| {
            tools
                .iter()
                .filter_map(|t| t.get("name")?.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Outcome::Tools(names)
}

/// `initialize` posted with no header but the content types: never a credential.
fn remote(url: &str) -> Outcome {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(WAIT))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let answer = agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .send(INITIALIZE);
    match answer {
        Ok(r) if matches!(r.status().as_u16(), 401 | 403) => Outcome::NeedsSignIn,
        Ok(r) if r.status().is_success() => Outcome::Answers,
        Ok(r) => Outcome::Failed(format!("HTTP {}", r.status().as_u16())),
        Err(err) => Outcome::Failed(err.to_string()),
    }
}
