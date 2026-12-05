//! Command Recipes and Agent Profiles: launches people repeat ("Claude in plan mode on
//! this repo"), named once in TOML — agent, model, instructions, allowed tools and extra
//! flags, each passed through the agent's own flags. Global in `~/.config/koon/recipes.toml`, per repository in
//! `.koon/recipes.toml` (or the older `.work/recipes.toml`) (which wins on the same name).

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::Deserialize;

use crate::agents::{AgentKind, LaunchPlan, launch_plan};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub name: String,
    pub agent: AgentKind,
    /// Extra arguments for the agent, after work's own.
    pub args: Vec<String>,
    /// First prompt, given to the agent (never sent by work on its own).
    pub prompt: Option<String>,
    /// Agent Profile: the model to use (`--model`).
    pub model: Option<String>,
    /// Agent Profile: instructions added to the agent's own.
    pub instructions: Option<String>,
    /// Agent Profile: tools allowed without asking.
    pub allowed_tools: Vec<String>,
}

/// Everything a recipes file declares: launches, and the workflows built on them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    pub recipes: Vec<Recipe>,
    pub workflows: Vec<koon_engine::workflow::Workflow>,
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    recipe: Vec<Entry>,
    #[serde(default)]
    workflow: Vec<koon_engine::workflow::Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    agent: String,
    #[serde(default)]
    args: Vec<String>,
    prompt: Option<String>,
    model: Option<String>,
    instructions: Option<String>,
    #[serde(default)]
    allowed_tools: Vec<String>,
}

pub fn global_path(config_dir: &Path) -> PathBuf {
    config_dir.join("recipes.toml")
}

pub fn repo_path(root: &Path) -> PathBuf {
    let path = root.join(".koon").join("recipes.toml");
    let legacy = root.join(".work").join("recipes.toml");
    if !path.exists() && legacy.exists() {
        legacy
    } else {
        path
    }
}

