//! Permissions in effect, per agent, read from their settings files — never changed by
//! koon: Claude Code (`permissions` allow / ask / deny, `defaultMode` in
//! `~/.claude/settings.json`, `.claude/settings.json`, `.claude/settings.local.json`),
//! Codex (`approval_policy`, `sandbox_mode` in `config.toml`), OpenCode (`permission` in
//! `opencode.json(c)`). Risky settings are pointed out with the file that sets them.

use std::path::Path;

use crate::agents::AgentKind;

/// One setting in effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub agent: AgentKind,
    /// `allow`, `ask`, `deny`, `mode`, `approval`, `sandbox`, `bash`…
    pub what: String,
    pub value: String,
    pub source: String,
    /// Why it deserves a look, when it does.
    pub risk: Option<String>,
}

pub fn read(root: &Path, home: &Path) -> Vec<Rule> {
    let mut out = Vec::new();
    let show = |path: &Path| super::shown_path(path, root, home);
    for path in super::config::claude_settings(root, home) {
        if let Some(v) = super::config::json(&path) {
            out.extend(claude(&v, &show(&path)));
        }
    }
    for path in super::config::codex(root, home) {
        if let Some(t) = super::config::toml(&path) {
            out.extend(codex(&t, &show(&path)));
        }
    }
    for path in super::config::opencode(root, home) {
        if let Some(v) = super::config::json(&path) {
            out.extend(opencode(&v, &show(&path)));
        }
    }
    out
}

fn rule(agent: AgentKind, what: &str, value: &str, source: &str, risk: Option<&str>) -> Rule {
    Rule {
        agent,
        what: what.to_string(),
        value: value.to_string(),
        source: source.to_string(),
        risk: risk.map(str::to_string),
    }
}

fn claude(settings: &serde_json::Value, source: &str) -> Vec<Rule> {
    let Some(p) = settings.get("permissions") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(mode) = p.get("defaultMode").and_then(serde_json::Value::as_str) {
        let risk = (mode == "bypassPermissions").then_some("every action runs without asking");
        out.push(rule(AgentKind::Claude, "mode", mode, source, risk));
    }
    for list in ["allow", "ask", "deny"] {
        let entries = p
            .get(list)
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str);
        for entry in entries {
            let risk = (list == "allow" && matches!(entry, "Bash" | "Bash(*)" | "Bash(:*)"))
                .then_some("any shell command runs without asking");
            out.push(rule(AgentKind::Claude, list, entry, source, risk));
        }
    }
    out
}

fn codex(config: &serde_json::Value, source: &str) -> Vec<Rule> {
    let text = |key: &str| config.get(key).and_then(serde_json::Value::as_str);
    let mut out = Vec::new();
    if let Some(policy) = text("approval_policy") {
        let risk = (policy == "never").then_some("never asks before running a command");
        out.push(rule(AgentKind::Codex, "approval", policy, source, risk));
    }
    if let Some(mode) = text("sandbox_mode") {
        let risk =
            (mode == "danger-full-access").then_some("no sandbox: the whole disk and the network");
        out.push(rule(AgentKind::Codex, "sandbox", mode, source, risk));
    }
    out
}

fn opencode(config: &serde_json::Value, source: &str) -> Vec<Rule> {
    match config.get("permission") {
        Some(serde_json::Value::String(all)) => {
            let risk = (all == "allow").then_some("every tool runs without asking");
            vec![rule(AgentKind::OpenCode, "all tools", all, source, risk)]
        }
        Some(serde_json::Value::Object(tools)) => tools
            .iter()
            .map(|(tool, v)| {
                let value = v.as_str().map_or_else(|| v.to_string(), str::to_string);
                let risk = (tool == "bash" && value == "allow")
                    .then_some("any shell command runs without asking");
                rule(AgentKind::OpenCode, tool, &value, source, risk)
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::read;
    use crate::agents::AgentKind;

    #[test]
    fn permissions_are_read_per_agent_with_their_file_and_risks_said() -> anyhow::Result<()> {
        let (root, home) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let (r, h) = (root.path(), home.path());
        std::fs::create_dir_all(h.join(".claude"))?;
        std::fs::write(
            h.join(".claude/settings.json"),
            r#"{"permissions":{"allow":["Read","Bash"],"deny":["Bash(rm:*)"],"defaultMode":"acceptEdits"}}"#,
        )?;
        std::fs::create_dir_all(r.join(".claude"))?;
        std::fs::write(
            r.join(".claude/settings.local.json"),
            r#"{"permissions":{"defaultMode":"bypassPermissions"}}"#,
        )?;
        std::fs::create_dir_all(h.join(".codex"))?;
        std::fs::write(
            h.join(".codex/config.toml"),
            "approval_policy = \"never\"\nsandbox_mode = \"workspace-write\"\n",
        )?;
        std::fs::write(
            r.join("opencode.json"),
            r#"{"permission":{"edit":"ask","bash":"allow"}}"#,
        )?;
        let before = std::fs::read_to_string(h.join(".claude/settings.json"))?;
        let rules = read(r, h);
        let risky: Vec<(AgentKind, &str, &str, &str)> = rules
            .iter()
            .filter(|x| x.risk.is_some())
            .map(|x| {
                (
                    x.agent,
                    x.what.as_str(),
                    x.value.as_str(),
                    x.source.as_str(),
                )
            })
            .collect();
        assert_eq!(
            risky,
            [
                (
                    AgentKind::Claude,
                    "allow",
                    "Bash",
                    "~/.claude/settings.json"
                ),
                (
                    AgentKind::Claude,
                    "mode",
                    "bypassPermissions",
                    "./.claude/settings.local.json"
                ),
                (
                    AgentKind::Codex,
                    "approval",
                    "never",
                    "~/.codex/config.toml"
                ),
                (AgentKind::OpenCode, "bash", "allow", "./opencode.json"),
            ]
        );
        assert_eq!(rules.len(), 9, "{rules:#?}");
        assert_eq!(
            std::fs::read_to_string(h.join(".claude/settings.json"))?,
            before,
            "read only"
        );
        Ok(())
    }
}
