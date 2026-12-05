//! The agent adapter contract: what koon reads or runs for each agent, through one entry
//! point per capability, all keyed by [`AgentKind`]:
//!
//! - sessions: `history::scan`        - exchanges: `history::peek`
//! - activity (tokens, files, commands, errors, turn state): `activity::read` / `recent`
//! - launch, resume, fork: `agents::launch_plan` / `resume_plan` / `fork_plan`
//! - hooks: `claude::hooks` (Claude Code only)
//!
//! What an agent does not expose is declared here, never faked, and shown by
//! `koon agents --support`. Verified on real sessions on 2026-12-04 (docs/agent-data.md).

use crate::agents::AgentKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Yes,
    /// Supported in part; the words say which part.
    Partly(&'static str),
    /// Not exposed by the agent; the words say why.
    No(&'static str),
}

/// The capabilities every adapter is measured against.
pub const CAPABILITIES: [&str; 8] = [
    "sessions",
    "attention",
    "tokens",
    "cost",
    "tool calls",
    "hooks",
    "resume",
    "fork",
];

/// One row per agent, in [`CAPABILITIES`] order.
pub fn support(kind: AgentKind) -> [Level; 8] {
    use Level::{No, Partly, Yes};
    match kind {
        AgentKind::Claude => [Yes, Yes, Yes, No("not written"), Yes, Yes, Yes, Yes],
        AgentKind::Codex => [
            Yes,
            Partly("turn events: running or your turn, no permission state"),
            Yes,
            No("not written"),
            Yes,
            No("its `notify` program is not set up by koon"),
            Yes,
            No("no fork flag"),
        ],
        AgentKind::OpenCode => [
            Partly("sessions launched from koon"),
            Partly("newest message: running or your turn"),
            Yes,
            Yes,
            No("not read yet"),
            No("no hook system"),
            Yes,
            No("no fork flag"),
        ],
        AgentKind::Cursor => [
            Partly("read only, from its transcripts"),
            No("no state written"),
            No("not written"),
            No("not written"),
            No("text only"),
            No("no hook system"),
            Partly("needs cursor-agent, absent here"),
            No("no fork flag"),
        ],
    }
}

pub fn mark(level: Level) -> String {
    match level {
        Level::Yes => "yes".to_string(),
        Level::Partly(why) => format!("partly: {why}"),
        Level::No(why) => format!("no: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_declares_every_capability_and_says_why_when_missing() {
        for kind in AgentKind::ALL {
            for level in support(kind) {
                if let Level::No(why) | Level::Partly(why) = level {
                    assert!(!why.is_empty(), "{kind:?} must say why");
                }
            }
        }
        assert_eq!(
            support(AgentKind::Claude)
                [CAPABILITIES.iter().position(|c| *c == "hooks").unwrap_or(0)],
            Level::Yes
        );
    }
}
