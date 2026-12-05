//! Workflow Recipes: a short named sequence — start an agent with a profile, verify,
//! prepare the pull request — each step shown and run only when the person says so,
//! skippable, stoppable. The pull request goes through the Sync Preview like any write.
//! Declared next to the recipes, as `[[workflow]]`, and read with them (recipes::read).

use std::path::Path;

use anyhow::{Context as _, Result};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Start the agent of the workflow's profile.
    Start,
    /// Run the project's checks on the task.
    Verify,
    /// Prepare the pull request (Sync Preview, nothing sent before Enter there).
    PullRequest,
}

impl Step {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "start" => Some(Self::Start),
            "verify" => Some(Self::Verify),
            "pull-request" | "pr" => Some(Self::PullRequest),
            _ => None,
        }
    }

    pub fn label(self, profile: &str) -> String {
        match self {
            Self::Start => format!("Start the agent with the profile {profile}"),
            Self::Verify => "Verify: run the project's checks".into(),
            Self::PullRequest => "Prepare the pull request (shown before anything is sent)".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub name: String,
    /// The recipe (agent profile) its Start step uses.
    pub profile: String,
    pub steps: Vec<Step>,
}

/// A `[[workflow]]` entry of a recipes file, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    name: String,
    profile: String,
    steps: Vec<String>,
}

/// A workflow from its entry; an unknown step names the file and the workflow.
pub fn from_entry(entry: Entry, path: &Path) -> Result<Workflow> {
    let steps = entry
        .steps
        .iter()
        .map(|s| {
            Step::parse(s).with_context(|| {
                format!(
                    "{}: workflow '{}': unknown step '{s}' (start, verify, pull-request)",
                    path.display(),
                    entry.name
                )
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Workflow {
        name: entry.name,
        profile: entry.profile,
        steps,
    })
}

/// A workflow under way on a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub workflow: Workflow,
    pub task_id: i64,
    /// The step shown now.
    pub step: usize,
    /// What became of the steps before it: `true` ran, `false` skipped.
    pub done: Vec<bool>,
}
