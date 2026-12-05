//! The targets a project's own runners offer — Makefile, justfile, Taskfile, mise tasks,
//! package.json scripts — each with the exact command that runs it, read from the files
//! only. Checks and the environment each choose the targets they mean.

use std::path::Path;

/// A target and how the project's people run it: `test` → `just test`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub command: String,
}

/// A runner's file and its targets, in the file's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runner {
    pub file: &'static str,
    pub targets: Vec<Target>,
}

fn first(root: &Path, names: &[&'static str]) -> Option<(&'static str, String)> {
    names
        .iter()
        .find_map(|n| Some((*n, std::fs::read_to_string(root.join(n)).ok()?)))
}

fn runner(file: &'static str, names: impl Iterator<Item = String>, program: &str) -> Runner {
    Runner {
        file,
        targets: names
            .map(|name| Target {
                command: format!("{program} {name}"),
                name,
            })
            .collect(),
    }
}

/// Targets at the start of a line (`test:` or `test arg:`), as in Makefiles and justfiles.
fn heads(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines()
        .filter(|l| !l.starts_with([' ', '\t', '#', '.']))
        .filter_map(|l| l.split_once(':').map(|(head, _)| head))
        .filter_map(|head| head.split_whitespace().next())
        .map(str::to_string)
}

pub fn make(root: &Path) -> Option<Runner> {
    let (file, text) = first(root, &["Makefile", "makefile"])?;
    Some(runner(
        file,
        heads(&text).collect::<Vec<_>>().into_iter(),
        "make",
    ))
}

pub fn just(root: &Path) -> Option<Runner> {
    let (file, text) = first(root, &["justfile", "Justfile"])?;
    Some(runner(
        file,
        heads(&text).collect::<Vec<_>>().into_iter(),
        "just",
    ))
}

/// Tasks of a Taskfile (`  test:` under `tasks:`).
pub fn task(root: &Path) -> Option<Runner> {
    let (file, text) = first(root, &["Taskfile.yml", "Taskfile.yaml"])?;
    let names: Vec<String> = text
        .lines()
        .skip_while(|l| l.trim_end() != "tasks:")
        .skip(1)
        .filter(|l| l.starts_with("  ") && !l.starts_with("   "))
        .filter_map(|l| l.trim().strip_suffix(':'))
        .map(str::to_string)
        .collect();
    Some(runner(file, names.into_iter(), "task"))
}

/// mise tasks (`[tasks.test]`, `[tasks."db:migrate"]`).
pub fn mise(root: &Path) -> Option<Runner> {
    let (file, text) = first(root, &["mise.toml", ".mise.toml"])?;
    let names: Vec<String> = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("[tasks.")?.strip_suffix(']'))
        .map(|task| task.trim_matches('"').to_string())
        .collect();
    Some(runner(file, names.into_iter(), "mise run"))
}

/// npm scripts, run with the package manager the lockfile names.
pub fn node(root: &Path) -> Option<Runner> {
    let (file, text) = first(root, &["package.json"])?;
    let scripts = serde_json::from_str::<serde_json::Value>(&text)
        .ok()?
        .get("scripts")?
        .as_object()?
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    let manager = [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lockb", "bun"),
        ("bun.lock", "bun"),
    ]
    .iter()
    .find(|(lock, _)| root.join(lock).exists())
    .map_or("npm", |(_, manager)| manager);
    Some(runner(file, scripts.into_iter(), &format!("{manager} run")))
}

#[cfg(test)]
mod tests {
    use super::{just, make, mise, node, task};

    #[test]
    fn each_runner_lists_its_targets_with_the_command_that_runs_them() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        std::fs::write(
            root.join("Makefile"),
            ".PHONY: test\ntest:\n\tcargo test\n# lint:\nbuild dist: deps\n",
        )?;
        std::fs::write(root.join("justfile"), "up arg:\n    x\n")?;
        std::fs::write(
            root.join("Taskfile.yml"),
            "version: '3'\ntasks:\n  dev:\n    cmds: [x]\n",
        )?;
        std::fs::write(
            root.join("mise.toml"),
            "[tasks.\"db:migrate\"]\nrun = \"x\"\n",
        )?;
        std::fs::write(root.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#)?;
        std::fs::write(root.join("yarn.lock"), "")?;
        let commands = |r: Option<super::Runner>| -> Vec<String> {
            r.map(|r| r.targets.into_iter().map(|t| t.command).collect())
                .unwrap_or_default()
        };
        assert_eq!(commands(make(root)), ["make test", "make build"]);
        assert_eq!(commands(just(root)), ["just up"]);
        assert_eq!(commands(task(root)), ["task dev"]);
        assert_eq!(commands(mise(root)), ["mise run db:migrate"]);
        assert_eq!(commands(node(root)), ["yarn run dev"]);
        assert!(make(tempfile::tempdir()?.path()).is_none());
        Ok(())
    }
}
