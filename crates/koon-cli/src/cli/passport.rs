//! `koon passport export|import`: a task's plan and notes carried to another machine.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use clap::Subcommand;
use koon::context::Context;

#[derive(Debug, Subcommand)]
pub enum PassportCmd {
    /// Write a task's plan and notes to a file; says its size first.
    Export {
        task: String,
        /// Default: T-3.koon-passport.json in the current directory.
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Create the task here, its notes marked imported.
    Import { file: PathBuf },
}

pub fn run(ctx: &Context, cmd: PassportCmd) -> Result<()> {
    match cmd {
        PassportCmd::Export { task, output } => {
            let id = ctx.resolve_task(&task)?;
            let host = koon::passport::host();
            let passport = koon::passport::export(&ctx.store, id, &host, koon::time::now())?;
            let text = serde_json::to_string_pretty(&passport)?;
            let file = output
                .unwrap_or_else(|| format!("{}.koon-passport.json", passport.task.key).into());
            println!(
                "{} · {} notes, {} plan steps · {}",
                passport.task.key,
                passport.notes.len(),
                passport.plan.len(),
                koon::passport::weight(&text)
            );
            std::fs::write(&file, text)
                .with_context(|| format!("cannot write {}", file.display()))?;
            println!(
                "Written to {}: carry it, then `koon passport import` there.",
                file.display()
            );
        }
        PassportCmd::Import { file } => {
            let text = std::fs::read_to_string(&file)
                .with_context(|| format!("cannot read {}", file.display()))?;
            let passport: koon::passport::Passport =
                serde_json::from_str(&text).context("not a koon passport")?;
            let id = koon::passport::import(&ctx.store, &passport, &file.display().to_string())?;
            println!(
                "T-{id} {} · {} notes imported from {} ({})",
                passport.task.title,
                passport.notes.len(),
                passport.from,
                koon::passport::weight(&text)
            );
        }
    }
    Ok(())
}
