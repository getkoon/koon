//! Capability Doctor: a skill shadowed by another of the same name, instruction files
//! that can disagree, an MCP server whose program is missing — each with its fix.

use std::path::Path;

use super::mcp::{Server, State, Transport};
use super::{Capability, Kind};

pub use koon_engine::finding::Finding;

pub fn check(root: &Path, home: &Path, found: &[Capability], servers: &[Server]) -> Vec<Finding> {
    let mut out = duplicates(found, &|p| super::shown_path(p, root, home));
    out.extend(instructions(root));
    out.extend(
        servers
            .iter()
            .filter(|s| s.state == State::MissingBinary)
            .map(|s| {
                let program = match &s.transport {
                    Transport::Stdio { command, .. } => command.as_str(),
                    Transport::Remote { url } => url.as_str(),
                };
                Finding {
                    what: format!(
                        "MCP server {} ({}) runs {program}, not found on this machine",
                        s.name,
                        s.agent.name()
                    ),
                    fix: format!("install {program}, or fix its command in {}", s.source),
                }
            }),
    );
    out
}

/// The same skill name twice for one agent: one of them is shadowed.
fn duplicates(found: &[Capability], show: &dyn Fn(&Path) -> String) -> Vec<Finding> {
    let skills: Vec<&Capability> = found.iter().filter(|c| c.kind == Kind::Skill).collect();
    let mut out = Vec::new();
    for (i, a) in skills.iter().enumerate() {
        for b in skills.iter().skip(i + 1).filter(|b| b.name == a.name) {
            for agent in a.readers.iter().filter(|r| b.readers.contains(r)) {
                out.push(Finding {
                    what: format!(
                        "skill {} twice for {}: {} and {}",
                        a.name,
                        agent.name(),
                        show(&a.path),
                        show(&b.path)
                    ),
                    fix: "rename or remove one: only one of them is used".into(),
                });
            }
        }
    }
    out
}

/// CLAUDE.md and AGENTS.md side by side: Claude Code reads only the first, Codex and
/// OpenCode only the second — unless CLAUDE.md imports AGENTS.md.
fn instructions(root: &Path) -> Vec<Finding> {
    let claude = std::fs::read_to_string(root.join("CLAUDE.md"))
        .or_else(|_| std::fs::read_to_string(root.join(".claude/CLAUDE.md")));
    let (Ok(claude), true) = (claude, root.join("AGENTS.md").is_file()) else {
        return Vec::new();
    };
    if claude.contains("@AGENTS.md") {
        return Vec::new();
    }
    vec![Finding {
        what: "CLAUDE.md and AGENTS.md both here: Claude Code reads only CLAUDE.md, Codex and OpenCode only AGENTS.md".into(),
        fix: "add @AGENTS.md to CLAUDE.md so every agent reads the same rules (or keep one file)".into(),
    }]
}

#[cfg(test)]
mod tests {
    use super::check;
    use crate::agents::AgentKind;
    use crate::capabilities::locations::Scope;
    use crate::capabilities::mcp::{Server, State, Transport};
    use crate::capabilities::{Capability, Kind};

    fn skill(path: &str, readers: &[AgentKind]) -> Capability {
        Capability {
            kind: Kind::Skill,
            named: true,
            name: "review".into(),
            description: String::new(),
            path: path.into(),
            scope: Scope::User,
            readers: readers.to_vec(),
        }
    }

    #[test]
    fn duplicates_contradictions_and_missing_programs_are_reported_with_fixes() -> anyhow::Result<()>
    {
        let root = tempfile::tempdir()?;
        std::fs::write(root.path().join("CLAUDE.md"), "# Rules")?;
        std::fs::write(root.path().join("AGENTS.md"), "# Rules")?;
        let found = [
            skill(
                "/p/.claude/skills/review/SKILL.md",
                &[AgentKind::Claude, AgentKind::OpenCode],
            ),
            skill(
                "/h/.agents/skills/review/SKILL.md",
                &[AgentKind::Codex, AgentKind::OpenCode],
            ),
        ];
        let servers = [Server {
            name: "blender".into(),
            agent: AgentKind::Claude,
            transport: Transport::Stdio {
                command: "uvx".into(),
                args: Vec::new(),
                env: Vec::new(),
            },
            state: State::MissingBinary,
            source: "~/.claude.json".into(),
        }];
        let lines: Vec<String> = check(root.path(), root.path(), &found, &servers)
            .iter()
            .map(|f| format!("{} → {}", f.what, f.fix))
            .collect();
        assert_eq!(lines.len(), 3, "{lines:#?}");
        assert!(
            lines[0].starts_with("skill review twice for OpenCode"),
            "{}",
            lines[0]
        );
        assert!(lines[1].contains("add @AGENTS.md to CLAUDE.md"));
        assert_eq!(
            lines[2],
            "MCP server blender (Claude Code) runs uvx, not found on this machine → install uvx, or fix its command in ~/.claude.json"
        );
        std::fs::write(root.path().join("CLAUDE.md"), "@AGENTS.md\n")?;
        assert_eq!(
            check(root.path(), root.path(), &found[..1], &[]).len(),
            0,
            "an import settles it"
        );
        Ok(())
    }
}
