//! MCP servers each agent is configured with, from the files they document:
//! - Claude Code: `.mcp.json` (`mcpServers`), `~/.claude.json` (`mcpServers`, and
//!   `projects["<root>"].mcpServers` for local servers)
//! - Codex: `~/.codex/config.toml` and `.codex/config.toml` (`[mcp_servers.<name>]`)
//! - OpenCode: `opencode.json(c)` in the project and `~/.config/opencode/` (`mcp`)
//!
//! Reading never starts a server; the probe does, on demand only.

use std::path::Path;

use crate::agents::AgentKind;

/// How a server is reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transport {
    /// A local program, started with these arguments.
    Stdio {
        command: String,
        args: Vec<String>,
        /// Its configured environment, given to it by the probe only.
        env: Vec<(String, Secret)>,
    },
    /// A remote endpoint.
    Remote { url: String },
}

/// What can be said without starting it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Configured,
    Disabled,
    /// Its program is not on this machine's PATH.
    MissingBinary,
    /// A remote server: whether it answers or needs a sign-in is known only by probing.
    Remote,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            Self::Configured => "configured",
            Self::Disabled => "disabled",
            Self::MissingBinary => "program not found",
            Self::Remote => "remote (probe to know)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub name: String,
    pub agent: AgentKind,
    pub transport: Transport,
    pub state: State,
    /// The file it is configured in.
    pub source: String,
}

/// Every server configured for the project at `root`, `home` being the person's home.
pub fn servers(root: &Path, home: &Path) -> Vec<Server> {
    let mut out = Vec::new();
    let json = |path: &Path| super::config::json(path);
    let show = |path: &Path| super::shown_path(path, root, home);
    // Claude Code.
    let project = root.join(".mcp.json");
    if let Some(v) = json(&project) {
        out.extend(from_json(
            v.get("mcpServers"),
            AgentKind::Claude,
            &show(&project),
        ));
    }
    let user = home.join(".claude.json");
    if let Some(v) = json(&user) {
        out.extend(from_json(
            v.get("mcpServers"),
            AgentKind::Claude,
            &show(&user),
        ));
        let local = v
            .get("projects")
            .and_then(|p| p.get(root.to_string_lossy().as_ref()))
            .and_then(|p| p.get("mcpServers"));
        out.extend(from_json(
            local,
            AgentKind::Claude,
            &format!("{} (this project)", show(&user)),
        ));
    }
    // Codex: the same entries, in TOML.
    for path in super::config::codex(root, home) {
        if let Some(v) = super::config::toml(&path) {
            out.extend(from_json(
                v.get("mcp_servers"),
                AgentKind::Codex,
                &show(&path),
            ));
        }
    }
    // OpenCode.
    for path in super::config::opencode(root, home) {
        if let Some(v) = json(&path) {
            let mcp = v.get("mcp");
            let servers = mcp.and_then(|m| m.get("servers")).or(mcp);
            out.extend(from_json(servers, AgentKind::OpenCode, &show(&path)));
        }
    }
    out
}

/// Claude Code and Codex (`command`, `args`, `env`, `url`) and OpenCode (`command` as a
/// list, `environment`, `url`, `enabled`) entries.
fn from_json(map: Option<&serde_json::Value>, agent: AgentKind, source: &str) -> Vec<Server> {
    let Some(map) = map.and_then(serde_json::Value::as_object) else {
        return Vec::new();
    };
    map.iter()
        .filter(|(_, v)| v.is_object())
        .filter_map(|(name, v)| {
            let strings = |key: &str| -> Vec<String> {
                v.get(key)
                    .and_then(serde_json::Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let transport = match (v.get("url").and_then(|u| u.as_str()), v.get("command")) {
                (Some(url), _) => Transport::Remote {
                    url: url.to_string(),
                },
                (None, Some(serde_json::Value::String(command))) => Transport::Stdio {
                    command: command.clone(),
                    args: strings("args"),
                    env: json_env(v.get("env").or_else(|| v.get("environment"))),
                },
                (None, Some(serde_json::Value::Array(_))) => {
                    let mut parts = strings("command").into_iter();
                    Transport::Stdio {
                        command: parts.next()?,
                        args: parts.collect(),
                        env: json_env(v.get("environment").or_else(|| v.get("env"))),
                    }
                }
                _ => return None,
            };
            let disabled = v.get("enabled").and_then(serde_json::Value::as_bool) == Some(false)
                || v.get("disabled").and_then(serde_json::Value::as_bool) == Some(true);
            Some(server(name, agent, transport, disabled, source))
        })
        .collect()
}

fn json_env(env: Option<&serde_json::Value>) -> Vec<(String, Secret)> {
    env.and_then(serde_json::Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), Secret(v.as_str()?.to_string()))))
                .collect()
        })
        .unwrap_or_default()
}

fn server(
    name: &str,
    agent: AgentKind,
    transport: Transport,
    disabled: bool,
    source: &str,
) -> Server {
    let state = match &transport {
        _ if disabled => State::Disabled,
        Transport::Remote { .. } => State::Remote,
        Transport::Stdio { command, .. } if !program_exists(command) => State::MissingBinary,
        Transport::Stdio { .. } => State::Configured,
    };
    Server {
        name: name.to_string(),
        agent,
        transport,
        state,
        source: source.to_string(),
    }
}

fn program_exists(command: &str) -> bool {
    let path = Path::new(command);
    if path.is_absolute() {
        return path.is_file();
    }
    crate::agents::find_in_path(command).is_some()
}

/// A configured value (an env variable's) that must never be shown.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
