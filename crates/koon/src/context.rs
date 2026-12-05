//! Everything opened once at start: settings, workspace, its store, the registry.

use std::path::Path;

use anyhow::{Context as _, Result};

use koon_adapters::settings::Settings;
use koon_engine::paths;
use koon_engine::store::{Registry, Store};
use koon_engine::workspace::Workspace;

pub struct Context {
    pub settings: Settings,
    pub workspace: Workspace,
    pub store: Store,
    pub registry: Registry,
    /// Messages to show once (recovered database, invalid settings…).
    pub notices: Vec<String>,
    /// True the first time this workspace is opened.
    pub first_time: bool,
    /// Results of the running tracker sync, if one is running.
    pub sync_rx: Option<std::sync::mpsc::Receiver<koon_adapters::trackers::sync::SyncResult>>,
    /// Pull requests being read from GitHub (`gh`), with the tracker sync.
    pub delivery_rx: Option<std::sync::mpsc::Receiver<koon_adapters::delivery::github::Read>>,
    /// When to read the pull requests again (CI Radar), and failed reads in a row.
    pub delivery_due: Option<std::time::Instant>,
    pub delivery_failures: u32,
    /// Trackers being fetched right now.
    pub syncing: Vec<koon_adapters::trackers::Provider>,
    /// Backlog.md, when the workspace has a `backlog/` folder.
    pub backlog: Option<koon_adapters::backlog::Backlog>,
}

/// Only the workspace's database: for hooks that run after every tool call and must stay
/// fast (no Backlog.md sync, no registry, no process checks).
pub fn open_store(dir: &Path) -> Result<Store> {
    let (settings, _) = Settings::load(&Settings::path()?);
    let workspace = Workspace::detect(dir)?;
    let (store, _) = Store::open(&paths::workspace_db(&settings.data_dir()?, &workspace.root))?;
    Ok(store)
}

impl Context {
    pub fn open(dir: &Path) -> Result<Self> {
        let settings_path = Settings::path()?;
        let (settings, settings_notice) = Settings::load(&settings_path);
        let data_dir = settings.data_dir()?;
        let workspace = Workspace::detect(dir)?;
        let registry = Registry::open(&paths::registry_db(&data_dir))?;
        let first_time = !registry.knows(&workspace.root)?;
        registry.touch(&workspace.root, &workspace.name)?;
        let (store, store_notice) = Store::open(&paths::workspace_db(&data_dir, &workspace.root))?;
        let stale = store.reconcile_running(koon_adapters::agents::is_alive)?;
        let stale_notice = (stale > 0).then(|| {
            format!("{stale} session(s) ended while koon was closed: their state is unknown")
        });
        let notices = [settings_notice, store_notice, stale_notice]
            .into_iter()
            .flatten()
            .collect();
        Ok(Self {
            settings,
            workspace,
            store,
            registry,
            notices,
            first_time,
            sync_rx: None,
            delivery_rx: None,
            delivery_due: None,
            delivery_failures: 0,
            syncing: Vec::new(),
            backlog: None,
        }
        .with_backlog())
    }
}

#[cfg(test)]
impl Context {
    /// A context on `dir` with an in-memory store and registry, and a data directory that
    /// does not exist: tests never touch the person's own data.
    pub fn in_memory(dir: &Path) -> Result<Self> {
        Ok(Self {
            settings: Settings {
                storage: Some(dir.join(".koon-test-data")),
                ..Settings::default()
            },
            workspace: Workspace::detect(dir)?,
            store: Store::in_memory()?,
            registry: Registry::in_memory()?,
            notices: Vec::new(),
            first_time: false,
            sync_rx: None,
            delivery_rx: None,
            delivery_due: None,
            delivery_failures: 0,
            syncing: Vec::new(),
            backlog: None,
        })
    }
}

impl Context {
    /// Detects Backlog.md and mirrors its tasks; a broken file never stops the app.
    fn with_backlog(mut self) -> Self {
        self.backlog = koon_adapters::backlog::find(&self.workspace.root);
        if let Err(err) = self.sync_backlog() {
            self.notices.push(koon_engine::errlog::say(
                "Backlog.md not read",
                &err,
                "koon doctor checks the backlog CLI",
            ));
        }
        self
    }

    /// Reads `backlog/tasks/*.md` and mirrors each task into a koon task (same title
    /// and status, linked by its Backlog.md id).
    pub fn sync_backlog(&self) -> Result<()> {
        let Some(backlog) = &self.backlog else {
            return Ok(());
        };
        let tasks = koon_adapters::backlog::read_tasks(backlog)?;
        let fetched: Vec<_> = tasks
            .iter()
            .map(|t| koon_adapters::backlog::to_fetched(t, &backlog.statuses))
            .collect();
        self.store
            .replace_issues(koon_adapters::backlog::PROVIDER, &fetched)?;
        for issue in self
            .store
            .issues()?
            .into_iter()
            .filter(|i| i.provider == koon_adapters::backlog::PROVIDER)
        {
            let task = self.store.task_for_issue(issue.id)?;
            self.store
                .mirror_task(task.id, &issue.title, issue.status_category)?;
        }
        Ok(())
    }

