//! Agents are external programs, launched as they are. Each adapter only uses commands
//! checked with `--help` on 2026-12-02. When the agent's own session
//! id cannot be known for sure, it stays `None` and no "resume" is offered.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Claude,
    Codex,
    OpenCode,
    /// Read only: its transcripts are listed and handed off from; it has no CLI here.
    Cursor,
}

impl AgentKind {
    pub const ALL: [Self; 4] = [Self::Claude, Self::Codex, Self::OpenCode, Self::Cursor];

    /// Stable identifier stored in the database.
    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Cursor => "cursor",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::Cursor => "Cursor",
        }
    }

    pub fn binary(self) -> &'static str {
        match self {
            Self::Cursor => "cursor-agent",
            other => other.id(),
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }
}

/// A program to run, with the agent's session id when it is known before launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    pub native_ref: Option<String>,
}

impl LaunchPlan {
    /// The command as a person would type it, for banners and logs.
    pub fn display(&self) -> String {
        std::iter::once(self.program.clone())
            .chain(self.args.iter().map(|a| {
                if a.contains(' ') {
                    format!("\"{a}\"")
                } else {
                    a.clone()
                }
            }))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Builds the command that starts a new session.
/// `context` is the resume card of the task, handed to the new session: Claude gets it
/// as `--append-system-prompt` (context, not an instruction); Codex and OpenCode,
/// which have no such option, get it before the first prompt.
pub fn launch_plan(
    kind: AgentKind,
    title: &str,
    prompt: Option<&str>,
    dir: &Path,
    context: Option<&str>,
) -> LaunchPlan {
    let prompt = prompt
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string);
    let context = context.map(str::trim).filter(|c| !c.is_empty());
    if let Some(card) = context.filter(|_| kind != AgentKind::Claude) {
        let ask = prompt.unwrap_or_else(|| {
            "Read this resume card, then continue the task from where it was left.".to_string()
        });
        let combined = format!("Resume card from previous sessions:\n{card}\n\n{ask}");
        return launch_plan(kind, title, Some(&combined), dir, None);
    }
    match kind {
        AgentKind::Claude => {
            // We choose the id ourselves, so resuming is always possible.
            let id = uuid::Uuid::new_v4().to_string();
            let card = context
                .into_iter()
                .flat_map(|c| ["--append-system-prompt".to_string(), c.to_string()]);
            let args = [
                "--session-id".to_string(),
                id.clone(),
                "-n".to_string(),
                title.to_string(),
            ]
            .into_iter()
            .chain(card)
            .chain(prompt)
            .collect();
            LaunchPlan {
                program: kind.binary().into(),
                args,
                native_ref: Some(id),
            }
        }
        AgentKind::Codex | AgentKind::Cursor => LaunchPlan {
            program: kind.binary().into(),
            args: prompt.into_iter().collect(),
            native_ref: None,
        },
        AgentKind::OpenCode => {
            let args = std::iter::once(dir.to_string_lossy().into_owned())
                .chain(prompt.into_iter().flat_map(|p| ["--prompt".to_string(), p]))
                .collect();
            LaunchPlan {
                program: kind.binary().into(),
                args,
                native_ref: None,
            }
        }
    }
}

/// Builds the command that resumes a known session.
pub fn resume_plan(kind: AgentKind, native_ref: &str) -> LaunchPlan {
    let args: Vec<String> = match kind {
        AgentKind::Claude => vec!["--resume".into(), native_ref.into()],
        AgentKind::Codex => vec!["resume".into(), native_ref.into()],
        AgentKind::OpenCode => vec!["-s".into(), native_ref.into()],
        // From Cursor's documentation, not verified here: offered only once
        // `cursor-agent` is in PATH (docs/agent-data.md).
        AgentKind::Cursor => vec!["--resume".into(), native_ref.into()],
    };
    LaunchPlan {
        program: kind.binary().into(),
        args,
        native_ref: Some(native_ref.into()),
    }
}

/// A new session starting from `parent`'s history, with the id we choose (so its lineage
/// is known). Only Claude Code can fork; other agents give `None` (no fake fork).
pub fn fork_plan(kind: AgentKind, parent: &str, new_id: &str, title: &str) -> Option<LaunchPlan> {
    match kind {
        AgentKind::Claude => Some(LaunchPlan {
            program: kind.binary().into(),
            args: vec![
                "--resume".into(),
                parent.into(),
                "--fork-session".into(),
                "--session-id".into(),
                new_id.into(),
                "-n".into(),
                title.into(),
            ],
            native_ref: Some(new_id.into()),
        }),
        AgentKind::Codex | AgentKind::OpenCode | AgentKind::Cursor => None,
    }
}

/// Finds an executable in `PATH`, like `which`.
pub fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(binary))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Every supported agent with its location, or `None` when it is not installed.
pub fn detect() -> Vec<(AgentKind, Option<PathBuf>)> {
    AgentKind::ALL
        .into_iter()
        .map(|k| (k, find_in_path(k.binary())))
        .collect()
}

