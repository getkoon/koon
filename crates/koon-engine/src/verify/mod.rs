//! Verify Work: runs the project's checks one after the other, output live, and records
//! each result as evidence koon verified itself — tied to the commit and the fingerprint
//! of the changes it ran on, so a later change shows it stale.

mod counts;
pub mod handoff;
pub mod history;
pub mod review;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::time::Instant;

use anyhow::Result;

use crate::checks::Check;
use crate::store::{NewEvidence, NoteSource, Scope, Store};

pub use counts::Counts;

/// The end of a check's output kept with its evidence (for a failure handoff).
const TAIL_BYTES: usize = 4_000;

/// Exit codes of a shell that could not start the command (126: not executable, 127:
/// not found): the check did not run, it did not fail.
const CANNOT_START: [i32; 2] = [126, 127];

/// What happened to one check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    Passed {
        ms: i64,
        counts: Option<(i64, i64)>,
    },
    Failed {
        ms: i64,
        counts: Option<(i64, i64)>,
        exit: Option<i32>,
    },
    /// It could not start, or it was not reached: never counted as a failure.
    NotExecuted {
        why: String,
    },
}

impl Run {
    pub fn passed(&self) -> bool {
        matches!(self, Self::Passed { .. })
    }
}

/// Runs one check in `root`, its output written to `out` as it comes; returns what
/// happened and the end of the output.
pub fn run_check(check: &Check, root: &Path, out: &mut dyn Write) -> (Run, String) {
    let started = Instant::now();
    let child = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("exec 2>&1; {}", check.command))
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(err) => {
            return (
                Run::NotExecuted {
                    why: format!("cannot start sh: {err}"),
                },
                String::new(),
            );
        }
    };
    let (mut counts, mut tail) = (Counts::default(), String::new());
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _shown = writeln!(out, "{line}");
            counts = counts.feed(&line);
            tail.push_str(&line);
            tail.push('\n');
            keep_tail(&mut tail);
        }
    }
    let status = child.wait();
    let ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
    let counts = counts.result();
    let run = match status.map(|s| s.code()) {
        Ok(Some(0)) => Run::Passed { ms, counts },
        Ok(Some(code)) if CANNOT_START.contains(&code) => Run::NotExecuted {
            why: last_line(&tail).unwrap_or_else(|| format!("exit {code}")),
        },
        Ok(exit) => Run::Failed { ms, counts, exit },
        Err(err) => Run::NotExecuted {
            why: format!("lost the check: {err}"),
        },
    };
    (run, tail)
}

fn keep_tail(tail: &mut String) {
    if tail.len() > TAIL_BYTES {
        let mut cut = tail.len() - TAIL_BYTES;
        while !tail.is_char_boundary(cut) {
            cut += 1;
        }
        tail.drain(..cut);
    }
}

fn last_line(text: &str) -> Option<String> {
    text.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())
}

/// One line saying how a check went: `✓ Unit tests · Passed 2.1 s · 48/48`.
pub fn summary(check: &Check, run: &Run) -> String {
    let counts =
        |c: &Option<(i64, i64)>| c.map_or_else(String::new, |(p, t)| format!(" · {p}/{t}"));
    match run {
        Run::Passed { ms, counts: c } => {
            format!("✓ {} · Passed {}{}", check.name, seconds(*ms), counts(c))
        }
        Run::Failed {
            ms,
            counts: c,
            exit,
        } => {
            let code = exit.map_or_else(|| "killed".to_string(), |e| format!("exit {e}"));
            format!(
                "✕ {} · Failed {} · {code}{}",
                check.name,
                seconds(*ms),
                counts(c)
            )
        }
        Run::NotExecuted { why } => format!("○ {} · Not executed · {why}", check.name),
    }
}

fn seconds(ms: i64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let s = ms as f64 / 1000.0;
    format!("{s:.1} s")
}

