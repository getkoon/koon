//! What starting or resuming an agent session asks for.

use koon_adapters::agents::AgentKind;

/// Everything needed to start or resume an agent session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchRequest {
    New {
        agent: AgentKind,
        task_id: Option<i64>,
        prompt: Option<String>,
    },
    Resume {
        session_id: i64,
    },
    /// A saved launch (Command Recipes).
    Recipe(koon_adapters::recipes::Recipe),
    /// Another agent reviews a task's diff: an opinion, recorded as declared notes.
    Review {
        agent: AgentKind,
        task_id: i64,
        prompt: String,
    },
    /// A new session that starts from another one's history (Claude Code only).
    Fork {
        agent: AgentKind,
        id: String,
        cwd: std::path::PathBuf,
        title: String,
    },
    /// A session found on disk, possibly in another project: resumed in its own folder.
    Found {
        agent: AgentKind,
        id: String,
        cwd: std::path::PathBuf,
        title: String,
    },
}

impl LaunchRequest {
    /// The agent this request names, when it names one.
    pub fn agent(&self) -> Option<AgentKind> {
        match self {
            Self::New { agent, .. }
            | Self::Fork { agent, .. }
            | Self::Found { agent, .. }
            | Self::Review { agent, .. } => Some(*agent),
            Self::Resume { .. } | Self::Recipe(_) => None,
        }
    }
}
