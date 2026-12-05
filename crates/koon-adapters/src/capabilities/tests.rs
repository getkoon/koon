use std::path::Path;

use super::{Kind, inventory, report};
use crate::agents::AgentKind::{Claude, Codex, OpenCode};

fn write(path: &Path, text: &str) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)?;
    Ok(())
}

#[test]
fn capabilities_are_listed_per_agent_with_their_path() -> anyhow::Result<()> {
    let (root, home) = (tempfile::tempdir()?, tempfile::tempdir()?);
    let (r, h) = (root.path(), home.path());
    write(
        &r.join(".claude/skills/code-review/SKILL.md"),
        "---\nname: code-review\ndescription: >\n  Review the diff\n  for bugs\n---\nBody",
    )?;
    write(
        &h.join(".agents/skills/deploy/SKILL.md"),
        "---\nname: deploy\ndescription: Ship it\n---\n",
    )?;
    write(
        &h.join(".claude/commands/checkpoint.md"),
        "---\ndescription: Save state\n---\n",
    )?;
    write(&h.join(".codex/prompts/draftpr.md"), "Draft a PR")?;
    write(
        &r.join(".opencode/agents/reviewer.md"),
        "---\ndescription: Reviews\nmode: subagent\n---\n",
    )?;
    write(&r.join("AGENTS.md"), "# Rules")?;
    // A plugin's current version only.
    let current = h.join(".claude/plugins/cache/m/p/2.0.0");
    write(
        &current.join("skills/resume/SKILL.md"),
        "---\ndescription: Where you were\n---\n",
    )?;
    write(
        &h.join(".claude/plugins/cache/m/p/1.0.0/skills/old/SKILL.md"),
        "---\n---\n",
    )?;
    let manifest = format!(
        "{{\"version\":2,\"plugins\":{{\"p@m\":[{{\"installPath\":\"{}\"}}]}}}}",
        current.display()
    );
    write(&h.join(".claude/plugins/installed_plugins.json"), &manifest)?;

    let found = inventory(r, h);
    let rows: Vec<(Kind, &str, String, String)> = found
        .iter()
        .map(|c| {
            (
                c.kind,
                c.name.as_str(),
                c.readers_label(),
                super::shown_path(&c.path, r, h),
            )
        })
        .collect();
    let row = |kind, name: &str, readers: &str, path: &str| {
        (
            kind,
            name.to_string(),
            readers.to_string(),
            path.to_string(),
        )
    };
    let expected = [
        row(
            Kind::Skill,
            "code-review",
            "Claude Code · OpenCode",
            "./.claude/skills/code-review/SKILL.md",
        ),
        row(
            Kind::Skill,
            "deploy",
            "Codex · OpenCode",
            "~/.agents/skills/deploy/SKILL.md",
        ),
        row(
            Kind::Skill,
            "resume",
            "Claude Code",
            "~/.claude/plugins/cache/m/p/2.0.0/skills/resume/SKILL.md",
        ),
        row(
            Kind::Command,
            "checkpoint",
            "Claude Code",
            "~/.claude/commands/checkpoint.md",
        ),
        row(
            Kind::Command,
            "draftpr",
            "Codex",
            "~/.codex/prompts/draftpr.md",
        ),
        row(
            Kind::Subagent,
            "reviewer",
            "OpenCode",
            "./.opencode/agents/reviewer.md",
        ),
        // No CLAUDE.md here: Claude Code reads AGENTS.md too.
        row(
            Kind::Instructions,
            "AGENTS.md",
            "Claude Code · Codex · OpenCode",
            "./AGENTS.md",
        ),
    ];
    let got: Vec<(Kind, String, String, String)> = rows
        .into_iter()
        .map(|(k, n, rd, p)| (k, n.to_string(), rd, p))
        .collect();
    assert_eq!(got, expected);
    assert_eq!(found[0].description, "Review the diff for bugs");
    assert!(report(&found, r, h).contains("Codex · OpenCode"));
    Ok(())
}

#[test]
fn a_claude_md_takes_agents_md_away_from_claude_code() -> anyhow::Result<()> {
    let (root, home) = (tempfile::tempdir()?, tempfile::tempdir()?);
    write(&root.path().join("AGENTS.md"), "a")?;
    write(&root.path().join("CLAUDE.md"), "c")?;
    let found = inventory(root.path(), home.path());
    let readers = |name: &str| {
        found
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.readers.clone())
    };
    assert_eq!(readers("AGENTS.md"), Some(vec![Codex, OpenCode]));
    assert_eq!(
        readers("CLAUDE.md"),
        Some(vec![Claude]),
        "OpenCode reads CLAUDE.md only without AGENTS.md"
    );
    Ok(())
}

#[test]
fn rules_in_subfolders_and_claude_md_above_are_read_by_claude_code() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let parent = home.path().join("code");
    let root = parent.join("app");
    write(&parent.join("CLAUDE.md"), "# Team rules")?;
    write(
        &home.path().join(".claude/rules/common/testing.md"),
        "Tests first",
    )?;
    std::fs::create_dir_all(&root)?;
    let found = inventory(&root, home.path());
    let paths: Vec<String> = found
        .iter()
        .map(|c| super::shown_path(&c.path, &root, home.path()))
        .collect();
    assert!(
        paths.contains(&"~/.claude/rules/common/testing.md".to_string()),
        "{paths:?}"
    );
    assert!(paths.contains(&"~/code/CLAUDE.md".to_string()), "{paths:?}");
    Ok(())
}