/// Recipes and workflows of one file; a missing file has none. Errors name the file and
/// the line.
pub fn read(path: &Path) -> Result<Book> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(Book::default());
    };
    let file: File = toml::from_str(&text).map_err(|err| {
        let line = err
            .span()
            .map(|span| text[..span.start.min(text.len())].matches('\n').count() + 1);
        let at = line.map_or_else(String::new, |l| format!(", line {l}"));
        anyhow::anyhow!("{}{at}: {}", path.display(), err.message())
    })?;
    let recipes = file
        .recipe
        .into_iter()
        .map(|e| {
            let agent = AgentKind::parse(&e.agent).with_context(|| {
                format!(
                    "{}: recipe '{}': unknown agent '{}' (claude, codex, opencode)",
                    path.display(),
                    e.name,
                    e.agent
                )
            })?;
            Ok(Recipe {
                name: e.name,
                agent,
                args: e.args,
                prompt: e.prompt,
                model: e.model,
                instructions: e.instructions,
                allowed_tools: e.allowed_tools,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let workflows = file
        .workflow
        .into_iter()
        .map(|e| koon_engine::workflow::from_entry(e, path))
        .collect::<Result<Vec<_>>>()?;
    Ok(Book { recipes, workflows })
}

/// Global entries, overridden by the repository's on the same name.
fn merged<T>(global: Vec<T>, repo: Vec<T>, name: impl Fn(&T) -> &str) -> Vec<T> {
    let mut all: Vec<T> = global
        .into_iter()
        .filter(|g| !repo.iter().any(|r| name(r) == name(g)))
        .collect();
    all.extend(repo);
    all
}

/// The global book, overridden by the repository's on the same name; a workflow whose
/// profile names no recipe is refused here, not at its Start step.
pub fn load(config_dir: &Path, root: &Path) -> Result<Book> {
    let repo = read(&repo_path(root))?;
    let global = read(&global_path(config_dir))?;
    let book = Book {
        recipes: merged(global.recipes, repo.recipes, |r| &r.name),
        workflows: merged(global.workflows, repo.workflows, |w| &w.name),
    };
    if let Some(w) = book
        .workflows
        .iter()
        .find(|w| !book.recipes.iter().any(|r| r.name == w.profile))
    {
        anyhow::bail!(
            "workflow '{}': no recipe named '{}' (its profile)",
            w.name,
            w.profile
        );
    }
    Ok(book)
}

/// What the recipe runs here, exactly.
pub fn plan(recipe: &Recipe, root: &Path) -> LaunchPlan {
    let base = launch_plan(
        recipe.agent,
        &recipe.name,
        recipe.prompt.as_deref(),
        root,
        None,
    );
    // The prompt stays last for agents that take it as their final argument.
    let (mut args, prompt) = match (&recipe.prompt, base.args.last()) {
        (Some(p), Some(last)) if last.contains(p.as_str()) => {
            let mut args = base.args.clone();
            let prompt = args.pop();
            (args, prompt)
        }
        _ => (base.args.clone(), None),
    };
    args.extend(profile_args(recipe).0);
    args.extend(recipe.args.iter().cloned());
    args.extend(prompt);
    LaunchPlan { args, ..base }
}

/// The profile's flags for its agent, and what that agent cannot take as a flag (said,
/// never forced in another way).
pub fn profile_args(recipe: &Recipe) -> (Vec<String>, Vec<String>) {
    let mut args = Vec::new();
    let mut unsupported = Vec::new();
    if let Some(model) = &recipe.model {
        args.extend(["--model".to_string(), model.clone()]);
    }
    let name = recipe.agent.name();
    match recipe.agent {
        AgentKind::Claude => {
            if let Some(text) = &recipe.instructions {
                args.extend(["--append-system-prompt".to_string(), text.clone()]);
            }
            if !recipe.allowed_tools.is_empty() {
                args.extend(["--allowedTools".to_string(), recipe.allowed_tools.join(" ")]);
            }
        }
        AgentKind::Codex | AgentKind::OpenCode | AgentKind::Cursor => {
            if recipe.instructions.is_some() {
                unsupported.push(format!(
                    "{name} takes no instructions flag: put them in AGENTS.md"
                ));
            }
            if !recipe.allowed_tools.is_empty() {
                unsupported.push(format!(
                    "{name} takes no allowed-tools flag: set them in its own config"
                ));
            }
        }
    }
    (args, unsupported)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{load, plan, read};
    use crate::agents::AgentKind;

    #[test]
    fn recipes_load_the_repository_wins_and_errors_say_where() -> anyhow::Result<()> {
        let config = tempfile::tempdir()?;
        let repo = tempfile::tempdir()?;
        std::fs::write(
            config.path().join("recipes.toml"),
            "[[recipe]]\nname = \"Plan\"\nagent = \"claude\"\nargs = [\"--permission-mode\", \"plan\"]\n\n[[recipe]]\nname = \"Review\"\nagent = \"codex\"\n",
        )?;
        std::fs::create_dir(repo.path().join(".work"))?;
        std::fs::write(
            repo.path().join(".work/recipes.toml"),
            "[[recipe]]\nname = \"Review\"\nagent = \"claude\"\nprompt = \"Review the diff\"\n",
        )?;
        let all = load(config.path(), repo.path())?.recipes;
        assert_eq!(all.len(), 2);
        let review = all.iter().find(|r| r.name == "Review").map(|r| r.agent);
        assert_eq!(
            review,
            Some(AgentKind::Claude),
            "the repository's recipe wins"
        );

        let broken = config.path().join("broken.toml");
        std::fs::write(
            &broken,
            "[[recipe]]\nname = \"X\"\nagent = \"claude\"\nwrong = 1\n",
        )?;
        let err = read(&broken)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(
            err.contains("broken.toml") && err.contains("line 4"),
            "{err}"
        );
        Ok(())
    }

    #[test]
    fn the_plan_adds_the_recipe_arguments() -> anyhow::Result<()> {
        let config = tempfile::tempdir()?;
        std::fs::write(
            config.path().join("recipes.toml"),
            "[[recipe]]\nname = \"Plan\"\nagent = \"claude\"\nargs = [\"--permission-mode\", \"plan\"]\n",
        )?;
        let recipes = load(config.path(), Path::new("/nowhere"))?.recipes;
        let p = plan(&recipes[0], Path::new("/code/a"));
        let args = p.args.join(" ");
        assert!(
            args.contains("--permission-mode plan") && args.contains("-n Plan"),
            "{args}"
        );
        Ok(())
    }

    #[test]
    fn a_profile_passes_model_instructions_and_tools_through_the_agents_flags() -> anyhow::Result<()>
    {
        let config = tempfile::tempdir()?;
        std::fs::write(
            config.path().join("recipes.toml"),
            "[[recipe]]\nname = \"Investigate\"\nagent = \"claude\"\nmodel = \"opus\"\ninstructions = \"Read before you write.\"\nallowed_tools = [\"Read\", \"Bash(git log:*)\"]\n\n[[recipe]]\nname = \"Fix\"\nagent = \"codex\"\nmodel = \"gpt-5-codex\"\ninstructions = \"Small diffs.\"\n",
        )?;
        let recipes = load(config.path(), Path::new("/nowhere"))?.recipes;
        let claude = plan(&recipes[0], Path::new("/code/a")).args;
        let has = |args: &[String], pair: [&str; 2]| {
            args.windows(2).any(|w| w[0] == pair[0] && w[1] == pair[1])
        };
        assert!(has(&claude, ["--model", "opus"]), "{claude:?}");
        assert!(
            has(
                &claude,
                ["--append-system-prompt", "Read before you write."]
            ),
            "{claude:?}"
        );
        assert!(
            has(&claude, ["--allowedTools", "Read Bash(git log:*)"]),
            "{claude:?}"
        );
        let (codex, unsupported) = super::profile_args(&recipes[1]);
        assert_eq!(codex, ["--model", "gpt-5-codex"]);
        assert_eq!(
            unsupported,
            ["Codex takes no instructions flag: put them in AGENTS.md"]
        );
        Ok(())
    }

    #[test]
    fn opencode_takes_the_model_and_says_what_it_cannot_take() {
        let recipe = super::Recipe {
            name: "Review".into(),
            agent: AgentKind::OpenCode,
            args: Vec::new(),
            prompt: None,
            model: Some("anthropic/claude-opus".into()),
            instructions: None,
            allowed_tools: vec!["bash".into()],
        };
        let (args, unsupported) = super::profile_args(&recipe);
        assert_eq!(args, ["--model", "anthropic/claude-opus"]);
        assert_eq!(
            unsupported,
            ["OpenCode takes no allowed-tools flag: set them in its own config"]
        );
    }

    // Workflows are read with the recipes.
    use koon_engine::workflow::Step;

    #[test]
    fn workflows_are_read_with_the_recipes_and_errors_say_which() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("recipes.toml");
        std::fs::write(
            &path,
            "[[recipe]]\nname = \"Investigate\"\nagent = \"claude\"\n\n[[workflow]]\nname = \"Implement and verify\"\nprofile = \"Investigate\"\nsteps = [\"start\", \"verify\", \"pull-request\"]\n",
        )?;
        let found = read(&path)?.workflows;
        assert_eq!(
            found[0].steps,
            [Step::Start, Step::Verify, Step::PullRequest]
        );
        std::fs::write(
            &path,
            "[[workflow]]\nname = \"X\"\nprofile = \"P\"\nsteps = [\"deploy\"]\n",
        )?;
        let err = read(&path).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(err.contains("unknown step 'deploy'"), "{err}");
        Ok(())
    }

    #[test]
    fn a_workflow_whose_profile_names_no_recipe_is_refused_at_load() -> anyhow::Result<()> {
        let config = tempfile::tempdir()?;
        std::fs::write(
            config.path().join("recipes.toml"),
            "[[workflow]]\nname = \"Ship\"\nprofile = \"Investigat\"\nsteps = [\"start\"]\n",
        )?;
        let err = load(config.path(), std::path::Path::new("/nowhere"))
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(
            err.contains("workflow 'Ship': no recipe named 'Investigat'"),
            "{err}"
        );
        Ok(())
    }
}