/// After a session ends, finds the agent's own session id when the agent does not let us
/// choose it. Returns `None` unless exactly one candidate matches the directory and time.
pub fn find_native_ref(kind: AgentKind, dir: &Path, started_at: i64) -> Option<String> {
    match kind {
        AgentKind::Claude | AgentKind::Cursor => None,
        AgentKind::Codex => codex_session(dir, started_at),
        AgentKind::OpenCode => opencode_session(dir, started_at),
    }
}

/// Codex writes `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`; the first line is a
/// `session_meta` record with the session `id` and its `cwd`.
fn codex_session(dir: &Path, started_at: i64) -> Option<String> {
    let root = dirs::home_dir()?.join(".codex").join("sessions");
    let candidates: Vec<String> = recent_files(&root, started_at)
        .into_iter()
        .filter_map(|file| {
            let first = std::fs::read_to_string(&file)
                .ok()?
                .lines()
                .next()?
                .to_string();
            codex_meta_id(&first, dir)
        })
        .collect();
    single(candidates)
}

/// Returns the session id from a Codex `session_meta` line when its cwd is `dir`.
pub fn codex_meta_id(line: &str, dir: &Path) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let payload = value.get("payload")?;
    let cwd = payload.get("cwd")?.as_str()?;
    (value.get("type")?.as_str()? == "session_meta" && Path::new(cwd) == dir)
        .then(|| payload.get("id")?.as_str().map(str::to_string))
        .flatten()
}

fn recent_files(root: &Path, since: i64) -> Vec<PathBuf> {
    let since =
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(u64::try_from(since).unwrap_or(0));
    let mut stack = vec![root.to_path_buf()];
    let mut found = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.modified().is_ok_and(|m| m >= since) {
                found.push(path);
            }
        }
    }
    found
}

/// `opencode session list --format json` gives id, created (ms) and directory.
fn opencode_session(dir: &Path, started_at: i64) -> Option<String> {
    let output = Command::new("opencode")
        .args(["session", "list", "--format", "json", "-n", "20"])
        .output()
        .ok()?;
    opencode_pick(&String::from_utf8_lossy(&output.stdout), dir, started_at)
}

/// Picks the single OpenCode session created after `started_at` in `dir`.
pub fn opencode_pick(json: &str, dir: &Path, started_at: i64) -> Option<String> {
    let sessions: Vec<serde_json::Value> = serde_json::from_str(json).ok()?;
    let candidates = sessions
        .iter()
        .filter(|s| {
            s.get("directory")
                .and_then(|d| d.as_str())
                .is_some_and(|d| Path::new(d) == dir)
        })
        .filter(|s| {
            s.get("created")
                .and_then(serde_json::Value::as_i64)
                .is_some_and(|c| c / 1000 >= started_at)
        })
        .filter_map(|s| s.get("id")?.as_str().map(str::to_string))
        .collect();
    single(candidates)
}

