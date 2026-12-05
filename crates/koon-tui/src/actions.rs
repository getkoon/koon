//! What can be done on the selected record: the first action is what Enter does; → shows
//! them all beside the record, each with a letter. Plan steps come first on a task, so
//! the same arrows tick them.

use koon::agents::AgentKind;
use koon::app::Data;
use koon::store::{NoteKind, TaskStatus};
use koon::trackers::Provider;

use crate::bar::{Act, Command};
use crate::model::{Target, Views};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub label: String,
    /// The letter that runs it from the actions; a space when it has none.
    pub key: char,
    pub act: Act,
}

fn action(label: impl Into<String>, key: char, act: Act) -> Action {
    Action {
        label: label.into(),
        key,
        act,
    }
}

fn agent_key(agent: AgentKind) -> char {
    match agent {
        AgentKind::Claude => 'c',
        AgentKind::Codex => 'x',
        _ => 'p',
    }
}

fn agents(data: &Data) -> impl Iterator<Item = AgentKind> + '_ {
    data.installed_agents().filter(|a| *a != AgentKind::Cursor)
}

fn statuses(data: &Data, task: i64) -> Vec<Action> {
    let current = data.task(task).map(|t| t.status);
    [
        ("Mark as in progress", 'i', TaskStatus::InProgress),
        ("Mark as todo", 't', TaskStatus::Todo),
        ("Mark as done", 'd', TaskStatus::Done),
    ]
    .into_iter()
    .filter(|(_, _, s)| Some(*s) != current)
    .map(|(label, key, s)| action(label, key, Act::SetStatus(task, s)))
    .collect()
}

fn task_actions(data: &Data, task: i64) -> Vec<Action> {
    let key = format!("T-{task}");
    let mut out = Vec::new();
    if let Some(s) = data
        .sessions_for(task)
        .filter(|s| !s.archived)
        .max_by_key(|s| s.last_seen_at)
    {
        out.push(action(
            format!("Resume {} ({})", s.key(), s.agent),
            'r',
            Act::Resume(s.id),
        ));
    }
    for agent in agents(data) {
        out.push(action(
            format!("Start {} on it", agent.name()),
            agent_key(agent),
            Act::NewSession {
                agent,
                task: Some(task),
                prompt: None,
            },
        ));
    }
    for step in data.plans.get(&task).into_iter().flatten() {
        let mark = if step.done { "☑" } else { "☐" };
        out.push(action(
            format!("{mark} {}", step.text),
            ' ',
            Act::ToggleStep(step.id),
        ));
    }
    out.push(action(
        "Note a decision, a dead end, a finding…",
        'n',
        Act::Note {
            task: Some(task),
            kind: NoteKind::Decision,
        },
    ));
    out.push(action(
        "Verify: run the checks",
        'v',
        Act::Run(Command::koon(&["verify", "--task", &key])),
    ));
    out.push(action("Open on Home", 'o', Act::FocusTask(task)));
    out.extend(statuses(data, task));
    out.push(action(
        "Show plan, blockers and timeline",
        'w',
        Act::Run(Command::koon(&["task", "show", &key])),
    ));
    out.push(action(
        "Replay its steps",
        'y',
        Act::Run(Command::koon(&["replay", &key])),
    ));
    out.push(action(
        "Acceptance criteria",
        'a',
        Act::Run(Command::koon(&["criteria", &key])),
    ));
    out.push(action(
        "Export its context (passport)",
        'e',
        Act::Run(Command::koon(&["passport", "export", &key])),
    ));
    if let Some(t) = data.task(task) {
        out.push(action(
            "Copy its key and title",
            'k',
            Act::Copy(format!("{} {}", t.key(), t.title)),
        ));
    }
    out
}

