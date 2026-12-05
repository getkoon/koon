//! What each view shows, computed from the workspace data. Pure: no terminal, no I/O,
//! so every view is tested on built data.

use koon::app::Data;
use koon::store::{Attention, NoteKind, Reason, SessionState, TaskStatus};
use koon::time;

/// How the work is going, in one word: the header says it, the person reads it at a glance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    /// Nothing needs the person and nothing runs.
    Idle,
    /// Agents are at work; nothing needs the person.
    Working,
    /// Something needs the person.
    Waiting,
}

impl Mood {
    pub fn words(self) -> &'static str {
        match self {
            Self::Idle => "nothing needs you",
            Self::Working => "agents are working",
            Self::Waiting => "something needs you",
        }
    }
}

/// The state shown before a row, always with a word (never colour alone).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Working,
    Waiting,
    Done,
    Failed,
    Memory,
    Trace,
    Idle,
}

/// What a row leads to when the person acts on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The task to resume, on the Focus view.
    Resume,
    Task(i64),
    Session(i64),
    Note(i64),
    /// A commit, by its short hash.
    Commit(String),
    /// A link to open in the browser (a pull request).
    Url(String),
    /// A tracker to connect, filter, sync or disconnect (Settings).
    Tracker(koon::trackers::Provider),
    /// An agent's setup: permissions, capabilities, MCP servers (Settings).
    Agent(koon::agents::AgentKind),
    /// A project tool of Settings, by its place in `sheet::TOOLS`.
    Tool(usize),
    None,
}

/// Where a tracker stands, for Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tracker {
    pub provider: koon::trackers::Provider,
    pub connected: bool,
    /// The part of it this workspace looks at; `None` is everything assigned to you.
    pub filter: Option<String>,
    /// Jira's site and e-mail, once known.
    pub account: Option<String>,
    pub issues: usize,
    /// The last sync in words, or its error.
    pub synced: String,
    pub failed: bool,
}

/// What Settings shows, read from the context by the caller (not from `Data`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub trackers: Vec<Tracker>,
    /// A sync started from the interface is running.
    pub syncing: bool,
}