fn single(candidates: Vec<String>) -> Option<String> {
    match candidates.as_slice() {
        [only] => Some(only.clone()),
        _ => None,
    }
}

/// Whether a process is alive, without unsafe code: `kill -0` sends no signal.
pub fn is_alive(pid: i64) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    #[test]
    fn our_own_process_is_alive_and_a_huge_pid_is_not() {
        assert!(super::is_alive(i64::from(std::process::id())));
        assert!(!super::is_alive(9_999_999));
    }

    use std::path::Path;

    use super::{AgentKind, codex_meta_id, launch_plan, opencode_pick, resume_plan};

    #[test]
    fn claude_gets_a_session_id_we_choose() {
        let plan = launch_plan(
            AgentKind::Claude,
            "parser",
            Some("fix it"),
            Path::new("/w"),
            None,
        );
        let id = plan.native_ref.clone().unwrap_or_default();
        assert_eq!(
            plan.args,
            ["--session-id", id.as_str(), "-n", "parser", "fix it"]
        );
        assert_eq!(id.len(), 36);
    }

    #[test]
    fn codex_and_opencode_ids_are_unknown_at_launch() {
        assert_eq!(
            launch_plan(AgentKind::Codex, "t", None, Path::new("/w"), None).native_ref,
            None
        );
        let plan = launch_plan(AgentKind::OpenCode, "t", Some("go"), Path::new("/w"), None);
        assert_eq!(plan.args, ["/w", "--prompt", "go"]);
    }

    #[test]
    fn the_resume_card_reaches_every_agent() {
        let card = "# T-3 · JDBC\nNext       Resolve NUMBER";
        let claude = launch_plan(AgentKind::Claude, "t", None, Path::new("/w"), Some(card));
        let at = claude
            .args
            .iter()
            .position(|a| a == "--append-system-prompt");
        assert_eq!(
            at.and_then(|i| claude.args.get(i + 1)).map(String::as_str),
            Some(card)
        );
        let codex = launch_plan(
            AgentKind::Codex,
            "t",
            Some("go on"),
            Path::new("/w"),
            Some(card),
        );
        assert!(
            codex.args[0].contains("Resume card from previous sessions")
                && codex.args[0].contains(card)
                && codex.args[0].ends_with("go on")
        );
        let opencode = launch_plan(AgentKind::OpenCode, "t", None, Path::new("/w"), Some(card));
        assert_eq!(opencode.args[1], "--prompt");
        assert!(opencode.args[2].contains(card));
    }

    #[test]
    fn resume_commands_match_each_agent() {
        assert_eq!(resume_plan(AgentKind::Claude, "x").args, ["--resume", "x"]);
        assert_eq!(resume_plan(AgentKind::Codex, "x").args, ["resume", "x"]);
        assert_eq!(resume_plan(AgentKind::OpenCode, "x").args, ["-s", "x"]);
    }

    #[test]
    fn codex_meta_line_gives_the_id_only_for_the_same_directory() {
        let line = r#"{"type":"session_meta","payload":{"id":"01a2","cwd":"/code/w"}}"#;
        assert_eq!(
            codex_meta_id(line, Path::new("/code/w")).as_deref(),
            Some("01a2")
        );
        assert_eq!(codex_meta_id(line, Path::new("/code/other")), None);
    }

    #[test]
    fn opencode_pick_refuses_ambiguity() {
        let one = r#"[{"id":"a","created":2000000,"directory":"/w"},{"id":"b","created":1000,"directory":"/w"}]"#;
        assert_eq!(
            opencode_pick(one, Path::new("/w"), 1500).as_deref(),
            Some("a")
        );
        let two = r#"[{"id":"a","created":2000000,"directory":"/w"},{"id":"b","created":3000000,"directory":"/w"}]"#;
        assert_eq!(opencode_pick(two, Path::new("/w"), 1500), None);
    }
}
