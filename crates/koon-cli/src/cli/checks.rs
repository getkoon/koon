//! `koon checks`: the checks koon runs to verify work here — discovered from the
//! project's files, then added, changed or removed, and saved in `.koon/checks.toml`.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Result, bail};
use clap::Subcommand;

use koon::checks::{self, Check, Kind, Origin};

#[derive(Debug, Subcommand)]
pub enum ChecksCmd {
    /// Add a check, or change the one of the same name.
    Add {
        /// As shown: "Unit tests".
        name: String,
        /// The shell command, run from the repository root.
        command: String,
        /// build, test, lint, types or other.
        #[arg(long, default_value = "test")]
        kind: String,
    },
    /// Remove a check.
    Remove { name: String },
}

pub fn run(root: &Path, cmd: Option<ChecksCmd>) -> Result<()> {
    let (current, origin) = checks::load(root)?;
    let edited = match cmd {
        None => {
            print!("{}", listing(&current, origin, root));
            return Ok(());
        }
        Some(ChecksCmd::Add {
            name,
            command,
            kind,
        }) => {
            let Some(kind) = Kind::parse(&kind) else {
                bail!("unknown kind '{kind}': build, test, lint, types or other");
            };
            checks::with(&current, Check::new(&name, &command, kind))
        }
        Some(ChecksCmd::Remove { name }) => match checks::without(&current, &name) {
            Some(rest) => rest,
            None => bail!("no check named '{name}' (koon checks lists them)"),
        },
    };
    checks::save(root, &edited)?;
    print!("{}", listing(&edited, Origin::Saved, root));
    Ok(())
}

/// The checks, one per line, and where they come from.
pub fn listing(list: &[Check], origin: Origin, root: &Path) -> String {
    if list.is_empty() {
        return "No check found in this project's files.\n\
                Add one: koon checks add \"Unit tests\" \"make test\" --kind test\n"
            .to_string();
    }
    let width = list
        .iter()
        .map(|c| koon::fit::width(&c.name))
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for c in list {
        let _ = writeln!(out, "○ {}  {}", koon::fit::pad(&c.name, width), c.command);
    }
    let from = match origin {
        Origin::Discovered => {
            "found in the project's files; koon checks add or remove saves them".to_string()
        }
        Origin::Saved => format!("saved in {}", checks::path(root).display()),
    };
    let _ = writeln!(out, "{from}");
    out
}

#[cfg(test)]
mod tests {
    use super::{ChecksCmd, run};
    use koon::checks::{Origin, load};

    #[test]
    fn adding_and_removing_a_check_is_saved() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("Cargo.toml"), "[package]\n")?;
        let add = ChecksCmd::Add {
            name: "Docs".into(),
            command: "cargo doc".into(),
            kind: "other".into(),
        };
        run(dir.path(), Some(add))?;
        run(
            dir.path(),
            Some(ChecksCmd::Remove {
                name: "Lint".into(),
            }),
        )?;
        let (saved, origin) = load(dir.path())?;
        assert_eq!(origin, Origin::Saved);
        let names: Vec<_> = saved.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Compilation", "Unit tests", "Docs"]);
        Ok(())
    }

    #[test]
    fn an_unknown_project_says_how_to_add_a_check() {
        let text = super::listing(&[], Origin::Discovered, std::path::Path::new("."));
        assert!(text.contains("koon checks add"), "{text}");
    }
}