impl Default for Setup {
    /// Every tracker, none connected yet.
    fn default() -> Self {
        Self {
            trackers: koon::trackers::Provider::ALL
                .into_iter()
                .map(|provider| Tracker {
                    provider,
                    connected: false,
                    filter: None,
                    account: None,
                    issues: 0,
                    synced: "never synced".into(),
                    failed: false,
                })
                .collect(),
            syncing: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub mark: Mark,
    pub title: String,
    pub detail: String,
    pub right: String,
    pub target: Target,
}

/// The task to resume, with what the person needs to pick it up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resume {
    pub task_id: i64,
    pub key: String,
    pub title: String,
    pub branch: Option<String>,
    pub next: Option<String>,
    pub decisions: usize,
    /// The last result recorded for this task: label and whether it passed.
    pub proof: Option<(String, bool)>,
    /// The session to resume, when one can be resumed.
    pub session: Option<i64>,
    pub agent: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// What kind of thing needs the person, in words: Question, CI failed, Review…
    pub label: &'static str,
    pub title: String,
    pub detail: String,
    pub target: Target,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Views {
    pub mood: Mood,
    pub resume: Option<Resume>,
    pub hive: Vec<Row>,
    pub attention: Vec<Item>,
    /// Groups of memory: (title, rows).
    pub memory: Vec<(&'static str, Vec<Row>)>,
    pub trace: Vec<Row>,
    /// The agents of the hive, in the order of `hive`.
    pub agents: Vec<Agent>,
    /// What changed since the previous sitting (Morning Brief), newest first.
    pub away: Vec<Row>,
    pub setup: Setup,
}

/// A session is shown in the hive when it runs, needs the person, or ended in the last day.
const HIVE_WINDOW: i64 = 86_400;
const HIVE_MAX: usize = 8;
const MEMORY_MAX: usize = 6;
const TRACE_MAX: usize = 40;

/// `focus` is the task the person chose to look at; `None` means the current task.
pub fn build(data: &Data, attentions: &[Attention], focus: Option<i64>) -> Views {
    let attention = attention(data, attentions);
    let agents = agents(data, attentions);
    let hive: Vec<Row> = agents.iter().map(Agent::row).collect();
    let mood = if !attention.is_empty() {
        Mood::Waiting
    } else if hive.iter().any(|r| r.mark == Mark::Working) {
        Mood::Working
    } else {
        Mood::Idle
    };
    Views {
        mood,
        resume: resume(data, focus),
        hive,
        attention,
        memory: memory(data),
        trace: trace(data),
        agents,
        away: Vec::new(),
        setup: Setup::default(),
    }
}

/// Facts shown on Home from the Morning Brief; the rest is in `koon brief`.
const AWAY_MAX: usize = 6;

/// The Morning Brief as rows: each fact with its source and how long ago it happened.
pub fn away(items: &[koon::brief::Item], now: i64) -> Vec<Row> {
    items
        .iter()
        .map(|i| Row {
            mark: match i.source {
                "checks" if i.what.contains(" failed on ") => Mark::Failed,
                "checks" | "github" => Mark::Done,
                "memory" => Mark::Memory,
                _ => Mark::Trace,
            },
            title: i.what.clone(),
            detail: i.source.to_string(),
            right: time::ago(i.at, now),
            target: match (i.source, i.task) {
                (_, Some(task)) => Target::Task(task),
                ("git", None) => i
                    .open
                    .rsplit(' ')
                    .next()
                    .map_or(Target::None, |sha| Target::Commit(sha.to_string())),
                ("github", None) => Target::Url(i.open.clone()),
                _ => Target::None,
            },
        })
        .collect()
}

/// Rows shown on Home from each list: enough to act, few enough to read at once.
const FOCUS_MAX: usize = 4;

/// What a view lists: titled sections of one-line rows, in order. The keys and the
/// drawing both read it, so a row's position is the same for both.
pub fn sections(views: &Views, view: usize) -> Vec<(&'static str, Vec<Row>)> {
    let needs = || views.attention.iter().map(attention_row);
    let keep = |s: Vec<(&'static str, Vec<Row>)>| {
        s.into_iter().filter(|(_, rows)| !rows.is_empty()).collect()
    };
    match view {
        0 => keep(vec![
            ("Resume", views.resume.iter().map(resume_row).collect()),
            ("Needs you", needs().take(FOCUS_MAX).collect()),
            // Only what runs: a session that waits is already in Needs you.
            (
                "Agents at work",
                views
                    .hive
                    .iter()
                    .filter(|r| r.mark == Mark::Working)
                    .take(FOCUS_MAX)
                    .cloned()
                    .collect(),
            ),
            (
                "While you were away",
                views.away.iter().take(AWAY_MAX).cloned().collect(),
            ),
        ]),
        1 => keep(vec![("Sessions", views.hive.clone())]),
        2 => keep(vec![("Needs you", needs().collect())]),
        3 => keep(views.memory.clone()),
        _ => keep(vec![("Latest", views.trace.clone())]),
    }
}

fn resume_row(r: &Resume) -> Row {
    Row {
        mark: Mark::Working,
        title: r.title.clone(),
        detail: format!("{} · {}", r.key, r.branch.as_deref().unwrap_or("no branch")),
        right: r.agent.clone().unwrap_or_else(|| "new session".to_string()),
        target: Target::Resume,
    }
}

fn attention_row(item: &Item) -> Row {
    Row {
        mark: if matches!(item.label, "CI failed" | "Check failed") {
            Mark::Failed
        } else {
            Mark::Waiting
        },
        title: item.title.clone(),
        detail: item.detail.clone(),
        right: item.label.to_string(),
        target: item.target.clone(),
    }
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or("").trim().to_string()
}

/// The task the person was on: the last session's task, else the task in progress
/// touched last, else the next one to do.
pub fn current_task(data: &Data) -> Option<i64> {
    let from_session = data
        .sessions
        .iter()
        .filter(|s| !s.archived)
        .find_map(|s| s.task_id)
        .filter(|id| data.task(*id).is_some_and(|t| t.status != TaskStatus::Done));
    from_session.or_else(|| {
        let mut open: Vec<_> = data
            .tasks
            .iter()
            .filter(|t| t.status != TaskStatus::Done)
            .collect();
        open.sort_by_key(|t| (t.status != TaskStatus::InProgress, -t.updated_at));
        open.first().map(|t| t.id)
    })
}

fn resume(data: &Data, focus: Option<i64>) -> Option<Resume> {
    let id = focus.or_else(|| current_task(data))?;
    let task = data.task(id)?;
    let live = |kind: NoteKind| {
        data.notes_of(id)
            .filter(move |n| n.kind == kind && n.superseded_at.is_none())
    };
    let session = data
        .sessions_for(id)
        .find(|s| !s.archived && s.native_ref.is_some());
    Some(Resume {
        task_id: id,
        key: task.key(),
        title: task.title.clone(),
        branch: data.branch.clone(),
        next: live(NoteKind::Next).next().map(|n| first_line(&n.text)),
        decisions: live(NoteKind::Decision).count(),
        proof: data
            .evidence_of(id)
            .next()
            .map(|e| (e.label.clone(), e.passed)),
        session: session.map(|s| s.id),
        agent: session.map(|s| s.agent.clone()),
    })
}

/// One agent session, as the Agents view and Home show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub session_id: i64,
    pub key: String,
    pub mark: Mark,
    /// The state in one word: needs you, working, done, stopped, idle.
    pub state: &'static str,
    pub agent: String,
    pub title: String,
    /// The task it works on: key and title.
    pub task: Option<(String, String)>,
    pub ago: String,
    /// When it was last seen (unix seconds).
    pub seen: i64,
    /// What the agent said when it stopped to wait for the person.
    pub message: Option<String>,
}

impl Agent {
    fn row(&self) -> Row {
        let task = self
            .task
            .as_ref()
            .map(|(key, _)| format!(" · {key}"))
            .unwrap_or_default();
        Row {
            mark: self.mark,
            title: self.title.clone(),
            detail: format!("{}{task} · {}", self.agent, self.ago),
            right: self.state.to_string(),
            target: Target::Session(self.session_id),
        }
    }
}

/// The order of the hive: what needs you, then what works, then the rest.
fn rank(mark: Mark) -> u8 {
    match mark {
        Mark::Waiting => 0,
        Mark::Working => 1,
        Mark::Failed => 2,
        _ => 3,
    }
}

fn agents(data: &Data, attentions: &[Attention]) -> Vec<Agent> {
    let mut out: Vec<Agent> = data
        .sessions
        .iter()
        .filter(|s| !s.archived)
        .filter(|s| {
            s.state == SessionState::Running
                || attentions.iter().any(|a| a.session_id == s.id)
                || data.now - s.last_seen_at < HIVE_WINDOW
        })
        .take(HIVE_MAX)
        .map(|s| {
            let waiting = attentions.iter().find(|a| a.session_id == s.id);
            let (mark, state) = match (waiting.is_some(), s.state, s.exit_code) {
                (true, _, _) => (Mark::Waiting, "needs you"),
                (false, SessionState::Running, _) => (Mark::Working, "working"),
                (false, SessionState::Exited, Some(0)) => (Mark::Done, "done"),
                (false, SessionState::Exited, _) => (Mark::Failed, "stopped"),
                (false, SessionState::Unknown, _) => (Mark::Idle, "idle"),
            };
            Agent {
                session_id: s.id,
                key: s.key(),
                mark,
                state,
                agent: s.agent.clone(),
                title: s.title.clone(),
                task: s
                    .task_id
                    .and_then(|id| data.task(id))
                    .map(|t| (t.key(), t.title.clone())),
                ago: time::ago(s.last_seen_at, data.now),
                seen: s.last_seen_at,
                message: waiting.and_then(|a| a.message.clone()),
            }
        })
        .collect();
    out.sort_by_key(|a| rank(a.mark));
    out
}

fn attention(data: &Data, attentions: &[Attention]) -> Vec<Item> {
    let mut items = Vec::new();
    for a in attentions {
        let Some(s) = data.sessions.iter().find(|s| s.id == a.session_id) else {
            continue;
        };
        let label = match a.reason {
            Reason::Question => "Question",
            Reason::Permission => "Permission",
            Reason::Idle => "Your turn",
        };
        items.push(Item {
            label,
            title: s.title.clone(),
            detail: a.message.as_deref().map_or_else(
                || format!("{} waits for you · {}", s.agent, time::ago(a.at, data.now)),
                first_line,
            ),
            target: Target::Session(s.id),
        });
    }
    for task in data.tasks.iter().filter(|t| t.status != TaskStatus::Done) {
        for failing in data.ci_failures(task.id) {
            items.push(Item {
                label: "CI failed",
                title: format!("{} · {}", task.key(), task.title),
                detail: failing.name.clone(),
                target: Target::Task(task.id),
            });
        }
        for (number, thread) in data.threads_of(task.id) {
            items.push(Item {
                label: "Review",
                title: format!("#{number} · {}", thread.path),
                detail: format!("{}: {}", thread.author, first_line(&thread.body)),
                target: Target::Task(task.id),
            });
        }
        if let Some(e) = data.evidence_of(task.id).next().filter(|e| !e.passed) {
            items.push(Item {
                label: "Check failed",
                title: format!("{} · {}", task.key(), task.title),
                detail: e.label.clone(),
                target: Target::Task(task.id),
            });
        }
    }
    // What an agent proposed: worth reading, not yet the person's (confirm or forget it).
    for note in data
        .notes
        .iter()
        .chain(&data.branch_notes)
        .chain(&data.project_notes)
        .filter(|n| koon::brain::status(n, data.now) == koon::brain::Status::Proposed)
    {
        items.push(Item {
            label: "To confirm",
            title: first_line(&note.text),
            detail: format!(
                "{} proposed by {}",
                kind_word(note.kind),
                note.actor.as_deref().unwrap_or("an agent")
            ),
            target: Target::Note(note.id),
        });
    }
    for stale in &data.stale_notes {
        if let Some(note) = data.notes.iter().find(|n| n.id == stale.note) {
            items.push(Item {
                label: "May be stale",
                title: first_line(&note.text),
                detail: format!("{} changed since it was written", stale.file),
                target: Target::Note(note.id),
            });
        }
    }
    items
}

pub fn kind_word(kind: NoteKind) -> &'static str {
    match kind {
        NoteKind::Decision => "decision",
        NoteKind::DeadEnd => "dead end",
        NoteKind::Finding => "finding",
        NoteKind::Next => "next step",
        NoteKind::Note => "note",
    }
}

fn memory(data: &Data) -> Vec<(&'static str, Vec<Row>)> {
    let row = |n: &koon::store::Note| Row {
        mark: Mark::Memory,
        title: first_line(&n.text),
        detail: format!(
            "{}{} · {}",
            kind_word(n.kind),
            n.task_id
                .and_then(|id| data.task(id))
                .map(|t| format!(" · {}", t.key()))
                .unwrap_or_default(),
            time::date(n.at)
        ),
        right: String::new(),
        target: Target::Note(n.id),
    };
    let of_kind = |kind: NoteKind| -> Vec<Row> {
        data.notes
            .iter()
            .filter(|n| n.kind == kind && n.superseded_at.is_none())
            .take(MEMORY_MAX)
            .map(row)
            .collect()
    };
    let project: Vec<Row> = data
        .project_notes
        .iter()
        .filter(|n| n.superseded_at.is_none())
        .take(MEMORY_MAX)
        .map(row)
        .collect();
    [
        ("Project", project),
        ("Decisions", of_kind(NoteKind::Decision)),
        ("Dead ends", of_kind(NoteKind::DeadEnd)),
        ("Findings", of_kind(NoteKind::Finding)),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .collect()
}

fn trace(data: &Data) -> Vec<Row> {
    let mut rows: Vec<(i64, Row)> = Vec::new();
    for n in &data.notes {
        rows.push((
            n.at,
            Row {
                mark: Mark::Trace,
                title: format!("{}: {}", capitalise(kind_word(n.kind)), first_line(&n.text)),
                detail: n.actor.clone().unwrap_or_else(|| "you".to_string()),
                right: time::ago(n.at, data.now),
                target: Target::Note(n.id),
            },
        ));
    }
    for e in &data.evidence {
        rows.push((
            e.at,
            Row {
                mark: if e.passed { Mark::Done } else { Mark::Failed },
                title: format!(
                    "{} {}",
                    if e.passed { "Passed:" } else { "Failed:" },
                    e.label
                ),
                detail: e
                    .counts
                    .map_or_else(String::new, |(p, r)| format!("{p}/{r}")),
                right: time::ago(e.at, data.now),
                target: e.task_id.map_or(Target::None, Target::Task),
            },
        ));
    }
    for s in &data.sessions {
        rows.push((
            s.created_at,
            Row {
                mark: Mark::Trace,
                title: format!("Session started: {}", s.title),
                detail: s.agent.clone(),
                right: time::ago(s.created_at, data.now),
                target: Target::Session(s.id),
            },
        ));
    }
    for t in &data.tasks {
        if let Some(done) = t.done_at {
            rows.push((
                done,
                Row {
                    mark: Mark::Done,
                    title: format!("Done: {}", t.title),
                    detail: t.key(),
                    right: time::ago(done, data.now),
                    target: Target::Task(t.id),
                },
            ));
        }
    }
    rows.sort_by_key(|(at, _)| -at);
    rows.into_iter().take(TRACE_MAX).map(|(_, r)| r).collect()
}

fn capitalise(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().collect::<String>() + chars.as_str()
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use koon::store::{Evidence, Note, NoteSource, Session, Task};

    pub fn task(id: i64, title: &str, status: TaskStatus, updated_at: i64) -> Task {
        Task {
            id,
            title: title.into(),
            description: None,
            status,
            source: "local".into(),
            created_at: 0,
            updated_at,
            done_at: (status == TaskStatus::Done).then_some(updated_at),
        }
    }

    pub fn session(id: i64, task_id: Option<i64>, state: SessionState, seen: i64) -> Session {
        Session {
            id,
            task_id,
            agent: "claude".into(),
            title: format!("session {id}"),
            created_at: seen - 60,
            last_seen_at: seen,
            pid: None,
            exit_code: (state == SessionState::Exited).then_some(0),
            state,
            native_ref: Some(format!("native-{id}")),
            archived: false,
        }
    }

    pub fn note(id: i64, task_id: Option<i64>, kind: NoteKind, text: &str, at: i64) -> Note {
        Note {
            id,
            task_id,
            branch: None,
            session_id: None,
            kind,
            source: NoteSource::Declared,
            text: text.into(),
            actor: None,
            at,
            supersedes: None,
            superseded_at: None,
            recalled_at: None,
            in_card: false,
            origin: None,
        }
    }

    pub fn data() -> Data {
        Data {
            name: "atlas".into(),
            branch: Some("feature/session-recovery".into()),
            now: 100_000,
            tasks: vec![
                task(
                    1,
                    "Implement session recovery",
                    TaskStatus::InProgress,
                    90_000,
                ),
                task(2, "Fix memory indexing", TaskStatus::Todo, 80_000),
                task(3, "Update documentation", TaskStatus::Done, 95_000),
            ],
            sessions: vec![session(7, Some(1), SessionState::Exited, 99_000)],
            notes: vec![
                note(
                    10,
                    Some(1),
                    NoteKind::Next,
                    "Test recovery after an unexpected shutdown",
                    98_000,
                ),
                note(
                    11,
                    Some(1),
                    NoteKind::Decision,
                    "Persist sessions locally first",
                    97_000,
                ),
                note(
                    12,
                    Some(1),
                    NoteKind::DeadEnd,
                    "Streaming through serde_json was slower",
                    96_000,
                ),
            ],
            ..Data::default()
        }
    }

    pub fn evidence(id: i64, task_id: i64, passed: bool, at: i64) -> Evidence {
        Evidence {
            id,
            task_id: Some(task_id),
            branch: None,
            label: "cargo test".into(),
            passed,
            commit_sha: None,
            fingerprint: None,
            at,
            source: NoteSource::Verified,
            duration_ms: None,
            counts: Some((18, 18)),
            output: None,
            exit_code: None,
        }
    }

    #[test]
    fn resume_shows_the_task_its_next_step_and_its_decisions() {
        let views = build(&data(), &[], None);
        let r = views.resume.as_ref();
        assert_eq!(r.map(|r| r.key.as_str()), Some("T-1"));
        assert_eq!(
            r.and_then(|r| r.next.as_deref()),
            Some("Test recovery after an unexpected shutdown")
        );
        assert_eq!(r.map(|r| r.decisions), Some(1));
        assert_eq!(r.and_then(|r| r.session), Some(7));
    }

    #[test]
    fn nothing_needs_you_when_nothing_waits() {
        let views = build(&data(), &[], None);
        assert!(views.attention.is_empty());
        assert_eq!(views.mood, Mood::Idle);
    }

    #[test]
    fn a_waiting_session_and_a_failed_check_need_you() {
        let mut d = data();
        d.evidence = vec![evidence(1, 1, false, 99_500)];
        let waiting = Attention {
            session_id: 7,
            reason: Reason::Question,
            message: Some("Retry or discard?".into()),
            at: 99_900,
        };
        let views = build(&d, &[waiting], None);
        assert_eq!(views.mood, Mood::Waiting);
        let labels: Vec<_> = views.attention.iter().map(|i| i.label).collect();
        assert_eq!(labels, ["Question", "Check failed"]);
        assert_eq!(views.attention[0].detail, "Retry or discard?");
    }

    #[test]
    fn a_running_session_makes_the_hive_work() {
        let mut d = data();
        d.sessions
            .push(session(8, Some(2), SessionState::Running, 99_990));
        let views = build(&d, &[], None);
        assert_eq!(views.mood, Mood::Working);
        assert!(
            views
                .hive
                .iter()
                .any(|r| r.mark == Mark::Working && r.right == "working")
        );
    }

    #[test]
    fn memory_groups_live_notes_and_hides_replaced_ones() {
        let mut d = data();
        d.notes[1].superseded_at = Some(99_000);
        let views = build(&d, &[], None);
        let groups: Vec<_> = views.memory.iter().map(|(g, _)| *g).collect();
        assert_eq!(groups, ["Dead ends"]);
    }

    #[test]
    fn focus_leads_with_the_task_to_resume_then_what_needs_you() {
        let d = data();
        let views = build(&d, &[], None);
        let s = sections(&views, 0);
        assert_eq!(s.first().map(|(t, _)| *t), Some("Resume"));
        assert_eq!(
            s.first().and_then(|(_, r)| r.first()).map(|r| &r.target),
            Some(&Target::Resume)
        );
        assert!(
            s.iter().all(|(_, rows)| !rows.is_empty()),
            "no empty section"
        );
    }

    #[test]
    fn home_keeps_waiting_sessions_out_of_the_hive_and_lists_the_brief() {
        let mut d = data();
        d.sessions
            .push(session(9, None, SessionState::Running, d.now));
        let waiting = Attention {
            session_id: 7,
            reason: Reason::Question,
            message: Some("Retry or discard?".into()),
            at: d.now,
        };
        let brief = [koon::brief::Item {
            at: d.now - 60,
            what: "tests failed on T-1".into(),
            source: "checks",
            open: "koon task show T-1".into(),
            task: Some(1),
        }];
        let views = Views {
            away: away(&brief, d.now),
            ..build(&d, &[waiting], None)
        };
        let s = sections(&views, 0);
        let hive = s.iter().find(|(t, _)| *t == "Agents at work");
        assert!(
            hive.is_some_and(|(_, rows)| rows.iter().all(|r| r.mark == Mark::Working)),
            "only running sessions in the hive on Home"
        );
        let away_rows = s.iter().find(|(t, _)| *t == "While you were away");
        assert_eq!(
            away_rows
                .and_then(|(_, r)| r.first())
                .map(|r| (r.mark, &r.target)),
            Some((Mark::Failed, &Target::Task(1)))
        );
    }

    #[test]
    fn trace_is_newest_first() {
        let views = build(&data(), &[], None);
        assert!(
            views
                .trace
                .first()
                .is_some_and(|r| r.title.starts_with("Session started"))
        );
        assert!(
            views
                .trace
                .iter()
                .any(|r| r.title == "Done: Update documentation")
        );
    }

    #[test]
    fn without_sessions_the_task_in_progress_is_current() {
        let mut d = data();
        d.sessions.clear();
        assert_eq!(current_task(&d), Some(1));
    }
}
