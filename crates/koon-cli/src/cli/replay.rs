//! `koon replay T-3`: a task's steps in order, and where a passing check started failing.

use anyhow::Result;
use koon::context::Context;
use koon::store::Scope;

pub fn run(ctx: &Context, task: &str) -> Result<()> {
    let id = ctx.resolve_task(task)?;
    let sessions = ctx.store.sessions_for_task(id)?;
    let checkpoints = ctx.store.checkpoints_of_task(id)?;
    let notes = ctx.store.notes(&Scope::Task(id))?;
    let evidence = ctx.store.evidence(&Scope::Task(id))?;
    let facts = koon::replay::Facts {
        sessions: &sessions,
        checkpoints: &checkpoints,
        notes: &notes,
        evidence: &evidence,
    };
    let steps = koon::replay::steps(&facts);
    println!("T-{id} · {} step(s), oldest first", steps.len());
    for s in &steps {
        println!(
            "  {}  {}  ({})  → {}",
            koon::time::date(s.at),
            s.what,
            s.source,
            s.open
        );
    }
    for r in koon::replay::regressions(&evidence) {
        let short = |sha: &str| sha.get(..7).unwrap_or(sha).to_string();
        println!(
            "\nRegression: {} passed at {} and failed at {}",
            r.label,
            short(&r.good),
            short(&r.bad)
        );
        println!("Suspects ({}):", r.suspects());
        let range = format!("{}..{}", r.good, r.bad);
        let log = std::process::Command::new("git")
            .args([
                "-C",
                &ctx.workspace.root.display().to_string(),
                "log",
                "--oneline",
                &range,
            ])
            .output()?;
        for line in String::from_utf8_lossy(&log.stdout).lines() {
            println!("  {line}");
        }
    }
    Ok(())
}
