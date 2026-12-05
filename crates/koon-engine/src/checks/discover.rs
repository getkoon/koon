//! Finds a project's checks by reading its files — never by running anything. The
//! project's own entry points (make, just, task, mise) win over the raw tools: they are
//! how its people already run the checks.

use std::path::Path;

use super::{Check, Kind};

/// Target names that mean a kind of check, in Makefiles, justfiles and task runners.
const TARGETS: [(&str, Kind); 7] = [
    ("build", Kind::Build),
    ("test", Kind::Test),
    ("tests", Kind::Test),
    ("lint", Kind::Lint),
    ("check", Kind::Lint),
    ("typecheck", Kind::Types),
    ("types", Kind::Types),
];

/// The checks of the project at `root`, by kind, from its files only.
pub fn discover(root: &Path) -> Vec<Check> {
    let read = |name: &str| std::fs::read_to_string(root.join(name)).ok();
    // Entry points first: the first check of a kind wins.
    let mut found: Vec<Check> = Vec::new();
    let sources = [
        targets(crate::targets::make(root)),
        targets(crate::targets::just(root)),
        targets(crate::targets::task(root)),
        targets(crate::targets::mise(root)),
        cargo(read("Cargo.toml")),
        node(crate::targets::node(root)),
        python(root, &read),
        go(read("go.mod")),
        pre_commit(root),
    ];
    for check in sources.into_iter().flatten() {
        if !found.iter().any(|c| c.kind == check.kind) {
            found.push(check);
        }
    }
    found.sort_by_key(|c| c.kind);
    found
}

/// The name a check of this kind is shown with.
fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::Build => "Compilation",
        Kind::Test => "Unit tests",
        Kind::Lint => "Lint",
        Kind::Types => "Type check",
        Kind::Other => "Check",
    }
}

fn check(kind: Kind, command: &str) -> Check {
    Check::new(name(kind), command, kind)
}

fn kind_of(target: &str) -> Option<Kind> {
    TARGETS
        .iter()
        .find(|(name, _)| *name == target)
        .map(|(_, kind)| *kind)
}

/// The targets of a runner that mean a kind of check.
fn targets(runner: Option<crate::targets::Runner>) -> Vec<Check> {
    runner
        .into_iter()
        .flat_map(|r| r.targets)
        .filter_map(|t| kind_of(&t.name).map(|k| check(k, &t.command)))
        .collect()
}

fn cargo(text: Option<String>) -> Vec<Check> {
    if text.is_none() {
        return Vec::new();
    }
    vec![
        check(Kind::Build, "cargo build"),
        check(Kind::Test, "cargo test"),
        check(Kind::Lint, "cargo clippy --all-targets -- -D warnings"),
    ]
}

/// The npm scripts that mean a kind of check, the first name found for each kind.
fn node(runner: Option<crate::targets::Runner>) -> Vec<Check> {
    let Some(runner) = runner else {
        return Vec::new();
    };
    let wanted = [
        (Kind::Build, &["build"][..]),
        (Kind::Test, &["test"][..]),
        (Kind::Lint, &["lint"][..]),
        (
            Kind::Types,
            &["typecheck", "type-check", "tsc", "types"][..],
        ),
    ];
    wanted
        .iter()
        .filter_map(|(kind, names)| {
            let script = names
                .iter()
                .find_map(|n| runner.targets.iter().find(|t| t.name == *n))?;
            Some(check(*kind, &script.command))
        })
        .collect()
}

fn python(root: &Path, read: &dyn Fn(&str) -> Option<String>) -> Vec<Check> {
    let pyproject = read("pyproject.toml").unwrap_or_default();
    let has = |section: &str| pyproject.contains(&format!("[tool.{section}"));
    let pytest = has("pytest")
        || root.join("pytest.ini").exists()
        || (!pyproject.is_empty() && root.join("tests").is_dir());
    let mut out = Vec::new();
    if pytest {
        out.push(check(Kind::Test, "pytest"));
    }
    if has("ruff") || root.join("ruff.toml").exists() || root.join(".ruff.toml").exists() {
        out.push(check(Kind::Lint, "ruff check ."));
    }
    if has("mypy") || root.join("mypy.ini").exists() {
        out.push(check(Kind::Types, "mypy ."));
    }
    out
}

fn go(text: Option<String>) -> Vec<Check> {
    if text.is_none() {
        return Vec::new();
    }
    vec![
        check(Kind::Build, "go build ./..."),
        check(Kind::Test, "go test ./..."),
        check(Kind::Lint, "go vet ./..."),
    ]
}

