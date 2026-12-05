//! The smart bar: one field finds anything and acts on it. A leading symbol scopes the
//! search: `>` actions, `#` tasks, `@` projects, `/` sessions, `!` memory, `?` ask.
//! Pure: entries are built from the data, the search is tested without a terminal.

use std::path::PathBuf;

use koon::agents::AgentKind;
use koon::app::Data;
use koon::store::{NoteKind, TaskStatus};
use koon::time;

use crate::model::{Views, current_task, kind_word};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Actions,
    Tasks,
    Projects,
    Sessions,
    Memory,
    Ask,
}

impl Scope {
    pub const ALL: [Self; 6] = [
        Self::Actions,
        Self::Tasks,
        Self::Projects,
        Self::Sessions,
        Self::Memory,
        Self::Ask,
    ];

    pub fn symbol(self) -> char {
        match self {
            Self::Actions => '>',
            Self::Tasks => '#',
            Self::Projects => '@',
            Self::Sessions => '/',
            Self::Memory => '!',
            Self::Ask => '?',
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Actions => "actions",
            Self::Tasks => "tasks",
            Self::Projects => "projects",
            Self::Sessions => "sessions",
            Self::Memory => "memory",
            Self::Ask => "ask",
        }
    }

    pub fn from_symbol(c: char) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.symbol() == c)
    }

    /// The scope after this one; `None` after the last (back to everything).
    pub fn next(current: Option<Self>) -> Option<Self> {
        match current {
            None => Some(Self::ALL[0]),
            Some(s) => {
                let i = Self::ALL.iter().position(|x| *x == s).unwrap_or(0);
                Self::ALL.get(i + 1).copied()
            }
        }
    }
}

/// What running an entry does. The interface carries it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Resume(i64),
    NewSession {
        agent: AgentKind,
        task: Option<i64>,
        prompt: Option<String>,
    },
    View(usize),
    FocusTask(i64),
    ShowNote(i64),
    Switch(PathBuf),
    CreateTask(String),
    SetStatus(i64, TaskStatus),
    Archive(i64),
    /// Ask for the text of a note, then remember it on a task (or the project).
    Note {
        task: Option<i64>,
        kind: NoteKind,
    },
    Confirm(i64),
    Forget(i64),
    /// Choose the task a session belongs to.
    Attach(i64),
    AttachTo {
        session: i64,
        task: Option<i64>,
    },
    ToggleStep(i64),
    /// Leave the interface to run a command, show its output, come back.
    Run(Command),
    /// Open a link in the browser, staying in the interface.
    Open(String),
    /// Put text on the clipboard.
    Copy(String),
    /// Open the key page, then ask for the key (and the account, for Jira).
    Connect(koon::trackers::Provider),
    Disconnect(koon::trackers::Provider),
    /// Ask which part of a tracker this workspace looks at.
    Filter(koon::trackers::Provider),
    /// Fetch every connected tracker and the pull requests, in the background.
    Sync,
    /// Everything that sets up a tracker, in one list to choose from.
    Integration(koon::trackers::Provider),
    Quit,
}

/// A command the interface runs outside itself: `koon` with arguments, or another
/// program (`git show`, the browser).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// `None` runs koon itself.
    pub program: Option<String>,
    pub args: Vec<String>,
}

impl Command {
    pub fn koon(args: &[&str]) -> Self {
        Self {
            program: None,
            args: args.iter().map(|a| (*a).to_string()).collect(),
        }
    }

    pub fn program(program: &str, args: &[&str]) -> Self {
        Self {
            program: Some(program.to_string()),
            args: args.iter().map(|a| (*a).to_string()).collect(),
        }
    }

    /// Open a link with the system's opener.
    pub fn open(url: &str) -> Self {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        Self::program(opener, &[url])
    }
}

