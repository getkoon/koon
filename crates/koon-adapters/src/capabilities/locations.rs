//! Where each agent documents that it reads skills, commands, subagents and instruction
//! files — the only places the inventory looks.

use std::path::{Path, PathBuf};

use super::Kind;
use crate::agents::AgentKind::{self, Claude, Codex, OpenCode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Project,
    User,
    Plugin,
}

impl Scope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::User => "user",
            Self::Plugin => "plugin",
        }
    }
}

/// How the files of a location are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// One file.
    File,
    /// `*.md` in a folder.
    Markdown,
    /// `*.md` in a folder and its subfolders (rules).
    MarkdownTree,
    /// `*/SKILL.md` in a folder.
    SkillDirs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub kind: Kind,
    pub path: PathBuf,
    pub pattern: Pattern,
    pub scope: Scope,
    pub readers: Vec<AgentKind>,
}

fn at(
    kind: Kind,
    path: PathBuf,
    pattern: Pattern,
    scope: Scope,
    readers: &[AgentKind],
) -> Location {
    Location {
        kind,
        path,
        pattern,
        scope,
        readers: readers.to_vec(),
    }
}

/// Every documented location for the project at `root`.
pub fn all(root: &Path, home: &Path) -> Vec<Location> {
    [
        skills(root, home),
        commands(root, home),
        subagents(root, home),
        instructions(root, home),
    ]
    .concat()
}

/// code.claude.com/docs/en/skills; learn.chatgpt.com/docs/build-skills (Codex reads
/// `.agents/skills`); opencode.ai/docs/skills (OpenCode reads all three).
fn skills(p: &Path, h: &Path) -> Vec<Location> {
    use Pattern::SkillDirs;
    use Scope::{Project, User};
    vec![
        at(
            Kind::Skill,
            p.join(".claude/skills"),
            SkillDirs,
            Project,
            &[Claude, OpenCode],
        ),
        at(
            Kind::Skill,
            h.join(".claude/skills"),
            SkillDirs,
            User,
            &[Claude, OpenCode],
        ),
        at(
            Kind::Skill,
            p.join(".agents/skills"),
            SkillDirs,
            Project,
            &[Codex, OpenCode],
        ),
        at(
            Kind::Skill,
            h.join(".agents/skills"),
            SkillDirs,
            User,
            &[Codex, OpenCode],
        ),
        at(
            Kind::Skill,
            p.join(".opencode/skills"),
            SkillDirs,
            Project,
            &[OpenCode],
        ),
        at(
            Kind::Skill,
            h.join(".config/opencode/skills"),
            SkillDirs,
            User,
            &[OpenCode],
        ),
    ]
}

/// Commands and custom prompts (Codex: learn.chatgpt.com/docs/custom-prompts;
/// OpenCode: opencode.ai/docs/commands).
fn commands(p: &Path, h: &Path) -> Vec<Location> {
    use Pattern::Markdown;
    use Scope::{Project, User};
    vec![
        at(
            Kind::Command,
            p.join(".claude/commands"),
            Markdown,
            Project,
            &[Claude],
        ),
        at(
            Kind::Command,
            h.join(".claude/commands"),
            Markdown,
            User,
            &[Claude],
        ),
        at(
            Kind::Command,
            h.join(".codex/prompts"),
            Markdown,
            User,
            &[Codex],
        ),
        at(
            Kind::Command,
            p.join(".opencode/commands"),
            Markdown,
            Project,
            &[OpenCode],
        ),
        at(
            Kind::Command,
            h.join(".config/opencode/commands"),
            Markdown,
            User,
            &[OpenCode],
        ),
    ]
}

/// code.claude.com/docs/en/sub-agents; opencode.ai/docs/agents.
fn subagents(p: &Path, h: &Path) -> Vec<Location> {
    use Pattern::Markdown;
    use Scope::{Project, User};
    vec![
        at(
            Kind::Subagent,
            p.join(".claude/agents"),
            Markdown,
            Project,
            &[Claude],
        ),
        at(
            Kind::Subagent,
            h.join(".claude/agents"),
            Markdown,
            User,
            &[Claude],
        ),
        at(
            Kind::Subagent,
            p.join(".opencode/agents"),
            Markdown,
            Project,
            &[OpenCode],
        ),
        at(
            Kind::Subagent,
            h.join(".config/opencode/agents"),
            Markdown,
            User,
            &[OpenCode],
        ),
    ]
}

/// code.claude.com/docs/en/memory; learn.chatgpt.com/docs/agent-configuration/agents-md;
/// opencode.ai/docs/rules. Who reads AGENTS.md and CLAUDE.md depends on which exists.
fn instructions(p: &Path, h: &Path) -> Vec<Location> {
    use Kind::Instructions;
    use Pattern::{File, MarkdownTree};
    use Scope::{Project, User};
    let has_claude_md = p.join("CLAUDE.md").is_file() || p.join(".claude/CLAUDE.md").is_file();
    let agents_md: &[AgentKind] = if has_claude_md {
        &[Codex, OpenCode]
    } else {
        &[Claude, Codex, OpenCode]
    };
    let claude_md: &[AgentKind] = if p.join("AGENTS.md").is_file() {
        &[Claude]
    } else {
        &[Claude, OpenCode]
    };
    let global_claude_md: &[AgentKind] = if h.join(".config/opencode/AGENTS.md").is_file() {
        &[Claude]
    } else {
        &[Claude, OpenCode]
    };
    let mut out = vec![
        at(Instructions, p.join("CLAUDE.md"), File, Project, claude_md),
        at(
            Instructions,
            p.join(".claude/CLAUDE.md"),
            File,
            Project,
            claude_md,
        ),
        at(
            Instructions,
            p.join("CLAUDE.local.md"),
            File,
            Project,
            &[Claude],
        ),
        at(
            Instructions,
            p.join(".claude/rules"),
            MarkdownTree,
            Project,
            &[Claude],
        ),
        at(Instructions, p.join("AGENTS.md"), File, Project, agents_md),
        at(
            Instructions,
            p.join("AGENTS.override.md"),
            File,
            Project,
            &[Codex],
        ),
        at(
            Instructions,
            h.join(".claude/CLAUDE.md"),
            File,
            User,
            global_claude_md,
        ),
        at(
            Instructions,
            h.join(".claude/rules"),
            MarkdownTree,
            User,
            &[Claude],
        ),
        at(
            Instructions,
            h.join(".codex/AGENTS.md"),
            File,
            User,
            &[Codex],
        ),
        at(
            Instructions,
            h.join(".config/opencode/AGENTS.md"),
            File,
            User,
            &[OpenCode],
        ),
    ];
    // Claude Code also reads the CLAUDE.md of the folders above, up to the home.
    out.extend(
        p.ancestors()
            .skip(1)
            .take_while(|a| *a != h && a.parent().is_some())
            .map(|a| at(Instructions, a.join("CLAUDE.md"), File, Project, &[Claude])),
    );
    out
}
