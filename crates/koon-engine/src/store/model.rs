//! Plain data types read from and written to the store.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Todo,
    InProgress,
    Done,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Done => "done",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "todo" => Some(Self::Todo),
            "in_progress" => Some(Self::InProgress),
            "done" => Some(Self::Done),
            _ => None,
        }
    }

    /// The next status when cycling with Space: todo → in progress → done → todo.
    pub fn next(self) -> Self {
        match self {
            Self::Todo => Self::InProgress,
            Self::InProgress => Self::Done,
            Self::Done => Self::Todo,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Todo => "Todo",
            Self::InProgress => "In progress",
            Self::Done => "Done",
        }
    }
}

/// Shared workflow category for local tasks and tracker issues.
pub type StatusCategory = TaskStatus;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub description: Option<String>,
    pub status: TaskStatus,
    pub source: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// When it was marked done (kept by the database); `None` while it is not.
    pub done_at: Option<i64>,
}

impl Task {
    /// Short identifier shown to people: `T-3`.
    pub fn key(&self) -> String {
        format!("T-{}", self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlanStep {
    pub id: i64,
    pub task_id: i64,
    pub position: i64,
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    /// A live process was started by `koon` and has not exited yet.
    Running,
    /// The process exited and its exit code was observed.
    Exited,
    /// The end was not observed (koon was stopped, or the machine restarted).
    Unknown,
}

impl SessionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Exited => "exited",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "running" => Some(Self::Running),
            "exited" => Some(Self::Exited),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Session {
    pub id: i64,
    pub task_id: Option<i64>,
    pub agent: String,
    pub title: String,
    pub created_at: i64,
    pub last_seen_at: i64,
    pub pid: Option<i64>,
    pub exit_code: Option<i64>,
    pub state: SessionState,
    /// The agent's own session id, used to resume. `None` when it is not known for sure.
    pub native_ref: Option<String>,
    pub archived: bool,
}

impl Session {
    /// Short identifier shown to people: `S-6`.
    pub fn key(&self) -> String {
        format!("S-{}", self.id)
    }
}

/// An issue imported read-only from Jira, Linear or another tracker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExternalRef {
    pub id: i64,
    pub task_id: Option<i64>,
    pub provider: String,
    pub key: String,
    pub title: String,
    pub status: String,
    pub status_category: StatusCategory,
    pub priority: Option<String>,
    pub url: Option<String>,
    pub updated_at: Option<String>,
    pub fetched_at: i64,
}

/// Last sync of one tracker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SyncState {
    pub provider: String,
    pub last_attempt_at: Option<i64>,
    pub last_ok_at: Option<i64>,
    pub last_error: Option<String>,
}
