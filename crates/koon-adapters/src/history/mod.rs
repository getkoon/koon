//! Every agent session on this machine, whatever folder it started in: Claude Code
//! (`~/.claude/projects/*/<id>.jsonl`), Codex (`~/.codex/sessions/**/rollout-*.jsonl`)
//! and Cursor (`~/.cursor/projects/*/agent-transcripts`, read only).
//! Session files can weigh 100 MB: only their first and last bytes are read.

mod claude;
mod codex;
mod cursor;
mod live;
pub mod memory;
mod read;
pub mod search;
pub mod waiting;

use std::path::{Path, PathBuf};

use crate::agents::AgentKind;

pub use live::Live;
pub use read::{Exchange, Speaker, content_text, peek};

/// One session found on disk.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AgentSession {
    pub agent: AgentKind,
    /// The agent's own id: what `claude --resume` / `codex resume` take.
    pub id: String,
    /// The folder the session ran in; resuming happens there.
    pub cwd: PathBuf,
    /// Custom title, else the agent's title, else the first prompt.
    pub title: String,
    pub branch: Option<String>,
    /// Last write to the session file (Unix seconds).
    pub updated_at: i64,
    pub file: PathBuf,
}

impl AgentSession {
    /// The project's name: the last part of the folder.
    pub fn project(&self) -> String {
        self.cwd.file_name().map_or_else(
            || self.cwd.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }
}

/// Where each agent keeps its sessions.
#[derive(Clone, Debug)]
pub struct Roots {
    pub claude: PathBuf,
    pub codex: PathBuf,
    /// `~/.cursor/projects`.
    pub cursor: PathBuf,
    /// `~/.claude/sessions`: one file per running Claude Code process.
    pub live: PathBuf,
}

impl Roots {
    pub fn home() -> Option<Self> {
        let home = dirs::home_dir()?;
        Some(Self {
            claude: home.join(".claude").join("projects"),
            codex: home.join(".codex"),
            cursor: home.join(".cursor").join("projects"),
            live: home.join(".claude").join("sessions"),
        })
    }
}

/// All sessions whose folder still exists, newest first.
pub fn scan(roots: &Roots) -> Vec<AgentSession> {
    let mut all: Vec<AgentSession> = claude::scan(&roots.claude)
        .into_iter()
        .chain(codex::scan(&roots.codex))
        .chain(cursor::scan(&roots.cursor))
        .filter(|s| s.cwd.is_dir())
        .collect();
    all.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
    all
}

/// What was found on disk: the sessions and which of them run right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub sessions: Vec<AgentSession>,
    pub live: Vec<Live>,
    /// Sessions waiting for the person in every project (from the hooks).
    pub waiting: Vec<koon_engine::store::Waiting>,
    /// Decisions, dead ends, next steps of every project.
    pub memory: Vec<memory::MemoryItem>,
}

impl Snapshot {
    pub fn live_of(&self, id: &str) -> Option<&Live> {
        self.live.iter().find(|l| l.session_id == id)
    }

    pub fn waiting_of(&self, agent: &str, id: &str) -> Option<&koon_engine::store::Waiting> {
        self.waiting
            .iter()
            .find(|w| w.agent == agent && w.native_ref == id)
    }
}

/// The running Claude Code processes, as they report themselves.
pub fn live_now(roots: &Roots) -> Vec<Live> {
    live::scan(&roots.live, crate::agents::is_alive)
}

/// The same sessions, with the last write of the live ones read again (cheap: one stat
/// per live session), so a growing transcript is followed between two full scans.
pub fn refreshed(sessions: &[AgentSession], live: &[Live]) -> Vec<AgentSession> {
    sessions
        .iter()
        .map(|s| {
            let is_live = live.iter().any(|l| l.session_id == s.id);
            match modified(&s.file).filter(|_| is_live) {
                Some(updated_at) => AgentSession {
                    updated_at,
                    ..s.clone()
                },
                None => s.clone(),
            }
        })
        .collect()
}

/// The last list of sessions, kept so the next start shows it at once (the scan then
/// refreshes it in the background).
pub fn cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("sessions-cache.json")
}

pub fn write_cache(data_dir: &Path, sessions: &[AgentSession]) -> anyhow::Result<()> {
    let path = cache_path(data_dir);
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(sessions)?)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// The cached list; empty when there is none or it cannot be read.
pub fn read_cache(data_dir: &Path) -> Vec<AgentSession> {
    std::fs::read(cache_path(data_dir))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Modification time of a file in Unix seconds.
fn modified(path: &Path) -> Option<i64> {
    let time = std::fs::metadata(path).ok()?.modified().ok()?;
    let secs = time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    i64::try_from(secs).ok()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{AgentSession, Live, refreshed};
    use crate::agents::AgentKind;

    #[test]
    fn only_live_sessions_get_their_last_write_read_again() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("a.jsonl");
        std::fs::write(&file, "{}\n")?;
        let session = |id: &str| AgentSession {
            agent: AgentKind::Claude,
            id: id.into(),
            cwd: PathBuf::from("/x"),
            title: "t".into(),
            branch: None,
            updated_at: 1,
            file: file.clone(),
        };
        let live = [Live {
            pid: 1,
            session_id: "a".into(),
            cwd: None,
            status: "busy".into(),
        }];
        let out = refreshed(&[session("a"), session("b")], &live);
        assert!(out[0].updated_at > 1, "live: read again");
        assert_eq!(out[1].updated_at, 1, "not live: untouched");
        Ok(())
    }

    #[test]
    fn the_session_list_is_cached_for_the_next_start() -> anyhow::Result<()> {
        let data = tempfile::tempdir()?;
        assert!(super::read_cache(data.path()).is_empty());
        let session = AgentSession {
            agent: AgentKind::Codex,
            id: "019f".into(),
            cwd: PathBuf::from("/code/y"),
            title: "Rename the crate".into(),
            branch: Some("main".into()),
            updated_at: 5,
            file: PathBuf::from("/s.jsonl"),
        };
        super::write_cache(data.path(), std::slice::from_ref(&session))?;
        assert_eq!(super::read_cache(data.path()), vec![session]);
        Ok(())
    }
}
