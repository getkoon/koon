//! Performance budget: how long the last start of `koon` took to show its first frame,
//! kept in the data folder and shown by `koon doctor`.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Warm start budget, from the product brief.
pub const STARTUP_BUDGET_MS: u64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timing {
    pub startup_ms: u64,
    pub at: i64,
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("timings.json")
}

pub fn write(data_dir: &Path, startup_ms: u64) -> Result<()> {
    let timing = Timing {
        startup_ms,
        at: crate::time::now(),
    };
    std::fs::write(path(data_dir), serde_json::to_vec(&timing)?)?;
    Ok(())
}

pub fn read(data_dir: &Path) -> Option<Timing> {
    serde_json::from_slice(&std::fs::read(path(data_dir)).ok()?).ok()
}

/// The doctor's line: the last start against its budget.
pub fn line(timing: Option<Timing>) -> String {
    match timing {
        None => "–     timings   no start measured yet (run koon once)".into(),
        Some(t) if t.startup_ms <= STARTUP_BUDGET_MS => format!(
            "ok    timings   last start {} ms to the first frame (budget {STARTUP_BUDGET_MS} ms)",
            t.startup_ms
        ),
        Some(t) => format!(
            "warn  timings   last start {} ms to the first frame: over the {STARTUP_BUDGET_MS} ms budget",
            t.startup_ms
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{line, read, write};

    #[test]
    fn the_last_start_is_kept_and_judged_against_the_budget() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(line(read(dir.path())).contains("no start measured"));
        write(dir.path(), 72)?;
        assert!(
            line(read(dir.path())).starts_with("ok") && line(read(dir.path())).contains("72 ms")
        );
        write(dir.path(), 900)?;
        assert!(line(read(dir.path())).starts_with("warn"));
        Ok(())
    }
}
