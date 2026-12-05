//! `docs/commands.md` is generated from the command line itself, so every command is
//! documented and the page cannot drift. `UPDATE_DOCS=1 cargo test -p koon-cli` rewrites it.

use clap::CommandFactory;

const PAGE: &str = "../../docs/commands.md";

/// The reference page: every command and sub-command with its help, in order.
fn render() -> String {
    let mut out = String::from(
        "# Command reference\n\nGenerated from `koon --help`; do not edit by hand \
         (`UPDATE_DOCS=1 cargo test -p koon-cli`).\n",
    );
    let mut root = super::Cli::command();
    root.build();
    for command in root.get_subcommands().filter(|c| !c.is_hide_set()) {
        section(&mut out, &[], command);
    }
    out
}

fn section(out: &mut String, parents: &[&str], command: &clap::Command) {
    if command.get_name() == "help" {
        return;
    }
    let mut path = parents.to_vec();
    path.push(command.get_name());
    out.push_str(&format!(
        "\n{} `koon {}`\n\n",
        "#".repeat(path.len() + 1),
        path.join(" ")
    ));
    let mut command = command.clone();
    let help = command.render_long_help().to_string();
    out.push_str("```text\n");
    out.push_str(help.trim_end());
    out.push_str("\n```\n");
    for sub in command.get_subcommands().filter(|c| !c.is_hide_set()) {
        section(out, &path, sub);
    }
}

#[test]
fn every_command_says_what_it_does() {
    let mut root = super::Cli::command();
    root.build();
    let mut missing = Vec::new();
    let mut stack: Vec<(String, clap::Command)> = root
        .get_subcommands()
        .filter(|c| c.get_name() != "help")
        .map(|c| (c.get_name().to_string(), c.clone()))
        .collect();
    while let Some((name, command)) = stack.pop() {
        if command.get_about().is_none() {
            missing.push(name.clone());
        }
        for sub in command.get_subcommands().filter(|c| c.get_name() != "help") {
            stack.push((format!("{name} {}", sub.get_name()), sub.clone()));
        }
    }
    assert!(missing.is_empty(), "commands without help: {missing:?}");
}

#[test]
fn the_command_reference_is_up_to_date() -> anyhow::Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(PAGE);
    let expected = render();
    if std::env::var_os("UPDATE_DOCS").is_some() {
        std::fs::write(&path, &expected)?;
    }
    let current = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        current == expected,
        "docs/commands.md is out of date: UPDATE_DOCS=1 cargo test -p koon-cli"
    );
    Ok(())
}
