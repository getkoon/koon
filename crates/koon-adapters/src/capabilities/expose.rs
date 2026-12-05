//! Skill Bridge: a project skill one agent reads, exposed to another through that agent's
//! documented location — a symbolic link to the same folder, shown before it is made,
//! never a rewrite of the original. Combinations that cannot work are said.

use std::path::Path;

use super::{Capability, Kind, locations::Scope};
use crate::agents::AgentKind;
use crate::remote::{Change, Outcome};

/// The link that exposes `skill` (at `root`) to the agent that does not read it yet.
pub fn plan(skill: &Capability, root: &Path) -> Result<(AgentKind, Change), String> {
    if skill.kind != Kind::Skill {
        return Err("only skills can be exposed to another agent".into());
    }
    if skill.scope != Scope::Project {
        return Err(
            "only the project's skills are exposed (a personal or plugin skill stays where it is)"
                .into(),
        );
    }
    let folder = skill
        .path
        .parent()
        .ok_or("a skill lives in its own folder")?;
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or("a skill lives in its own folder")?;
    let (agent, place) = match (
        skill.readers.contains(&AgentKind::Claude),
        skill.readers.contains(&AgentKind::Codex),
    ) {
        (true, false) => (AgentKind::Codex, ".agents/skills"),
        (false, true) => (AgentKind::Claude, ".claude/skills"),
        (true, true) => return Err("Claude Code and Codex already read it here".into()),
        (false, false) => {
            return Err("only OpenCode reads it (.opencode/skills): koon exposes Claude Code and Codex skills".into());
        }
    };
    // Codex requires both fields (learn.chatgpt.com/docs/build-skills).
    if agent == AgentKind::Codex && (skill.description.is_empty() || !skill.named) {
        return Err("Codex needs name and description in the skill's front matter: add them first (koon never rewrites it)".into());
    }
    let link = format!("{place}/{name}");
    if root.join(&link).exists() {
        return Err(format!("{link} already exists: nothing to do"));
    }
    let original = folder
        .strip_prefix(root)
        .map_err(|_| "the skill is outside this project")?;
    // Relative, so the link survives a move or a clone of the repository.
    let target = format!("../../{}", original.display());
    Ok((agent, Change::Link { path: link, target }))
}

/// Makes the link the person approved in the preview; nothing is ever overwritten.
pub fn write(root: &Path, path: &str, target: &str) -> Outcome {
    let at = root.join(path);
    if at.exists() || at.is_symlink() {
        return Outcome::Failed(format!("{path} already exists: nothing was overwritten"));
    }
    let made = at
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::os::unix::fs::symlink(target, &at));
    made.map_or_else(
        |err| Outcome::Failed(format!("{path}: {err}")),
        |()| Outcome::Confirmed,
    )
}

#[cfg(test)]
mod tests {
    use super::{plan, write};
    use crate::agents::AgentKind;
    use crate::remote::{Change, Outcome};

    #[test]
    fn a_claude_skill_is_linked_where_codex_reads_and_the_link_is_reversible() -> anyhow::Result<()>
    {
        let root = tempfile::tempdir()?;
        let r = root.path();
        let skill_dir = r.join(".claude/skills/review");
        std::fs::create_dir_all(&skill_dir)?;
        let text = "---\nname: review\ndescription: Review the diff\n---\nBody\n";
        std::fs::write(skill_dir.join("SKILL.md"), text)?;
        let found = crate::capabilities::inventory(r, tempfile::tempdir()?.path());
        let skill = found
            .iter()
            .find(|c| c.name == "review")
            .ok_or_else(|| anyhow::anyhow!("no skill"))?;
        let (agent, change) = plan(skill, r).map_err(anyhow::Error::msg)?;
        assert_eq!(agent, AgentKind::Codex);
        assert_eq!(
            change,
            Change::Link {
                path: ".agents/skills/review".into(),
                target: "../../.claude/skills/review".into()
            }
        );
        assert!(!r.join(".agents").exists(), "planned, not made");
        let Change::Link { path, target } = &change else {
            return Err(anyhow::anyhow!("a link"));
        };
        assert_eq!(write(r, path, target), Outcome::Confirmed);
        assert_eq!(
            std::fs::read_to_string(r.join(".agents/skills/review/SKILL.md"))?,
            text
        );
        let after = crate::capabilities::inventory(r, tempfile::tempdir()?.path());
        assert!(
            after
                .iter()
                .any(|c| c.name == "review" && c.readers.contains(&AgentKind::Codex))
        );
        assert_eq!(
            std::fs::read_to_string(skill_dir.join("SKILL.md"))?,
            text,
            "original untouched"
        );
        // Reversible: removing the link leaves the original as it was.
        std::fs::remove_file(r.join(".agents/skills/review"))?;
        assert!(skill_dir.join("SKILL.md").is_file());
        Ok(())
    }

    #[test]
    fn unsupported_combinations_are_said() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let r = root.path();
        let dir = r.join(".claude/skills/terse");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("SKILL.md"), "Just a body, no front matter")?;
        let found = crate::capabilities::inventory(r, tempfile::tempdir()?.path());
        let terse = found
            .iter()
            .find(|c| c.name == "terse")
            .ok_or_else(|| anyhow::anyhow!("no skill"))?;
        let said = plan(terse, r).err().unwrap_or_default();
        assert!(said.contains("Codex needs name and description"), "{said}");
        let personal = crate::capabilities::Capability {
            scope: crate::capabilities::locations::Scope::User,
            ..terse.clone()
        };
        assert!(plan(&personal, r).is_err_and(|e| e.contains("only the project's skills")));
        Ok(())
    }
}

#[cfg(test)]
mod said {
    use super::plan;
    use crate::agents::AgentKind;
    use crate::capabilities::locations::Scope;
    use crate::capabilities::{Capability, Kind};

    fn skill(readers: &[AgentKind]) -> Capability {
        Capability {
            kind: Kind::Skill,
            name: "review".into(),
            named: true,
            description: "Review".into(),
            path: "/p/.opencode/skills/review/SKILL.md".into(),
            scope: Scope::Project,
            readers: readers.to_vec(),
        }
    }

    #[test]
    fn what_cannot_be_exposed_is_said_as_it_is() {
        let root = std::path::Path::new("/p");
        let only_opencode = plan(&skill(&[AgentKind::OpenCode]), root)
            .err()
            .unwrap_or_default();
        assert!(
            only_opencode.contains("only OpenCode reads it"),
            "{only_opencode}"
        );
        let both = plan(&skill(&[AgentKind::Claude, AgentKind::Codex]), root)
            .err()
            .unwrap_or_default();
        assert!(
            both.contains("Claude Code and Codex already read it"),
            "{both}"
        );
    }
}
