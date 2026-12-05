//! `koon doctor`: one line per check, each with what to do when it fails.

use anyhow::Result;

use koon::agents;
use koon::context::Context;
use koon::paths;
use koon::settings::Settings;

pub fn run(ctx: &Context) -> Result<()> {
    for line in checks(ctx) {
        println!("{line}");
    }
    Ok(())
}

pub fn checks(ctx: &Context) -> Vec<String> {
    let mut lines = Vec::new();
    let data_dir = ctx.settings.data_dir();
    match &data_dir {
        Ok(dir) => lines.push(format!(
            "ok    storage   {}",
            paths::workspace_db(dir, &ctx.workspace.root).display()
        )),
        Err(err) => lines.push(format!("FAIL  storage   {err:#}")),
    }
    if let Ok(dir) = &data_dir {
        lines.push(log_line(&paths::log_file(dir)));
    }
    match Settings::path() {
        Ok(path) if path.exists() => lines.push(format!("ok    settings  {}", path.display())),
        Ok(path) => lines.push(format!("ok    settings  defaults (no {})", path.display())),
        Err(err) => lines.push(format!("FAIL  settings  {err:#}")),
    }
    match (&ctx.workspace.git, agents::find_in_path("git")) {
        (_, None) => {
            lines.push("warn  git       git not found in PATH: Changes is unavailable".into())
        }
        (None, Some(_)) => {
            lines.push("ok    git       not a repository here (Changes is off)".into())
        }
        (Some(_), Some(_)) => lines.push(format!(
            "ok    git       {}",
            ctx.workspace.branch().unwrap_or("detached HEAD")
        )),
    }
    for (kind, path) in agents::detect() {
        match path {
            Some(path) => lines.push(format!("ok    {:<9} {}", kind.id(), path.display())),
            None => lines.push(format!("–     {:<9} not installed (optional)", kind.id())),
        }
    }
    for source in
        koon::trackers::sync::sources(&ctx.settings, &ctx.workspace.root, ctx.workspace.branch())
    {
        let provider = source.provider();
        let name = provider.id();
        match koon::trackers::secrets::get(provider, &source.secret_detail()) {
            Ok(Some(_)) => lines.push(format!("ok    {name:<9} token in the keychain")),
            Ok(None) => lines.push(format!(
                "warn  {name:<9} token missing: koon tracker connect {name}"
            )),
            Err(err) => lines.push(format!("FAIL  {name:<9} {err:#}")),
        }
    }
    if !ctx.settings.linear && !ctx.settings.jira_connected() {
        lines.push("–     trackers  none connected (optional)".into());
    }
    lines.push(search_line(ctx));
    lines.push(koon::timings::line(
        ctx.settings
            .data_dir()
            .ok()
            .and_then(|d| koon::timings::read(&d)),
    ));
    lines
}

/// The full-text index of the conversations (Search & Jump): size and coverage.
fn search_line(ctx: &Context) -> String {
    let Ok(path) = ctx
        .settings
        .data_dir()
        .map(|d| koon::history::search::path(&d))
    else {
        return "–     search    no data folder".into();
    };
    if !path.is_file() {
        return "–     search    not built yet (work builds it in the background)".into();
    }
    let size = std::fs::metadata(&path).map_or(0, |m| m.len()) / (1024 * 1024);
    match koon::history::search::Index::open(&path).and_then(|i| i.stats()) {
        Ok((docs, chunks)) => format!(
            "ok    search    {docs} conversations, {chunks} passages, {size} MB · {}",
            path.display()
        ),
        Err(err) => format!(
            "FAIL  search    {err:#} (delete {} to rebuild)",
            path.display()
        ),
    }
}

/// Where errors are told in full, and the last one.
fn log_line(path: &std::path::Path) -> String {
    match koon::errlog::last(path) {
        Some((at, what)) => format!(
            "ok    log       last error {}: {} · all of them in {}",
            koon::time::ago(at, koon::time::now()),
            koon::fit::start(&what, 80),
            path.display()
        ),
        None => format!("ok    log       no error recorded ({})", path.display()),
    }
}
