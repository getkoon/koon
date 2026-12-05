//! Claude Code writes `~/.claude/sessions/<pid>.json` for each running session, with its
//! session id, folder and status (`busy`, `idle`…). A file whose pid is gone is ignored.

use std::path::Path;

/// A running agent session, as its own process reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    pub pid: i64,
    pub session_id: String,
    /// The folder it runs in.
    pub cwd: Option<std::path::PathBuf>,
    /// The agent's word for what it does now (`busy`, `idle`, `shell`…).
    pub status: String,
}

impl Live {
    /// The agent finished its turn and waits for the next prompt.
    pub fn your_turn(&self) -> bool {
        self.status == "idle"
    }

    /// The agent cannot go on without an answer (a permission, a question).
    pub fn needs_input(&self) -> bool {
        matches!(self.status.as_str(), "waiting" | "needs_input")
    }
}

pub fn scan(dir: &Path, alive: impl Fn(i64) -> bool) -> Vec<Live> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| parse(&std::fs::read_to_string(p).ok()?))
        .filter(|l| alive(l.pid))
        .collect()
}

pub fn parse(json: &str) -> Option<Live> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    Some(Live {
        pid: value.get("pid")?.as_i64()?,
        session_id: value.get("sessionId")?.as_str()?.to_string(),
        cwd: value
            .get("cwd")
            .and_then(|c| c.as_str())
            .map(std::path::PathBuf::from),
        status: value
            .get("status")
            .and_then(|s| s.as_str())
            .unwrap_or("running")
            .to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::{parse, scan};

    #[test]
    fn only_live_pids_count_and_idle_waits_for_you() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(
            dir.path().join("10.json"),
            r#"{"pid":10,"sessionId":"a","cwd":"/x","status":"idle"}"#,
        )?;
        std::fs::write(
            dir.path().join("11.json"),
            r#"{"pid":11,"sessionId":"b","status":"busy"}"#,
        )?;
        let live = scan(dir.path(), |pid| pid == 10);
        assert_eq!(live.len(), 1);
        assert!(live[0].your_turn());
        assert!(
            parse(r#"{"pid":1,"sessionId":"c","status":"busy"}"#)
                .is_some_and(|l| !l.your_turn() && !l.needs_input())
        );
        Ok(())
    }
}
