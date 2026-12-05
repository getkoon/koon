//! koon's performance budgets, measured on generated data so anyone gets comparable
//! numbers: a Git repository with tasks and notes, and 300 Claude Code sessions in a
//! throwaway home. Runs the release binary; fails when a median exceeds its budget.
//!
//! `make bench` (builds `koon` in release first).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};

/// Runs per measure; the median is compared with the budget.
const RUNS: usize = 15;
const SESSIONS: usize = 300;
const LINES_PER_SESSION: usize = 40;

struct Budget {
    name: &'static str,
    args: &'static [&'static str],
    limit: Duration,
}

const BUDGETS: [Budget; 3] = [
    Budget {
        name: "start (koon --version)",
        args: &["--version"],
        limit: Duration::from_millis(100),
    },
    Budget {
        name: "where the work stands (koon)",
        args: &[],
        limit: Duration::from_millis(100),
    },
    Budget {
        name: "indexed search (koon search)",
        args: &["search", "pagination", "cursor"],
        limit: Duration::from_millis(100),
    },
];

fn main() -> Result<()> {
    let koon = binary()?;
    let home = tempfile::tempdir()?;
    let repo = home.path().join("atlas");
    fixture(home.path(), &repo, &koon)?;
    // The first search builds the index; what is measured is a search on a warm index.
    run(&koon, home.path(), &repo, &["search", "warm"])?;
    let mut over = Vec::new();
    for budget in &BUDGETS {
        let mut times = Vec::with_capacity(RUNS);
        for _ in 0..RUNS {
            let start = Instant::now();
            run(&koon, home.path(), &repo, budget.args)?;
            times.push(start.elapsed());
        }
        times.sort();
        let median = times[RUNS / 2];
        let ok = median <= budget.limit;
        println!(
            "{} {:<32} median {:>6.1} ms  (budget {} ms)",
            if ok { "ok  " } else { "OVER" },
            budget.name,
            median.as_secs_f64() * 1000.0,
            budget.limit.as_millis()
        );
        if !ok {
            over.push(budget.name);
        }
    }
    if !over.is_empty() {
        bail!("over budget: {}", over.join(", "));
    }
    Ok(())
}

/// The release binary next to this one (`target/release/koon`).
fn binary() -> Result<PathBuf> {
    let me = std::env::current_exe()?;
    let path = me
        .parent()
        .context("no directory for the benchmark binary")?
        .join("koon");
    if !path.exists() {
        bail!(
            "{} not found: cargo build --release -p koon-cli",
            path.display()
        );
    }
    Ok(path)
}

fn run(koon: &Path, home: &Path, repo: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new(koon)
        .args(args)
        .current_dir(repo)
        .env("HOME", home)
        .env("KOON_DATA_DIR", home.join("koon-data"))
        .env("KOON_CONFIG_DIR", home.join("koon-config"))
        .stdout(std::process::Stdio::null())
        .status()?;
    if !status.success() {
        bail!("koon {} failed", args.join(" "));
    }
    Ok(())
}

/// A repository with tasks and notes, and sessions that talk about it.
fn fixture(home: &Path, repo: &Path, koon: &Path) -> Result<()> {
    std::fs::create_dir_all(repo)?;
    let git = |args: &[&str]| Command::new("git").args(args).current_dir(repo).status();
    git(&["init", "-q"])?;
    git(&[
        "-c",
        "user.name=b",
        "-c",
        "user.email=b@b",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "init",
    ])?;
    for i in 0..20 {
        run(koon, home, repo, &["task", "new", &format!("Task {i}")])?;
        run(
            koon,
            home,
            repo,
            &[
                "remember",
                "--task",
                &format!("T-{}", i + 1),
                "--kind",
                "decision",
                &format!("Decision {i} about pagination"),
            ],
        )?;
    }
    let sessions = home.join(".claude/projects/atlas");
    std::fs::create_dir_all(&sessions)?;
    let topics = ["pagination", "cursor", "tokens", "retry", "schema", "cache"];
    for s in 0..SESSIONS {
        let mut text = String::new();
        for l in 0..LINES_PER_SESSION {
            let topic = topics[(s + l) % topics.len()];
            let kind = if l % 2 == 0 { "user" } else { "assistant" };
            text.push_str(&format!(
                "{{\"type\":\"{kind}\",\"cwd\":\"{}\",\"timestamp\":\"2026-11-{:02}T10:{:02}:00Z\",\"message\":{{\"role\":\"{kind}\",\"content\":\"Session {s} line {l}: the {topic} handling needs another look\"}}}}\n",
                repo.display(),
                1 + s % 28,
                l % 60
            ));
        }
        std::fs::write(
            sessions.join(format!("{s:08}-0000-0000-0000-000000000000.jsonl")),
            text,
        )?;
    }
    Ok(())
}