/// The project's own commands, reachable from the command bar with `>`.
const PROJECT: [(&str, &str, &[&str]); 16] = [
    (
        "Live agents",
        "files, commands, loops, conflicts",
        &["agents"],
    ),
    ("Verify", "run the checks, record the evidence", &["verify"]),
    (
        "Brief",
        "what changed since you last worked here",
        &["brief"],
    ),
    ("Changes", "changed files in the working tree", &["changes"]),
    ("Usage", "tokens per session, task and project", &["usage"]),
    ("Health", "one line from every doctor", &["health"]),
    ("Doctor", "storage, Git and agents", &["doctor"]),
    ("Environment", "how this project boots", &["env"]),
    ("Stats", "how long your work loops take", &["stats"]),
    (
        "Link suggestions",
        "Work Graph: infer links to accept",
        &["graph", "suggest"],
    ),
    (
        "Trackers",
        "Linear and Jira: where each stands",
        &["tracker", "status"],
    ),
    (
        "Sync trackers",
        "fetch issues and pull requests now",
        &["tracker", "sync"],
    ),
    ("Checks", "the checks koon runs here", &["checks"]),
    (
        "Capabilities",
        "skills, commands, instructions per agent",
        &["capabilities"],
    ),
    (
        "Permissions",
        "what each agent may do here",
        &["permissions"],
    ),
    (
        "MCP servers",
        "each agent's servers and what is wrong",
        &["mcp-servers"],
    ),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub scope: Scope,
    pub title: String,
    pub detail: String,
    /// The kind in words, shown on the right (never the symbol alone).
    pub kind: &'static str,
    pub act: Act,
}

fn entry(scope: Scope, title: String, detail: String, kind: &'static str, act: Act) -> Entry {
    Entry {
        scope,
        title,
        detail,
        kind,
        act,
    }
}

pub const VIEWS: [&str; 7] = [
    "Home", "Inbox", "Tasks", "Agents", "Memory", "Activity", "Settings",
];

/// Everything the bar can find, built from the data.
pub fn entries(data: &Data, views: &Views) -> Vec<Entry> {
    let mut out = Vec::new();
    let task = current_task(data);
    if let Some(r) = &views.resume
        && let Some(session) = r.session
    {
        out.push(entry(
            Scope::Actions,
            "Resume work".into(),
            format!("{} · {}", r.key, r.title),
            "Action",
            Act::Resume(session),
        ));
    }
    for agent in data.installed_agents().filter(|a| *a != AgentKind::Cursor) {
        let on = task.and_then(|id| data.task(id)).map_or_else(
            || "a new session".to_string(),
            |t| format!("{} · {}", t.key(), t.title),
        );
        out.push(entry(
            Scope::Actions,
            format!("Start {}", agent.name()),
            on,
            "Action",
            Act::NewSession {
                agent,
                task,
                prompt: None,
            },
        ));
    }
    for (i, v) in VIEWS.iter().enumerate() {
        out.push(entry(
            Scope::Actions,
            format!("Go to {v}"),
            format!("view {}", i + 1),
            "Action",
            Act::View(i),
        ));
    }
    for (title, detail, args) in PROJECT {
        out.push(entry(
            Scope::Actions,
            title.to_string(),
            detail.to_string(),
            "Command",
            Act::Run(Command::koon(args)),
        ));
    }
    // Linear and Jira are set up once for every project, from here.
    for t in &views.setup.trackers {
        let name = t.provider.name();
        let state = if t.connected {
            format!(
                "connected · {} · {}",
                t.filter.as_deref().unwrap_or("everything assigned to you"),
                t.synced
            )
        } else {
            "not connected · connect, paste a key, choose a project".to_string()
        };
        out.push(entry(
            Scope::Actions,
            format!("{name} integration: connect, set up, sync"),
            state,
            "Settings",
            Act::Integration(t.provider),
        ));
    }
    out.push(entry(
        Scope::Actions,
        "Note for the project".into(),
        "a decision, a dead end, a finding, the next step".into(),
        "Memory",
        Act::Note {
            task: None,
            kind: NoteKind::Decision,
        },
    ));
    out.push(entry(
        Scope::Actions,
        "Quit".into(),
        "koon keeps everything".into(),
        "Action",
        Act::Quit,
    ));
    for t in data.tasks.iter().filter(|t| t.status != TaskStatus::Done) {
        out.push(entry(
            Scope::Tasks,
            format!("{} · {}", t.key(), t.title),
            format!(
                "{} · {}",
                t.status.as_str(),
                time::ago(t.updated_at, data.now)
            ),
            "Task",
            Act::FocusTask(t.id),
        ));
    }
    for issue in &data.issues {
        out.push(entry(
            Scope::Tasks,
            format!("{} · {}", issue.key, issue.title),
            format!("{} · {}", issue.provider, issue.status),
            "Issue",
            issue
                .task_id
                .map_or_else(|| Act::CreateTask(issue.title.clone()), Act::FocusTask),
        ));
    }
    for w in &data.recent {
        out.push(entry(
            Scope::Projects,
            w.name.clone(),
            if w.path == data.root {
                "here now".to_string()
            } else {
                time::ago(w.last_opened_at, data.now)
            },
            "Project",
            Act::Switch(w.path.clone()),
        ));
    }
    for s in data.sessions.iter().filter(|s| !s.archived) {
        out.push(entry(
            Scope::Sessions,
            format!("{} · {}", s.agent, s.title),
            format!("{} · {}", s.key(), time::ago(s.last_seen_at, data.now)),
            "Session",
            Act::Resume(s.id),
        ));
    }
    for n in data
        .project_notes
        .iter()
        .chain(&data.notes)
        .filter(|n| n.superseded_at.is_none())
    {
        out.push(entry(
            Scope::Memory,
            n.text.lines().next().unwrap_or("").to_string(),
            format!("{} · {}", kind_word(n.kind), time::date(n.at)),
            "Memory",
            Act::ShowNote(n.id),
        ));
    }
    out
}

