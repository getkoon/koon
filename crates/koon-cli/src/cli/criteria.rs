//! `koon criteria`: a task's acceptance criteria, what proves each, and the two things a
//! person adds — the check that proves one, or "I verified it myself" (who and when).

use std::fmt::Write as _;

use anyhow::{Context as _, Result, bail};
use clap::Subcommand;

use koon::acceptance::check_state;
use koon::context::Context;

#[derive(Debug, Subcommand)]
pub enum CriteriaCmd {
    /// Prove criterion <n> with a check (its result updates the criterion).
    Link { number: usize, check: String },
    /// Record that you verified criterion <n> yourself (who and when are kept).
    Verify { number: usize },
}

pub fn run(ctx: &Context, task: Option<&str>, cmd: Option<CriteriaCmd>) -> Result<()> {
    let scope = super::memory::scope(ctx, task)?;
    let koon::store::Scope::Task(task_id) = scope else {
        bail!("criteria belong to a task: name one with --task T-3");
    };
    let data = koon::app::load(ctx)?;
    let criteria = data.criteria_of(task_id).to_vec();
    if criteria.is_empty() {
        println!(
            "T-{task_id} has no acceptance criteria (a checklist in its ticket or Backlog.md file)."
        );
        return Ok(());
    }
    let pick = |n: usize| {
        criteria.get(n.wrapping_sub(1)).with_context(|| {
            format!(
                "no criterion {n}: koon criteria lists 1 to {}",
                criteria.len()
            )
        })
    };
    match cmd {
        None => print!("{}", listing(&data, task_id)),
        Some(CriteriaCmd::Link { number, check }) => {
            if !data.checks.iter().any(|c| c.name == check) {
                bail!("no check named '{check}' (koon checks lists them)");
            }
            let criterion = pick(number)?;
            ctx.store
                .link_criterion(task_id, &criterion.text, Some(&check))?;
            println!("Criterion {number} of T-{task_id} is proved by {check}.");
        }
        Some(CriteriaCmd::Verify { number }) => {
            let criterion = pick(number)?;
            let who = person(&ctx.workspace.root);
            ctx.store
                .verify_criterion(task_id, &criterion.text, &who, koon::time::now())?;
            println!("Criterion {number} of T-{task_id} verified by {who}.");
        }
    }
    Ok(())
}

/// Who verifies by hand: the Git user, else the login name.
fn person(root: &std::path::Path) -> String {
    std::process::Command::new("git")
        .args(["config", "user.name"])
        .current_dir(root)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|name| !name.is_empty())
        .or_else(|| std::env::var("USER").ok())
        .unwrap_or_else(|| "someone".to_string())
}

fn listing(data: &koon::app::Data, task_id: i64) -> String {
    let evidence: Vec<_> = data.evidence_of(task_id).collect();
    let code = data.code.as_ref().map(|(a, b)| (a.as_str(), b.as_str()));
    let mut out = String::new();
    for (i, c) in data.criteria_of(task_id).iter().enumerate() {
        let mark = data.criterion_mark(task_id, &c.text);
        let why = match mark {
            Some(m) if m.verified_by.is_some() => {
                format!("verified by {}", m.verified_by.as_deref().unwrap_or("?"))
            }
            Some(m) => m.check.as_deref().map_or_else(String::new, |check| {
                format!("{check} {}", check_state(check, &evidence, code).word())
            }),
            None if c.checked => "checked in its ticket".to_string(),
            None => String::new(),
        };
        let _ = writeln!(
            out,
            "{}. {}{}",
            i + 1,
            c.text,
            if why.is_empty() {
                String::new()
            } else {
                format!(" — {why}")
            }
        );
    }
    out
}