fn session_actions(data: &Data, id: i64) -> Vec<Action> {
    let session = data.sessions.iter().find(|s| s.id == id);
    let mut out = vec![action("Resume session", 'r', Act::Resume(id))];
    if let Some(native) = session.and_then(|s| s.native_ref.clone()) {
        for agent in agents(data).filter(|a| Some(a.id()) != session.map(|s| s.agent.as_str())) {
            out.push(action(
                format!("Hand over to {}", agent.name()),
                agent_key(agent),
                Act::Run(Command::koon(&[
                    "session",
                    "handoff",
                    &native,
                    "--to",
                    agent.id(),
                ])),
            ));
        }
        if session.is_some_and(|s| s.agent == AgentKind::Claude.id()) {
            out.push(action(
                "Fork: try another way from here",
                'f',
                Act::Run(Command::koon(&["fork", &native])),
            ));
        }
    }
    out.push(action("Attach to a task…", 't', Act::Attach(id)));
    if let Some(task) = session.and_then(|s| s.task_id) {
        out.push(action("Open its task on Home", 'o', Act::FocusTask(task)));
    }
    out.push(action(
        "Note on its task",
        'n',
        Act::Note {
            task: session.and_then(|s| s.task_id),
            kind: NoteKind::Decision,
        },
    ));
    out.push(action("Archive session", 'e', Act::Archive(id)));
    if let Some(s) = session {
        out.push(action(
            "Copy the command that resumes it",
            'k',
            Act::Copy(format!("koon session resume {}", s.key())),
        ));
    }
    out
}

fn note_actions(data: &Data, id: i64) -> Vec<Action> {
    let note = data
        .notes
        .iter()
        .chain(&data.branch_notes)
        .chain(&data.project_notes)
        .find(|n| n.id == id);
    let mut out = vec![action("Confirm: it is true", 'y', Act::Confirm(id))];
    if let Some(task) = note.and_then(|n| n.task_id) {
        out.push(action("Open its task on Home", 'o', Act::FocusTask(task)));
    }
    out.push(action(
        "Note a newer one",
        'n',
        Act::Note {
            task: note.and_then(|n| n.task_id),
            kind: note.map_or(NoteKind::Decision, |n| n.kind),
        },
    ));
    if let Some(n) = note {
        out.push(action("Copy its text", 'k', Act::Copy(n.text.clone())));
    }
    out.push(action("Forget it for good", 'x', Act::Forget(id)));
    out
}

/// Actions on a commit of the activity, from its short hash.
pub fn commit_actions(sha: &str) -> Vec<Action> {
    vec![
        action(
            "Show the commit",
            'o',
            Act::Run(Command::program("git", &["show", "--stat", "--patch", sha])),
        ),
        action("Copy its hash", 'k', Act::Copy(sha.to_string())),
    ]
}

pub fn url_actions(url: &str) -> Vec<Action> {
    vec![
        action("Open in the browser", 'o', Act::Open(url.to_string())),
        action("Copy the link", 'k', Act::Copy(url.to_string())),
    ]
}

pub fn tracker_actions(views: &Views, provider: Provider) -> Vec<Action> {
    let connected = views
        .setup
        .trackers
        .iter()
        .any(|t| t.provider == provider && t.connected);
    let name = provider.name();
    let mut out = Vec::new();
    if connected {
        out.push(action("Sync now", 's', Act::Sync));
        out.push(action(
            match provider {
                Provider::Linear => "Choose the team this project looks at",
                Provider::Jira => "Choose the Jira project this project looks at",
            },
            'f',
            Act::Filter(provider),
        ));
        out.push(action(
            format!("Replace the {name} key"),
            'c',
            Act::Connect(provider),
        ));
        out.push(action(
            format!("Disconnect {name}"),
            'x',
            Act::Disconnect(provider),
        ));
    } else {
        out.push(action(
            format!("Connect {name}: opens the key page, then paste the key"),
            'c',
            Act::Connect(provider),
        ));
    }
    out.push(action(
        "Open the key page",
        'o',
        Act::Open(koon::connect::key_page(provider).to_string()),
    ));
    out
}

