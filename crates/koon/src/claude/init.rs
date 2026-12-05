//! `koon init`: adds the status line to Claude Code's settings, with consent, keeping an
//! existing status line (`work statusline --then <old command>`). A plugin cannot declare
//! a status line, hence this command. It also says how to install the plugin.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde_json::{Value, json};

pub fn default_settings() -> Result<PathBuf> {
    Ok(dirs::home_dir()
        .context("no home directory")?
        .join(".claude")
        .join("settings.json"))
}

/// The settings with our status line; `None` when it is already there.
pub fn with_statusline(settings: &Value) -> Option<Value> {
    let current = settings
        .pointer("/statusLine/command")
        .and_then(Value::as_str);
    if current.is_some_and(|c| c.starts_with("koon statusline")) {
        return None;
    }
    let command = match current {
        Some(old) => format!("koon statusline --then {}", koon_engine::quote::shell(old)),
        None => "koon statusline".to_string(),
    };
    let mut next = if settings.is_object() {
        settings.clone()
    } else {
        json!({})
    };
    if let Some(map) = next.as_object_mut() {
        map.insert(
            "statusLine".into(),
            json!({ "type": "command", "command": command, "padding": 0 }),
        );
    }
    Some(next)
}

pub fn run(path: Option<&Path>, yes: bool) -> Result<()> {
    let path = match path {
        Some(p) => p.to_path_buf(),
        None => default_settings()?,
    };
    let settings: Value = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text)
            .with_context(|| format!("{} is not valid JSON; nothing changed", path.display()))?,
        Err(_) => json!({}),
    };
    let Some(next) = with_statusline(&settings) else {
        println!("The koon status line is already set in {}.", path.display());
        return print_plugin_help();
    };
    let command = next
        .pointer("/statusLine/command")
        .and_then(Value::as_str)
        .unwrap_or_default();
    println!(
        "koon init will set in {}:\n  \"statusLine\": {{ \"type\": \"command\", \"command\": \"{command}\" }}",
        path.display()
    );
    if !yes && !confirm("Apply? [y/N] ")? {
        println!("Nothing changed.");
        return Ok(());
    }
    if path.exists() {
        let backup = path.with_extension("json.before-koon-init");
        std::fs::copy(&path, &backup)
            .with_context(|| format!("cannot back up {}", path.display()))?;
        println!("Backup: {}", backup.display());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, serde_json::to_string_pretty(&next)? + "\n")?;
    println!(
        "Status line set. It shows the task, the next step, dead ends, decisions and test freshness."
    );
    print_plugin_help()
}

fn confirm(question: &str) -> Result<bool> {
    print!("{question}");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes" | "oui"))
}

fn print_plugin_help() -> Result<()> {
    println!("\nPlugin (hooks, MCP tools, /koon:resume, /koon:attach):");
    println!("  claude plugin marketplace add <this repository>/plugins");
    println!("  claude plugin install koon@koon-local --scope user");
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::with_statusline;

    #[test]
    fn empty_settings_get_the_status_line_and_others_are_kept() {
        let next = with_statusline(&json!({ "theme": "dark" }));
        assert_eq!(
            next.as_ref().and_then(|n| n.pointer("/statusLine/command")),
            Some(&json!("koon statusline"))
        );
        assert_eq!(
            next.as_ref().and_then(|n| n.get("theme")),
            Some(&json!("dark"))
        );
    }

    #[test]
    fn an_existing_status_line_is_composed_not_replaced() {
        let next = with_statusline(
            &json!({ "statusLine": { "type": "command", "command": "~/bin/my line.sh 'x'" } }),
        );
        let command = next
            .as_ref()
            .and_then(|n| n.pointer("/statusLine/command"))
            .and_then(|c| c.as_str())
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            command,
            "koon statusline --then '~/bin/my line.sh '\\''x'\\'''"
        );
    }

    #[test]
    fn running_twice_changes_nothing() {
        assert!(
            with_statusline(&json!({ "statusLine": { "command": "koon statusline --then 'x'" } }))
                .is_none()
        );
    }
}
