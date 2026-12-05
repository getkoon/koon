//! `koon verify`: runs the project's checks with their output live and records each
//! result as evidence koon verified, on the task named (or the branch's).

use anyhow::{Result, bail};

use koon::context::Context;

pub fn run(ctx: &Context, task: Option<&str>, all: bool) -> Result<()> {
    let scope = super::memory::scope(ctx, task)?;
    let root = &ctx.workspace.root;
    let (checks, _) = koon::checks::load(root)?;
    if checks.is_empty() {
        bail!("no check to run here: koon checks add \"Unit tests\" \"make test\" adds one");
    }
    // The code verified is the code as it is now: commit and uncommitted changes.
    let code = koon::git::code_state(root);
    let code_ref = code.as_ref().map(|(sha, fp)| (sha.as_str(), fp.as_str()));
    let label = super::memory::scope_label(&scope);
    println!("Verifying {label} — {} check(s)", checks.len());
    let mut out = std::io::stdout();
    let results = koon::verify::verify(&ctx.store, &scope, root, &checks, code_ref, all, &mut out)?;
    let failed = results
        .iter()
        .filter(|(_, r)| matches!(r, koon::verify::Run::Failed { .. }))
        .count();
    let at = code.as_ref().map_or_else(
        || "no commit".to_string(),
        |(sha, _)| sha.chars().take(7).collect(),
    );
    println!(
        "\nVerified @ {at}: {} passed, {failed} failed.",
        results.iter().filter(|(_, r)| r.passed()).count()
    );
    if failed > 0 {
        bail!("{failed} check(s) failed on {label}");
    }
    Ok(())
}