fn agent_actions(agent: AgentKind) -> Vec<Action> {
    vec![
        action(
            format!("Start {} here", agent.name()),
            'r',
            Act::NewSession {
                agent,
                task: None,
                prompt: None,
            },
        ),
        action(
            "What it may do here (permissions)",
            'p',
            Act::Run(Command::koon(&["permissions"])),
        ),
        action(
            "Skills, commands, instructions it reads",
            'k',
            Act::Run(Command::koon(&["capabilities"])),
        ),
        action(
            "Its MCP servers and what is wrong",
            'm',
            Act::Run(Command::koon(&["mcp-servers"])),
        ),
    ]
}

fn tool_actions(index: usize) -> Vec<Action> {
    crate::sheet::TOOLS
        .get(index)
        .map(|(title, _, args)| {
            vec![action(
                format!("Run {title}"),
                'r',
                Act::Run(Command::koon(args)),
            )]
        })
        .unwrap_or_default()
}

pub fn for_target(data: &Data, views: &Views, target: &Target) -> Vec<Action> {
    match target {
        Target::Resume => views
            .resume
            .as_ref()
            .map(|r| task_actions(data, r.task_id))
            .unwrap_or_default(),
        Target::Task(id) => task_actions(data, *id),
        Target::Session(id) => session_actions(data, *id),
        Target::Note(id) => note_actions(data, *id),
        Target::Commit(sha) => commit_actions(sha),
        Target::Url(url) => url_actions(url),
        Target::Tracker(p) => tracker_actions(views, *p),
        Target::Agent(a) => agent_actions(*a),
        Target::Tool(i) => tool_actions(*i),
        Target::None => Vec::new(),
    }
}

/// The tasks a session can be attached to, the current one first, then none.
pub fn attach_choices(data: &Data, session: i64) -> Vec<Action> {
    let mut out: Vec<Action> = data
        .tasks
        .iter()
        .filter(|t| t.status != TaskStatus::Done)
        .map(|t| {
            action(
                format!("{} · {}", t.key(), t.title),
                ' ',
                Act::AttachTo {
                    session,
                    task: Some(t.id),
                },
            )
        })
        .collect();
    out.push(action(
        "No task (detach)",
        ' ',
        Act::AttachTo {
            session,
            task: None,
        },
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{build, tests::data};

    #[test]
    fn a_task_offers_to_resume_then_its_statuses_but_not_the_current_one() {
        let d = data();
        let v = build(&d, &[], None);
        let acts = for_target(&d, &v, &Target::Task(1));
        assert_eq!(acts.first().map(|a| a.key), Some('r'));
        let current = d.task(1).map(|t| t.status);
        assert!(
            acts.iter()
                .all(|a| !matches!(a.act, Act::SetStatus(_, s) if Some(s) == current))
        );
        assert!(acts.iter().any(|a| a.key == 'o'));
        assert!(acts.iter().any(|a| matches!(a.act, Act::Note { .. })));
    }

    #[test]
    fn letters_are_unique_within_a_record() {
        let d = data();
        let v = build(&d, &[], None);
        for target in [Target::Task(1), Target::Session(7), Target::Note(1)] {
            let keys: Vec<char> = for_target(&d, &v, &target)
                .iter()
                .map(|a| a.key)
                .filter(|k| *k != ' ')
                .collect();
            let mut unique = keys.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(keys.len(), unique.len(), "{target:?}: {keys:?}");
        }
    }

    #[test]
    fn a_session_can_be_resumed_attached_and_archived() {
        let d = data();
        let v = build(&d, &[], None);
        let keys: Vec<char> = for_target(&d, &v, &Target::Session(7))
            .iter()
            .map(|a| a.key)
            .collect();
        assert!(keys.contains(&'r') && keys.contains(&'t') && keys.contains(&'e'));
    }

    #[test]
    fn a_session_attaches_to_an_open_task_or_to_none() {
        let d = data();
        let choices = attach_choices(&d, 7);
        assert!(matches!(
            choices.last().map(|a| &a.act),
            Some(Act::AttachTo { task: None, .. })
        ));
    }
}