/// Runs `checks` in order, stopping after the first failure unless `all`; records each
/// check that ran as verified evidence on `scope` at `code` (commit, fingerprint).
pub fn verify(
    store: &Store,
    scope: &Scope,
    root: &Path,
    checks: &[Check],
    code: Option<(&str, &str)>,
    all: bool,
    out: &mut dyn Write,
) -> Result<Vec<(Check, Run)>> {
    let mut results = Vec::new();
    let mut stopped = false;
    for check in checks {
        if stopped {
            let run = Run::NotExecuted {
                why: "not reached: an earlier check failed".into(),
            };
            writeln!(out, "{}", summary(check, &run))?;
            results.push((check.clone(), run));
            continue;
        }
        writeln!(out, "\n▶ {} — {}", check.name, check.command)?;
        let (run, tail) = run_check(check, root, out);
        writeln!(out, "{}", summary(check, &run))?;
        let exit_code = match &run {
            Run::Failed { exit, .. } => exit.map(i64::from),
            _ => Some(0),
        };
        if let Run::Passed { ms, counts } | Run::Failed { ms, counts, .. } = &run {
            store.add_evidence(&NewEvidence {
                source: NoteSource::Verified,
                duration_ms: Some(*ms),
                counts: *counts,
                output: Some(&tail),
                exit_code,
                ..NewEvidence::declared(scope, &check.name, run.passed(), code)
            })?;
        }
        stopped = matches!(run, Run::Failed { .. }) && !all;
        results.push((check.clone(), run));
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::{Run, verify};
    use crate::checks::{Check, Kind};
    use crate::store::{NoteSource, Scope, Store};

    fn check(name: &str, command: &str) -> Check {
        Check::new(name, command, Kind::Test)
    }

    #[test]
    fn each_check_that_ran_is_verified_evidence_on_the_code_it_ran_on() -> anyhow::Result<()> {
        let (store, dir) = (Store::in_memory()?, tempfile::tempdir()?);
        let task = store.create_task("x", None)?;
        let scope = Scope::Task(task.id);
        let checks = [
            check(
                "Unit tests",
                "echo 'test result: ok. 3 passed; 0 failed; 0 ignored'",
            ),
            check("Lint", "echo warning; exit 2"),
        ];
        let mut out = Vec::new();
        let results = verify(
            &store,
            &scope,
            dir.path(),
            &checks,
            Some(("a82f3c1", "fp")),
            true,
            &mut out,
        )?;
        assert!(matches!(
            results[0].1,
            Run::Passed {
                counts: Some((3, 3)),
                ..
            }
        ));
        assert!(matches!(results[1].1, Run::Failed { exit: Some(2), .. }));
        let evidence = store.evidence(&scope)?;
        assert_eq!(evidence.len(), 2);
        let lint = evidence
            .iter()
            .find(|e| e.label == "Lint")
            .ok_or_else(|| anyhow::anyhow!("no Lint"))?;
        assert!(!lint.passed && lint.source == NoteSource::Verified);
        assert_eq!(lint.commit_sha.as_deref(), Some("a82f3c1"));
        assert!(
            lint.output
                .as_deref()
                .is_some_and(|o| o.contains("warning"))
        );
        assert!(lint.duration_ms.is_some());
        let text = String::from_utf8(out)?;
        assert!(
            text.contains("▶ Unit tests") && text.contains("✓ Unit tests · Passed"),
            "{text}"
        );
        Ok(())
    }

    #[test]
    fn verification_stops_at_the_first_failure_unless_asked() -> anyhow::Result<()> {
        let (store, dir) = (Store::in_memory()?, tempfile::tempdir()?);
        let scope = Scope::Branch("feat/x".into());
        let checks = [check("Build", "exit 1"), check("Unit tests", "echo ran")];
        let results = verify(
            &store,
            &scope,
            dir.path(),
            &checks,
            None,
            false,
            &mut Vec::new(),
        )?;
        assert!(matches!(&results[1].1, Run::NotExecuted { why } if why.contains("not reached")));
        assert_eq!(store.evidence(&scope)?.len(), 1, "only the check that ran");
        Ok(())
    }

    #[test]
    fn a_check_that_cannot_start_is_not_executed_not_failed() -> anyhow::Result<()> {
        let (store, dir) = (Store::in_memory()?, tempfile::tempdir()?);
        let scope = Scope::Branch("feat/x".into());
        let checks = [
            check("Security scan", "koon-no-such-scanner --all"),
            check("Unit tests", "true"),
        ];
        let results = verify(
            &store,
            &scope,
            dir.path(),
            &checks,
            None,
            false,
            &mut Vec::new(),
        )?;
        assert!(
            matches!(&results[0].1, Run::NotExecuted { why } if why.contains("not found")),
            "{results:?}"
        );
        assert!(
            results[1].1.passed(),
            "a check that did not run stops nothing"
        );
        assert_eq!(store.evidence(&scope)?.len(), 1);
        Ok(())
    }
}