/// A leading scope symbol, then the words: `#session` or `# session`.
pub fn parse(raw: &str) -> (Option<Scope>, &str) {
    let trimmed = raw.trim_start();
    let mut chars = trimmed.chars();
    match chars.next().and_then(Scope::from_symbol) {
        Some(scope) => (Some(scope), chars.as_str().trim_start()),
        None => (None, raw),
    }
}

const STOP: [&str; 14] = [
    "the", "a", "an", "is", "are", "my", "of", "to", "when", "after", "in", "on", "it", "we",
];

/// 2 when a word of the text starts with the term, 1 when it starts with its first 4 letters.
fn hit(text: &str, term: &str) -> u32 {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| w.starts_with(term)) {
        2
    } else if term.chars().count() > 4 {
        let stem: String = term.chars().take(4).collect();
        u32::from(words.iter().any(|w| w.starts_with(&stem)))
    } else {
        0
    }
}

fn terms(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split_whitespace()
        .filter(|w| !STOP.contains(w))
        .map(str::to_string)
        .collect()
}

/// Forgiving search: a word in the title weighs three times a word in the detail;
/// half the words must match. Best first, ties in the entries' order.
pub fn search<'a>(entries: &'a [Entry], scope: Option<Scope>, query: &str) -> Vec<&'a Entry> {
    let terms = terms(query);
    let in_scope = entries
        .iter()
        .filter(|e| scope.is_none_or(|s| e.scope == s));
    if terms.is_empty() {
        return in_scope.collect();
    }
    let need = u32::try_from(terms.len().div_ceil(2))
        .unwrap_or(u32::MAX)
        .max(1);
    let mut scored: Vec<(u32, &Entry)> = in_scope
        .map(|e| {
            let (title, detail) = (e.title.to_lowercase(), e.detail.to_lowercase());
            (
                terms
                    .iter()
                    .map(|t| 3 * hit(&title, t) + hit(&detail, t))
                    .sum(),
                e,
            )
        })
        .filter(|(score, _)| *score >= need)
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, e)| e).collect()
}

/// With nothing typed: what matters now, in a few lines.
pub fn suggestions(entries: &[Entry]) -> Vec<&Entry> {
    let mut out: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.title == "Resume work")
        .collect();
    out.extend(
        entries
            .iter()
            .filter(|e| e.scope == Scope::Sessions)
            .take(2),
    );
    out.extend(entries.iter().filter(|e| e.scope == Scope::Tasks).take(2));
    out.extend(
        entries
            .iter()
            .filter(|e| e.scope == Scope::Projects)
            .take(1),
    );
    out
}