fn pre_commit(root: &Path) -> Vec<Check> {
    if root.join(".pre-commit-config.yaml").exists() {
        vec![check(Kind::Lint, "pre-commit run --all-files")]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::discover;
    use crate::checks::Kind;

    fn project(files: &[(&str, &str)]) -> anyhow::Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        for (name, text) in files {
            let path = dir.path().join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, text)?;
        }
        Ok(dir)
    }

    fn commands(root: &Path) -> Vec<(Kind, String)> {
        discover(root)
            .into_iter()
            .map(|c| (c.kind, c.command))
            .collect()
    }

    #[test]
    fn a_rust_project_builds_tests_and_lints_with_cargo() -> anyhow::Result<()> {
        let dir = project(&[("Cargo.toml", "[package]\nname = \"x\"\n")])?;
        let names: Vec<String> = discover(dir.path()).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["Compilation", "Unit tests", "Lint"]);
        assert_eq!(commands(dir.path())[1], (Kind::Test, "cargo test".into()));
        Ok(())
    }

    #[test]
    fn a_node_project_runs_its_scripts_with_its_package_manager() -> anyhow::Result<()> {
        let package = r#"{"scripts": {"test": "vitest", "lint": "eslint .", "typecheck": "tsc", "dev": "vite"}}"#;
        let dir = project(&[("package.json", package), ("pnpm-lock.yaml", "")])?;
        assert_eq!(
            commands(dir.path()),
            [
                (Kind::Test, "pnpm run test".into()),
                (Kind::Lint, "pnpm run lint".into()),
                (Kind::Types, "pnpm run typecheck".into()),
            ]
        );
        Ok(())
    }

    #[test]
    fn a_python_project_finds_pytest_ruff_and_mypy() -> anyhow::Result<()> {
        let pyproject = "[project]\nname = \"x\"\n[tool.ruff]\n[tool.mypy]\n";
        let dir = project(&[("pyproject.toml", pyproject), ("tests/test_x.py", "")])?;
        assert_eq!(
            commands(dir.path()),
            [
                (Kind::Test, "pytest".into()),
                (Kind::Lint, "ruff check .".into()),
                (Kind::Types, "mypy .".into()),
            ]
        );
        Ok(())
    }

    #[test]
    fn the_projects_own_targets_win_over_the_raw_tools() -> anyhow::Result<()> {
        let makefile = "fast:\n\tcargo test\ntest:\n\t./scripts/test.sh\n.PHONY: test\n";
        let dir = project(&[("Cargo.toml", "[package]\n"), ("Makefile", makefile)])?;
        let found = commands(dir.path());
        assert!(
            found.contains(&(Kind::Test, "make test".into())),
            "{found:?}"
        );
        assert!(
            found.contains(&(Kind::Build, "cargo build".into())),
            "{found:?}"
        );
        Ok(())
    }

    #[test]
    fn justfiles_taskfiles_and_mise_tasks_are_read() -> anyhow::Result<()> {
        let dir = project(&[
            (
                "justfile",
                "lint:\n  ruff .\ntest *args:\n  pytest {{args}}\n",
            ),
            (
                "Taskfile.yml",
                "version: '3'\ntasks:\n  build:\n    cmds: [go build]\n",
            ),
            ("mise.toml", "[tasks.typecheck]\nrun = \"tsc\"\n"),
        ])?;
        assert_eq!(
            commands(dir.path()),
            [
                (Kind::Build, "task build".into()),
                (Kind::Test, "just test".into()),
                (Kind::Lint, "just lint".into()),
                (Kind::Types, "mise run typecheck".into()),
            ]
        );
        Ok(())
    }

    #[test]
    fn an_unknown_project_has_no_check() -> anyhow::Result<()> {
        let dir = project(&[("notes.md", "# notes")])?;
        assert!(discover(dir.path()).is_empty());
        Ok(())
    }

    #[test]
    fn discovery_never_runs_project_code() -> anyhow::Result<()> {
        // A Makefile whose targets would leave a mark if anything ran them.
        let mark = tempfile::tempdir()?;
        let touched = mark.path().join("ran");
        let makefile = format!("test:\n\ttouch {}\n", touched.display());
        let dir = project(&[
            ("Makefile", &makefile),
            ("package.json", "{\"scripts\":{\"test\":\"touch ran\"}}"),
        ])?;
        let found = discover(dir.path());
        assert!(!found.is_empty());
        assert!(!touched.exists() && !dir.path().join("ran").exists());
        Ok(())
    }
}
