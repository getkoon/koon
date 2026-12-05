//! A snapshot of everything the screens show, reloaded after each change.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::Result;

use koon_adapters::agents::{self, AgentKind};
use koon_adapters::trackers::Provider;
use koon_engine::git::{self, Changes};
use koon_engine::store::{
    Evidence, ExternalRef, Note, PlanStep, Session, Store, SyncState, Task, WorkspaceEntry,
};
use koon_engine::time;
use koon_engine::workspace::Workspace;

#[derive(Clone, Debug, Default)]
pub struct Data {
    pub root: PathBuf,
    pub name: String,
    pub branch: Option<String>,
    pub has_git: bool,
    pub tasks: Vec<Task>,
    pub plans: BTreeMap<i64, Vec<PlanStep>>,
    pub sessions: Vec<Session>,
    pub changes: Option<Changes>,
    pub git_error: Option<String>,
    /// Supported agents and whether each is installed.
    pub agents: Vec<(AgentKind, bool)>,
    /// Known workspaces, most recent first (for Switch workspace).
    pub recent: Vec<WorkspaceEntry>,
    /// Pinned, hidden and renamed agent sessions (all projects).
    pub marks: Vec<koon_engine::store::SessionMark>,
    /// Session Bookmarks (all projects).
    pub bookmarks: Vec<koon_engine::store::Bookmark>,
    /// Command Recipes and Agent Profiles (global and this repository's).
    pub recipes: Vec<koon_adapters::recipes::Recipe>,
    /// Workflow Recipes, read with the recipes.
    pub workflows: Vec<koon_engine::workflow::Workflow>,
    /// How this project builds, tests and lints (discovered or saved), for Verify.
    pub checks: Vec<koon_engine::checks::Check>,
    /// Why `.koon/checks.toml` could not be read, when it could not.
    pub checks_error: Option<String>,
    /// Acceptance criteria per task, read from their source (Backlog.md file, description).
    pub criteria: Vec<(i64, Vec<koon_engine::acceptance::Criterion>)>,
    pub criterion_marks: Vec<koon_engine::store::CriterionMark>,
    /// Pull requests as last read from GitHub, and which tasks they implement.
    pub pull_requests: Vec<koon_adapters::delivery::PullRequest>,
    pub pr_links: Vec<(i64, String, koon_engine::store::Confidence)>,
    /// Releases: (pull request URL, the first tag containing its merge commit).
    pub releases: Vec<(String, String)>,
    /// The current branch's own commits (not on its base), with their time.
    pub branch_commits: Vec<(String, i64, String)>,
    /// Every remote write koon made, newest first (Sync Preview's record).
    pub writes: Vec<koon_adapters::remote::Written>,
    /// The Work Graph's current links (the screens query them).
    pub links: Vec<koon_engine::store::Link>,
    /// Unresolved review threads on the person's open pull requests.
    pub review_threads: Vec<koon_adapters::delivery::review::Thread>,
    /// Why the recipes could not be read (file and line), when they could not.
    pub recipe_error: Option<String>,
    /// Cached tracker issues assigned to the person.
    pub issues: Vec<ExternalRef>,
    pub sync: Vec<SyncState>,
    /// Trackers connected in the settings.
    pub connected: Vec<Provider>,
    /// Trackers being fetched right now.
    pub syncing: Vec<Provider>,
    /// Work memory of every task (newest first) and its evidence.
    pub notes: Vec<Note>,
    /// Notes of the whole project (no task, no branch), newest first.
    pub project_notes: Vec<Note>,
    /// Notes of the current branch that belong to no task, newest first.
    pub branch_notes: Vec<Note>,
    /// How the project boots, read from its files (never run on detection).
    pub environment: koon_adapters::env::Environment,
    /// Notes whose named file was committed to since (Note Freshness), read from Git.
    pub stale_notes: Vec<koon_engine::freshness::Stale>,
    pub evidence: Vec<Evidence>,
    /// Current `(commit, fingerprint)`, read only when some evidence exists.
    pub code: Option<(String, String)>,
    pub now: i64,
}

impl Data {
    pub fn load(store: &Store, workspace: &Workspace) -> Result<Self> {
        let tasks = store.list_tasks()?;
        let plans = store.all_plans()?;
        let evidence = store.all_task_evidence()?;
        // Two git calls, only when there is evidence whose freshness must be shown.
        let code = if evidence.is_empty() {
            None
        } else {
            koon_engine::git::code_state(&workspace.root)
        };
        let (changes, git_error) = match &workspace.git {
            Some(_) => match git::status(&workspace.root) {
                Ok(changes) => (Some(changes), None),
                Err(err) => (
                    None,
                    Some(koon_engine::errlog::say(
                        "Git status failed",
                        &err,
                        "run git status here to see why; the rest of koon works",
                    )),
                ),
            },
            None => (None, None),
        };
        Ok(Self {
            root: workspace.root.clone(),
            name: workspace.name.clone(),
            branch: workspace.branch().map(str::to_string),
            has_git: workspace.git.is_some(),
            tasks,
            plans,
            sessions: store.list_sessions(false)?,
            marks: Vec::new(),
            bookmarks: Vec::new(),
            recipes: Vec::new(),
            workflows: Vec::new(),
            checks: Vec::new(),
            checks_error: None,
            criteria: Vec::new(),
            criterion_marks: store.criterion_marks()?,
            pull_requests: store.pull_requests()?,
            pr_links: store.pull_request_links()?,
            review_threads: store.review_threads()?,
            links: store.current_links()?,
            releases: Vec::new(),
            branch_commits: Vec::new(),
            writes: store.writes()?,
            recipe_error: None,
            changes,
            git_error,
            agents: agents::detect()
                .into_iter()
                .map(|(k, p)| (k, p.is_some()))
                .collect(),
            recent: Vec::new(),
            issues: store.issues()?,
            sync: store.sync_states()?,
            connected: Vec::new(),
            syncing: Vec::new(),
            code,
            notes: store.all_task_notes()?,
            project_notes: store.notes(&koon_engine::store::Scope::Project)?,
            branch_notes: match workspace.branch() {
                Some(b) => store.notes(&koon_engine::store::Scope::Branch(b.to_string()))?,
                None => Vec::new(),
            },
            stale_notes: Vec::new(),
            environment: koon_adapters::env::detect(&workspace.root),
            evidence,
            now: time::now(),
        })
    }