/// `?`: the note that best answers the question, if one does.
pub fn answer<'a>(entries: &'a [Entry], question: &str) -> Option<&'a Entry> {
    search(entries, Some(Scope::Memory), question)
        .into_iter()
        .next()
}

/// When nothing matches, the bar still offers a way forward.
pub fn fallbacks(query: &str, task: Option<i64>) -> Vec<Entry> {
    let q = query.trim().to_string();
    vec![
        entry(
            Scope::Ask,
            format!("Ask Claude: “{q}”"),
            "starts Claude with this question and the task’s context".into(),
            "Agent",
            Act::NewSession {
                agent: AgentKind::Claude,
                task,
                prompt: Some(q.clone()),
            },
        ),
        entry(
            Scope::Sessions,
            format!("Search conversations for “{q}”"),
            "every conversation and every decision".into(),
            "Search",
            Act::Run(Command::koon(
                &std::iter::once("search")
                    .chain(q.split_whitespace())
                    .collect::<Vec<_>>(),
            )),
        ),
        entry(
            Scope::Tasks,
            format!("Create task “{q}”"),
            "local task · nothing else changes".into(),
            "Task",
            Act::CreateTask(q),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{build, tests::data};

    fn all() -> (Data, Vec<Entry>) {
        let d = data();
        let views = build(&d, &[], None);
        let e = entries(&d, &views);
        (d, e)
    }

    #[test]
    fn a_leading_symbol_is_the_scope() {
        assert_eq!(parse("#session"), (Some(Scope::Tasks), "session"));
        assert_eq!(parse("> resume"), (Some(Scope::Actions), "resume"));
        assert_eq!(parse("session"), (None, "session"));
        assert_eq!(parse("?why"), (Some(Scope::Ask), "why"));
    }

    #[test]
    fn tab_cycles_scopes_then_back_to_everything() {
        let mut s = None;
        let mut seen = Vec::new();
        for _ in 0..7 {
            s = Scope::next(s);
            seen.push(s);
        }
        assert_eq!(seen.first(), Some(&Some(Scope::Actions)));
        assert_eq!(seen.get(6), Some(&None));
    }

    #[test]
    fn a_scope_keeps_only_its_kind() {
        let (_, e) = all();
        assert!(
            search(&e, Some(Scope::Tasks), "")
                .iter()
                .all(|x| x.scope == Scope::Tasks)
        );
        assert!(
            search(&e, Some(Scope::Tasks), "")
                .iter()
                .all(|x| !x.title.contains("Update documentation"))
        );
    }

    #[test]
    fn natural_words_find_the_task_title_first() {
        let (_, e) = all();
        let found = search(&e, None, "recovery sessions");
        assert_eq!(
            found.first().map(|x| x.title.as_str()),
            Some("T-1 · Implement session recovery")
        );
    }

    #[test]
    fn words_match_at_word_starts_only() {
        let (_, e) = all();
        assert!(search(&e, None, "plement").is_empty());
    }

    #[test]
    fn ask_answers_from_memory() {
        let (_, e) = all();
        let a = answer(&e, "did we decide to persist sessions").map(|x| x.title.clone());
        assert_eq!(a.as_deref(), Some("Persist sessions locally first"));
        assert!(answer(&e, "kubernetes").is_none());
    }

    #[test]
    fn no_match_offers_an_agent_and_a_task() {
        let f = fallbacks("how do we round vat", Some(1));
        assert!(matches!(
            f[0].act,
            Act::NewSession {
                prompt: Some(_),
                task: Some(1),
                ..
            }
        ));
        assert!(
            matches!(&f[1].act, Act::Run(c) if c.args.first().map(String::as_str) == Some("search"))
        );
        assert_eq!(f[2].act, Act::CreateTask("how do we round vat".into()));
    }

    #[test]
    fn suggestions_lead_with_resume() {
        let (_, e) = all();
        assert_eq!(
            suggestions(&e).first().map(|x| x.title.as_str()),
            Some("Resume work")
        );
    }
}