    /// A task named by `T-3`, `3`, or a Backlog.md / tracker id like `TASK-20` or `ORB-142`.
    pub fn resolve_task(&self, text: &str) -> Result<i64> {
        if let Ok(id) = koon_engine::identity::parse_id(text, 'T') {
            return Ok(id);
        }
        let (issues, tasks) = (self.store.issues()?, self.store.list_tasks()?);
        koon_engine::identity::task_of(text.trim(), &issues, &tasks)
            .with_context(|| format!("no task '{text}': use T-3 or an id from koon task list"))
    }

    /// Where a note goes when no task is named: `T-<n>` in the branch, else the task of
    /// the tracker issue named in the branch, else the branch itself.
    pub fn default_scope(&self) -> Result<koon_engine::store::Scope> {
        use koon_engine::store::Scope;
        let branch = self.workspace.branch();
        let (issues, tasks) = (self.store.issues()?, self.store.list_tasks()?);
        if let Some(id) = branch.and_then(|b| koon_engine::identity::task_of(b, &issues, &tasks)) {
            return Ok(Scope::Task(id));
        }
        match branch {
            Some(b) => Ok(Scope::Branch(b.to_string())),
            None => {
                anyhow::bail!("no task in the branch name and no branch: name one with --task T-3")
            }
        }
    }

    /// The resume card of a task or branch, from the local memory only.
    pub fn resume_card(&self, scope: &koon_engine::store::Scope) -> Result<String> {
        Ok(self.fitted_card(scope)?.text)
    }

    /// The resume card with its weight and what was dropped to fit (Context Budget).
    pub fn fitted_card(
        &self,
        scope: &koon_engine::store::Scope,
    ) -> Result<koon_engine::memory::Card> {
        use koon_engine::store::Scope;
        let (task, plan, sessions) = match scope {
            Scope::Task(id) => (
                self.store.get_task(*id)?,
                self.store.plan(*id)?,
                self.store.sessions_for_task(*id)?,
            ),
            Scope::Branch(_) | Scope::Project => (None, Vec::new(), Vec::new()),
        };
        let issue = match scope {
            Scope::Task(id) => self
                .store
                .issues()?
                .into_iter()
                .find(|i| i.task_id == Some(*id)),
            Scope::Branch(_) | Scope::Project => None,
        };
        // Notes of private sessions never reach a card (Private Session).
        let private = self.registry.private_sessions()?;
        let runs = self.store.runs_of(&private)?;
        let notes: Vec<_> = self
            .store
            .notes(scope)?
            .into_iter()
            .filter(|n| !n.from_private(&private, &runs))
            .collect();
        let evidence = self.store.evidence(scope)?;
        let code = if evidence.is_empty() {
            None
        } else {
            koon_engine::git::code_state(&self.workspace.root)
        };
        let session_refs: Vec<&koon_engine::store::Session> = sessions.iter().collect();
        let branch = match scope {
            Scope::Branch(b) => Some(b.as_str()),
            Scope::Project => None,
            Scope::Task(_) => self.workspace.branch(),
        };
        // The project notes the person chose, when the card is not the project's own.
        let project: Vec<_> = match scope {
            Scope::Project => Vec::new(),
            _ => self
                .store
                .notes(&Scope::Project)?
                .into_iter()
                .filter(|n| {
                    n.in_card && n.superseded_at.is_none() && !n.from_private(&private, &runs)
                })
                .collect(),
        };
        let now = koon_engine::time::now();
        let named: Vec<_> = notes.iter().chain(&project).collect();
        let stale = koon_engine::freshness::from_git(&self.workspace.root, &named);
        // Recovery: what the last agent turn on the task left, if a checkpoint says.
        let checkpoint = match scope {
            Scope::Task(id) => self.store.checkpoints_of_task(*id)?.pop(),
            Scope::Branch(_) | Scope::Project => None,
        };
        let blockers = match scope {
            Scope::Task(id) => self.store.blockers_of_task(*id)?,
            Scope::Branch(_) | Scope::Project => Vec::new(),
        };
        let input = koon_engine::memory::CardInput {
            task: task.as_ref(),
            issue: issue.as_ref(),
            branch,
            plan: &plan,
            notes: &notes,
            project: &project,
            evidence: &evidence,
            sessions: &session_refs,
            code: code.as_ref().map(|(a, b)| (a.as_str(), b.as_str())),
            stale: &stale,
            checkpoint: checkpoint.as_ref(),
            blockers: &blockers,
            now,
        };
        let card = koon_engine::memory::fitted(&input);
        // Handed to an agent: a recall, which keeps these notes from going dormant.
        let recalled: Vec<i64> = notes
            .iter()
            .chain(&project)
            .filter(|n| n.superseded_at.is_none() && !koon_engine::brain::dormant(n, now))
            .map(|n| n.id)
            .collect();
        self.store.mark_recalled(&recalled, now)?;
        Ok(card)
    }