    pub fn task(&self, id: i64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn plan(&self, task_id: i64) -> &[PlanStep] {
        self.plans.get(&task_id).map_or(&[], Vec::as_slice)
    }

    pub fn sessions_for(&self, task_id: i64) -> impl Iterator<Item = &Session> {
        self.sessions
            .iter()
            .filter(move |s| s.task_id == Some(task_id))
    }

    /// Live (not replaced) memory notes of a task, newest first.
    pub fn notes_of(&self, task_id: i64) -> impl Iterator<Item = &Note> {
        self.notes
            .iter()
            .filter(move |n| n.task_id == Some(task_id))
    }

    /// The file a note names that changed since it was written, if any.
    pub fn stale_file(&self, note_id: i64) -> Option<&str> {
        koon_engine::freshness::file_of(&self.stale_notes, note_id)
    }

    pub fn evidence_of(&self, task_id: i64) -> impl Iterator<Item = &Evidence> {
        self.evidence
            .iter()
            .filter(move |e| e.task_id == Some(task_id))
    }

    /// Whether a task has anything a resume card would carry beyond its title.
    pub fn has_memory(&self, task_id: i64) -> bool {
        self.notes_of(task_id).next().is_some()
            || !self.plan(task_id).is_empty()
            || self.evidence_of(task_id).next().is_some()
    }

    /// The acceptance criteria of a task (empty when its source has none).
    pub fn criteria_of(&self, task_id: i64) -> &[koon_engine::acceptance::Criterion] {
        self.criteria
            .iter()
            .find(|(id, _)| *id == task_id)
            .map_or(&[], |(_, list)| list.as_slice())
    }

    /// What koon recorded about a criterion of a task.
    pub fn criterion_mark(
        &self,
        task_id: i64,
        text: &str,
    ) -> Option<&koon_engine::store::CriterionMark> {
        self.criterion_marks
            .iter()
            .find(|m| m.task_id == task_id && m.text == text)
    }

    /// Pull requests linked to a task as a fact (not a suggestion), newest first.
    pub fn prs_of(&self, task_id: i64) -> Vec<&koon_adapters::delivery::PullRequest> {
        let mut prs: Vec<_> = self
            .pr_links
            .iter()
            .filter(|(id, _, c)| *id == task_id && !c.is_suggestion())
            .filter_map(|(_, url, _)| self.pull_requests.iter().find(|p| p.url == *url))
            .collect();
        prs.sort_by_key(|p| std::cmp::Reverse(p.number));
        prs
    }

    /// Unresolved review threads on a task's open pull requests, with their PR number.
    pub fn threads_of(&self, task_id: i64) -> Vec<(i64, &koon_adapters::delivery::review::Thread)> {
        self.prs_of(task_id)
            .into_iter()
            .filter(|p| {
                matches!(
                    p.state,
                    koon_adapters::delivery::PrState::Open
                        | koon_adapters::delivery::PrState::Draft
                )
            })
            .flat_map(|p| {
                self.review_threads
                    .iter()
                    .filter(move |t| t.pr_url == p.url)
                    .map(move |t| (p.number, t))
            })
            .collect()
    }

    /// The failing CI checks of a task's open pull requests.
    pub fn ci_failures(&self, task_id: i64) -> Vec<&koon_adapters::delivery::Failing> {
        self.prs_of(task_id)
            .into_iter()
            .filter(|p| {
                matches!(
                    p.state,
                    koon_adapters::delivery::PrState::Open
                        | koon_adapters::delivery::PrState::Draft
                )
            })
            .flat_map(|p| p.checks.failing.iter())
            .collect()
    }

    /// The tracker issue a task works on, if any.
    pub fn issue_of(&self, task_id: i64) -> Option<&ExternalRef> {
        self.issues.iter().find(|i| i.task_id == Some(task_id))
    }

    pub fn sync_state(&self, provider: Provider) -> Option<&SyncState> {
        self.sync.iter().find(|s| s.provider == provider.id())
    }

    pub fn installed_agents(&self) -> impl Iterator<Item = AgentKind> + '_ {
        self.agents.iter().filter(|(_, ok)| *ok).map(|(k, _)| *k)
    }
}
