//! What a session did, read from its own transcript: tokens and cost (when the agent
//! writes them), the files it wrote, the commands it ran, the errors it met — in order.
//! The one reader of agent activity (Automatic Checkpoints use it). Only what the agent
//! wrote down is reported; nothing is estimated.

mod claude;
mod codex;
pub mod opencode;

use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::Path;

use crate::agents::AgentKind;

/// Tokens as the agent counted them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub reasoning: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write + self.reasoning
    }

    pub fn plus(self, other: Self) -> Self {
        Self {
            input: self.input + other.input,
            output: self.output + other.output,
            cache_read: self.cache_read + other.cache_read,
            cache_write: self.cache_write + other.cache_write,
            reasoning: self.reasoning + other.reasoning,
        }
    }
}

/// One thing the agent did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// A tool call; `target` is the file or the command when there is one.
    Tool {
        name: String,
        target: Option<String>,
    },
    /// A tool call that failed (as the agent's transcript says).
    Error { text: String },
    /// A message of the person.
    Prompt,
    /// The agent started a turn (Codex `task_started`).
    TurnStarted,
    /// The agent ended its turn (Codex `task_complete`, `turn_aborted`).
    TurnEnded,
}

/// A step and when it happened (when the transcript dates it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub at: Option<i64>,
    pub step: Step,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Activity {
    pub tokens: Tokens,
    /// Cost in US dollars when the agent writes it (OpenCode); never estimated.
    pub cost: Option<f64>,
    pub models: Vec<String>,
    /// Files written, each once, in the order of their last write.
    pub files: Vec<String>,
    pub events: Vec<Event>,
}

impl Activity {
    fn wrote(&mut self, file: &str) {
        self.files.retain(|f| f != file);
        self.files.push(file.to_string());
    }

    fn model(&mut self, model: &str) {
        if !model.is_empty() && !self.models.iter().any(|m| m == model) {
            self.models.push(model.to_string());
        }
    }

    /// The commands run, oldest first.
    pub fn commands(&self) -> Vec<&str> {
        self.events
            .iter()
            .filter_map(|e| match &e.step {
                Step::Tool {
                    name,
                    target: Some(t),
                } if is_command(name) => Some(t.as_str()),
                _ => None,
            })
            .collect()
    }

    /// What happened from `at` on (a turn): files written, commands run, errors.
    pub fn since(&self, at: i64) -> Turn {
        let mut turn = Turn::default();
        for e in self.events.iter().filter(|e| e.at.is_some_and(|t| t >= at)) {
            match &e.step {
                Step::Tool {
                    name,
                    target: Some(t),
                } if is_writer(name) => {
                    turn.files.retain(|f| f != t);
                    turn.files.push(t.clone());
                }
                Step::Tool { name, .. } if is_command(name) => turn.commands += 1,
                Step::Error { .. } => turn.errors += 1,
                _ => {}
            }
        }
        turn
    }

    pub fn errors(&self) -> usize {
        self.events
            .iter()
            .filter(|e| matches!(e.step, Step::Error { .. }))
            .count()
    }

    /// Whether the agent's own events say it finished its turn: `None` when the
    /// transcript holds no turn events (Claude Code reports its state elsewhere).
    pub fn turn_over(&self) -> Option<bool> {
        self.events.iter().rev().find_map(|e| match e.step {
            Step::TurnStarted => Some(false),
            Step::TurnEnded => Some(true),
            _ => None,
        })
    }
}

/// What one stretch of a session did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub files: Vec<String>,
    pub commands: usize,
    pub errors: usize,
}

fn is_writer(tool: &str) -> bool {
    matches!(
        tool,
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" | "apply_patch"
    )
}

fn is_command(tool: &str) -> bool {
    matches!(
        tool,
        "Bash" | "shell" | "exec_command" | "local_shell" | "bash"
    )
}

/// How much of the end of a transcript is read for what a live session does now.
pub const RECENT: u64 = 2 * 1024 * 1024;

/// The whole transcript (tokens need it all for Claude Code).
pub fn read(agent: AgentKind, file: &Path) -> Option<Activity> {
    match agent {
        AgentKind::OpenCode => opencode::read(file),
        _ => {
            let reader = std::io::BufReader::new(std::fs::File::open(file).ok()?);
            let lines = reader.lines().map_while(Result::ok);
            Some(parse(agent, lines))
        }
    }
}

/// Only the end of a transcript: what a live session is doing now. Tokens are partial
/// for Claude Code.
pub fn recent(agent: AgentKind, file: &Path) -> Option<Activity> {
    if agent == AgentKind::OpenCode {
        return opencode::read(file);
    }
    let mut f = std::fs::File::open(file).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(RECENT);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // A cut first line is not a line.
    let skip = usize::from(start > 0);
    let lines = text.lines().skip(skip).map(str::to_string);
    Some(parse(agent, lines))
}

pub fn parse(agent: AgentKind, lines: impl Iterator<Item = String>) -> Activity {
    match agent {
        AgentKind::Claude => claude::parse(lines),
        AgentKind::Codex => codex::parse(lines),
        // OpenCode is read from its message folder; Cursor writes text only.
        AgentKind::OpenCode | AgentKind::Cursor => Activity::default(),
    }
}

/// `*** Update File: src/a.rs` and its kin in an apply_patch text.
fn patched_files(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim().trim_start_matches(['"', '\'']);
            ["*** Update File: ", "*** Add File: ", "*** Delete File: "]
                .iter()
                .find_map(|p| l.strip_prefix(p))
                .map(|f| {
                    f.trim()
                        .trim_end_matches(['"', '\'', ',', '\\'])
                        .to_string()
                })
        })
        .collect()
}

#[cfg(test)]
mod tests;