    /// Starts a background sync of every connected tracker (no-op when none or running).
    pub fn start_sync(&mut self) -> bool {
        // Pull requests are read whenever trackers are, and even with no tracker.
        let delivery = self.start_delivery();
        if self.sync_rx.is_some() {
            return delivery;
        }
        let sources = koon_adapters::trackers::sync::sources(
            &self.settings,
            &self.workspace.root,
            self.workspace.branch(),
        );
        if sources.is_empty() {
            return delivery;
        }
        self.syncing = sources
            .iter()
            .map(koon_adapters::trackers::sync::Source::provider)
            .collect();
        self.sync_rx = Some(koon_adapters::trackers::sync::spawn(sources));
        true
    }

    /// Syncs every connected tracker and reads the pull requests, then waits for them
    /// (two minutes at most). Returns the errors; what was fetched is stored.
    pub fn sync_and_wait(&mut self) -> Vec<String> {
        const PATIENCE: std::time::Duration = std::time::Duration::from_secs(120);
        let started = std::time::Instant::now();
        self.start_sync();
        let mut errors = Vec::new();
        while self.sync_rx.is_some() || self.delivery_rx.is_some() {
            if started.elapsed() > PATIENCE {
                errors.push("the sync is still running after two minutes: try again later".into());
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            errors.extend(self.collect_sync().unwrap_or_default());
        }
        errors
    }

    /// Reads the pull requests of this repository in the background (read-only).
    fn start_delivery(&mut self) -> bool {
        if self.delivery_rx.is_some() || self.workspace.git.is_none() {
            return false;
        }
        self.delivery_rx = Some(koon_adapters::delivery::github::spawn(
            self.workspace.root.clone(),
        ));
        true
    }

    /// Stores the pull requests read, quietly: offline, the last ones stay with their age.
    fn collect_delivery(&mut self) -> bool {
        let Some(rx) = self.delivery_rx.as_ref() else {
            return false;
        };
        let Ok(read) = rx.try_recv() else {
            return false;
        };
        self.delivery_rx = None;
        self.delivery_failures = match &read {
            Ok(_) => 0,
            Err(_) => self.delivery_failures.saturating_add(1),
        };
        let no_gh = matches!(read, Err(koon_adapters::delivery::github::Unread::NoGh));
        if let Err(err) = koon_adapters::delivery::keep(&self.store, read, koon_engine::time::now())
        {
            koon_engine::errlog::record("Pull requests not stored", &format!("{err:#}"));
        }
        let prs = self.store.pull_requests().unwrap_or_default();
        self.delivery_due = koon_adapters::delivery::next_poll(&prs, self.delivery_failures)
            .filter(|_| !no_gh)
            .map(|wait| std::time::Instant::now() + wait);
        true
    }

    /// CI Radar: reads the pull requests again when it is time (never blocks).
    pub fn poll_delivery(&mut self) {
        if self
            .delivery_due
            .is_some_and(|due| std::time::Instant::now() >= due)
        {
            self.delivery_due = None;
            self.start_delivery();
        }
    }

    /// Stores finished sync results; returns error messages to show (successes stay quiet).
    pub fn collect_sync(&mut self) -> Option<Vec<String>> {
        let delivered = self.collect_delivery();
        let Some(rx) = self.sync_rx.as_ref() else {
            return delivered.then(Vec::new);
        };
        let mut errors = Vec::new();
        let mut got_any = delivered;
        loop {
            match rx.try_recv() {
                Ok(result) => {
                    got_any = true;
                    self.syncing.retain(|p| *p != result.provider);
                    let id = result.provider.id();
                    let outcome = match &result.result {
                        Ok(issues) => {
                            let fetched: Vec<_> = issues
                                .iter()
                                .map(koon_adapters::trackers::sync::to_fetched)
                                .collect();
                            self.store
                                .replace_issues(id, &fetched)
                                .and_then(|()| self.store.set_sync_result(id, None))
                        }
                        Err(message) => {
                            koon_engine::errlog::record(&format!("{id} sync failed"), message);
                            errors.push(message.clone());
                            self.store.set_sync_result(id, Some(message))
                        }
                    };
                    if let Err(err) = outcome {
                        koon_engine::errlog::record(
                            "Synced issues not stored",
                            &format!("{err:#}"),
                        );
                        errors.push(format!("{err:#}"));
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.sync_rx = None;
                    self.syncing.clear();
                    got_any = true;
                    break;
                }
            }
        }
        got_any.then_some(errors)
    }
}
