//! Capability Inventory: the skills, commands, subagents and instruction files this
//! project and this machine offer, and which agent reads each one — only from the
//! locations each agent documents:
//! - Claude Code: code.claude.com/docs/en/{skills,sub-agents,memory}
//! - Codex: learn.chatgpt.com/docs/{build-skills,agent-configuration/agents-md,custom-prompts}
//! - OpenCode: opencode.ai/docs/{skills,commands,agents,rules}

pub mod config;
pub mod doctor;
pub mod expose;
mod frontmatter;
pub mod locations;
pub mod mcp;
pub mod permissions;
pub mod probe;

use std::path::{Path, PathBuf};

use crate::agents::AgentKind;
use locations::{Location, Scope};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Skill,
    Command,
    Subagent,
    Instructions,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Skill => "Skill",
            Self::Command => "Command",
            Self::Subagent => "Subagent",
            Self::Instructions => "Instructions",
        }
    }
}

/// One capability found on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capability {
    pub kind: Kind,
    pub name: String,
    /// Whether its front matter declares the name (else it comes from the file).
    pub named: bool,
    pub description: String,
    pub path: PathBuf,
    pub scope: Scope,
    /// The agents that read it from where it is.
    pub readers: Vec<AgentKind>,
}

impl Capability {
    /// `Claude Code · Codex` — the Compatibility Map of one capability.
    pub fn readers_label(&self) -> String {
        self.readers
            .iter()
            .map(|a| a.name())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// The capabilities, MCP servers and what is wrong with them, read together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub capabilities: Vec<Capability>,
    pub servers: Vec<mcp::Server>,
    pub doctor: Vec<doctor::Finding>,
    /// Permissions in effect per agent (read only).
    pub permissions: Vec<permissions::Rule>,
}

/// Reads the whole inventory (files only: no server is started).
pub fn read_all(root: &Path, home: &Path) -> Inventory {
    let capabilities = inventory(root, home);
    let servers = mcp::servers(root, home);
    let doctor = doctor::check(root, home, &capabilities, &servers);
    Inventory {
        permissions: permissions::read(root, home),
        capabilities,
        servers,
        doctor,
    }
}

/// Everything found for the project at `root`, with `home` as the person's home.
pub fn inventory(root: &Path, home: &Path) -> Vec<Capability> {
    let mut out = Vec::new();
    for location in locations::all(root, home) {
        out.extend(read_location(&location));
    }
    out.extend(plugin_skills(home));
    out.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    out
}

fn read_location(location: &Location) -> Vec<Capability> {
    let files: Vec<PathBuf> = match location.pattern {
        locations::Pattern::File => vec![location.path.clone()],
        locations::Pattern::Markdown => markdown_in(&location.path),
        locations::Pattern::MarkdownTree => markdown_tree(&location.path, 4),
        locations::Pattern::SkillDirs => skill_dirs(&location.path),
    };
    files
        .into_iter()
        .filter(|f| f.is_file())
        .map(|file| {
            capability(
                &file,
                location.kind,
                location.scope,
                location.readers.clone(),
            )
        })
        .collect()
}

fn capability(file: &Path, kind: Kind, scope: Scope, readers: Vec<AgentKind>) -> Capability {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let front = frontmatter::read(&text);
    let fallback = match kind {
        // A skill is named by its folder; other files by their name.
        Kind::Skill => file.parent().and_then(Path::file_name),
        Kind::Instructions => file.file_name(),
        _ => file.file_stem(),
    }
    .map(|n| n.to_string_lossy().into_owned())
    .unwrap_or_default();
    Capability {
        kind,
        named: front.name.is_some(),
        name: front.name.unwrap_or(fallback),
        description: front.description.unwrap_or_default(),
        path: file.to_path_buf(),
        scope,
        readers,
    }
}

fn markdown_in(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| Some(e.ok()?.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "md"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// `*.md` here and in subfolders, `depth` levels down at most.
fn markdown_tree(dir: &Path, depth: usize) -> Vec<PathBuf> {
    let mut files = markdown_in(dir);
    if depth > 0 {
        let mut subdirs: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|d| {
                d.filter_map(|e| Some(e.ok()?.path()))
                    .filter(|p| p.is_dir())
                    .collect()
            })
            .unwrap_or_default();
        subdirs.sort();
        for sub in subdirs {
            files.extend(markdown_tree(&sub, depth - 1));
        }
    }
    files
}

fn skill_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| Some(e.ok()?.path().join("SKILL.md")))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Skills of the Claude Code plugins installed now (`installed_plugins.json`), not the
/// older versions the plugin cache still keeps.
fn plugin_skills(home: &Path) -> Vec<Capability> {
    let manifest = home.join(".claude/plugins/installed_plugins.json");
    let Some(json) = std::fs::read_to_string(manifest)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    else {
        return Vec::new();
    };
    let installs = json
        .get("plugins")
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flat_map(|plugins| plugins.values())
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .filter_map(|i| i.get("installPath")?.as_str());
    installs
        .flat_map(|path| skill_dirs(&Path::new(path).join("skills")))
        .filter(|f| f.is_file())
        .map(|f| capability(&f, Kind::Skill, Scope::Plugin, vec![AgentKind::Claude]))
        .collect()
}

/// What `koon permissions` prints: per agent, the settings in effect with their file,
/// risky ones pointed out, and the instruction files it reads here.
pub fn permissions_report(inventory: &Inventory, root: &Path, home: &Path) -> String {
    let mut out = String::new();
    for agent in AgentKind::ALL {
        out.push_str(&format!("{}\n", agent.name()));
        let rules: Vec<_> = inventory
            .permissions
            .iter()
            .filter(|r| r.agent == agent)
            .collect();
        if rules.is_empty() {
            out.push_str("  permissions  its defaults (no setting found)\n");
        }
        for r in rules {
            let risk = r
                .risk
                .as_deref()
                .map_or_else(String::new, |why| format!("  ⚠ {why}"));
            out.push_str(&format!(
                "  {:<12} {:<32} {}{risk}\n",
                r.what, r.value, r.source
            ));
        }
        let read: Vec<String> = inventory
            .capabilities
            .iter()
            .filter(|c| c.kind == Kind::Instructions && c.readers.contains(&agent))
            .map(|c| shown_path(&c.path, root, home))
            .collect();
        let read = if read.is_empty() {
            "none here".to_string()
        } else {
            read.join(", ")
        };
        out.push_str(&format!("  reads        {read}\n\n"));
    }
    out.push_str("Read only: koon never changes these files.\n");
    out
}

/// What `koon capabilities` prints: the Compatibility Map.
pub fn report(found: &[Capability], root: &Path, home: &Path) -> String {
    if found.is_empty() {
        return "No skill, command, subagent or instruction file found where agents read them.\n"
            .into();
    }
    let mut out = String::new();
    let mut kind = None;
    for c in found {
        if kind != Some(c.kind) {
            if kind.is_some() {
                out.push('\n');
            }
            out.push_str(&format!("{}s\n", c.kind.label()));
            kind = Some(c.kind);
        }
        out.push_str(&format!(
            "  {:<28}{:<34}{}\n",
            koon_engine::fit::start(&c.name, 26),
            c.readers_label(),
            shown_path(&c.path, root, home)
        ));
    }
    out
}

/// `~/.claude/skills/x/SKILL.md`, `./AGENTS.md`.
pub fn shown_path(path: &Path, root: &Path, home: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rest) => format!("./{}", rest.display()),
        Err(_) => koon_engine::places::under_home(path, home),
    }
}

#[cfg(test)]
mod tests;
