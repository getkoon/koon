//! `koon health`: one line per project from what the existing doctors already read —
//! Git, the last verified checks, the environment files, the capabilities, the trackers.
//! No new probe runs: no tool is launched, no port or server is touched.

use anyhow::Result;

use koon::context::Context;
use koon::store::Scope;

/// One part of the line and the command that opens its detail.
pub struct Part {
    pub ok: bool,
    pub text: String,
    pub open: &'static str,
}

fn part(ok: bool, text: impl Into<String>, open: &'static str) -> Part {
    Part {
        ok,
        text: text.into(),
        open,
    }
}

pub fn parts(ctx: &Context) -> Result<Vec<Part>> {
    let root = &ctx.workspace.root;
    let mut out = Vec::new();
    if ctx.workspace.git.is_some() {
        let git = match koon::git::status(root) {
            Ok(c) if c.files.is_empty() => part(true, "git clean", "koon changes"),
            Ok(c) => part(
                true,
                format!("git {} changed", c.files.len()),
                "koon changes",
            ),
            Err(_) => part(false, "git unreadable", "koon doctor"),
        };
        out.push(git);
    }
    out.push(checks(ctx)?);
    let env = koon::env::doctor::env_keys(root);
    out.push(if env.is_empty() {
        part(true, "env ok", "koon env")
    } else {
        part(false, format!("env: {}", env[0].what), "koon env")
    });
    let home = dirs::home_dir().unwrap_or_default();
    let found = koon::capabilities::read_all(root, &home).doctor;
    out.push(if found.is_empty() {
        part(true, "capabilities ok", "koon capabilities")
    } else {
        part(
            false,
            format!("capabilities: {} to fix", found.len()),
            "koon capabilities",
        )
    });
    for s in ctx
        .store
        .sync_states()?
        .into_iter()
        .filter(|s| s.last_error.is_some())
    {
        out.push(part(
            false,
            format!("{} sync failing", s.provider),
            "koon doctor",
        ));
    }
    Ok(out)
}

/// The latest verified run of each check, on the code as it is now.
fn checks(ctx: &Context) -> Result<Part> {
    let mut evidence = ctx.store.all_task_evidence()?;
    evidence.extend(ctx.store.evidence(&Scope::Project)?);
    if let Some(branch) = ctx.workspace.branch() {
        evidence.extend(ctx.store.evidence(&Scope::Branch(branch.to_string()))?);
    }
    evidence.sort_by_key(|e| std::cmp::Reverse((e.at, e.id)));
    let code = koon::git::code_state(&ctx.workspace.root);
    let mut seen = std::collections::HashSet::new();
    // The newest verified run of each check on the code as it is now.
    let fresh: Vec<_> = evidence
        .iter()
        .filter(|e| e.source == koon::store::NoteSource::Verified)
        .filter(|e| koon::memory::is_fresh(e, code.as_ref().map(|(a, b)| (a.as_str(), b.as_str()))))
        .filter(|e| seen.insert(e.label.clone()))
        .collect();
    let failed = fresh.iter().filter(|e| !e.passed).count();
    Ok(match (fresh.is_empty(), failed) {
        (true, _) => part(true, "checks not run on this code", "koon verify"),
        (false, 0) => part(
            true,
            format!("checks {} passed", fresh.len()),
            "koon verify",
        ),
        (false, n) => part(false, format!("checks {n} failing"), "koon verify"),
    })
}

pub fn run(ctx: &Context) -> Result<()> {
    let parts = parts(ctx)?;
    let line: Vec<String> = parts
        .iter()
        .map(|p| format!("{} {}", if p.ok { "✓" } else { "✗" }, p.text))
        .collect();
    println!("{}  {}", ctx.workspace.name, line.join("  ·  "));
    for p in parts.iter().filter(|p| !p.ok) {
        println!("  {} → {}", p.text, p.open);
    }
    if parts.iter().all(|p| p.ok) {
        println!("  details: koon changes · koon verify · koon env · koon capabilities");
    }
    Ok(())
}
