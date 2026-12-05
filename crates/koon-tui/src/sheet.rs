//! The tables behind the views: Inbox, Tasks, Agents, Memory and Activity. Each is a
//! sheet of records with columns, ways to group and to sort, and a filter, like a
//! base in a spreadsheet. Pure: built from the data, arranged and tested without a
//! terminal.

use koon::app::Data;
use koon::store::{NoteKind, TaskStatus};
use koon::time;

use crate::model::{Agent, Mark, Target, Views, kind_word};

/// The colour role of a cell; the drawing maps it to the theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Secondary,
    Muted,
    Accent,
    Warning,
    Success,
    Error,
    Info,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub tone: Tone,
}

fn cell(text: impl Into<String>, tone: Tone) -> Cell {
    Cell {
        text: text.into(),
        tone,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: &'static str,
    /// Columns wide; 0 shares what is left with the other flexible columns.
    pub width: u16,
    pub right: bool,
}

const fn col(name: &'static str, width: u16) -> Column {
    Column {
        name,
        width,
        right: false,
    }
}

const fn right(name: &'static str, width: u16) -> Column {
    Column {
        name,
        width,
        right: true,
    }
}

/// A value to order by. Times are stored negated, so the newest comes first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Num(i64),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub cells: Vec<Cell>,
    /// One group per way of grouping of the sheet: the order key and the label.
    pub groups: Vec<(Key, String)>,
    /// One key per way of sorting of the sheet.
    pub keys: Vec<Key>,
    pub title: String,
    /// The properties shown in the detail panel.
    pub fields: Vec<(&'static str, Cell)>,
    pub target: Target,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub name: &'static str,
    pub columns: Vec<Column>,
    /// The ways to group; one more, "None", follows them.
    pub groupings: Vec<&'static str>,
    pub sortings: Vec<&'static str>,
    pub records: Vec<Record>,
    pub empty: &'static str,
}

/// A line of an arranged sheet: a group's header, or a record by its index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Group { label: String, count: usize },
    Record(usize),
}

impl Sheet {
    pub fn grouping(&self, group: usize) -> &'static str {
        self.groupings.get(group).copied().unwrap_or("None")
    }

    pub fn sorting(&self, sort: usize) -> &'static str {
        self.sortings.get(sort).copied().unwrap_or("None")
    }

    /// The records kept by the filter, sorted, then grouped. Every word of the filter
    /// must appear in the record's cells, case ignored.
    pub fn arrange(&self, group: usize, sort: usize, filter: &str) -> Vec<Line> {
        let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
        let mut kept: Vec<usize> = (0..self.records.len())
            .filter(|i| {
                let text = self.records[*i]
                    .cells
                    .iter()
                    .map(|c| c.text.to_lowercase())
                    .collect::<Vec<_>>()
                    .join(" ");
                words.iter().all(|w| text.contains(w.as_str()))
            })
            .collect();
        kept.sort_by(|a, b| {
            let (ra, rb) = (&self.records[*a], &self.records[*b]);
            ra.keys.get(sort).cmp(&rb.keys.get(sort))
        });
        if group >= self.groupings.len() {
            return kept.into_iter().map(Line::Record).collect();
        }
        let mut groups: Vec<(&(Key, String), Vec<usize>)> = Vec::new();
        for i in kept {
            let Some(g) = self.records[i].groups.get(group) else {
                continue;
            };
            match groups.iter_mut().find(|(k, _)| *k == g) {
                Some((_, members)) => members.push(i),
                None => groups.push((g, vec![i])),
            }
        }
        groups.sort_by(|a, b| a.0.cmp(b.0));
        groups
            .into_iter()
            .flat_map(|((_, label), members)| {
                std::iter::once(Line::Group {
                    label: label.clone(),
                    count: members.len(),
                })
                .chain(members.into_iter().map(Line::Record))
            })
            .collect()
    }
}

/// The records of arranged lines, in the order they are shown: what the cursor walks.
pub fn shown(lines: &[Line]) -> Vec<usize> {
    lines
        .iter()
        .filter_map(|l| match l {
            Line::Record(i) => Some(*i),
            Line::Group { .. } => None,
        })
        .collect()
}

/// The sheet of a view; `None` for Home, which is not a table.
pub fn of_view(view: usize, data: &Data, views: &Views) -> Option<Sheet> {
    match view {
        1 => Some(inbox(views)),
        2 => Some(tasks(data)),
        3 => Some(agents(&views.agents)),
        4 => Some(memory(data)),
        5 => Some(activity(data)),
        6 => Some(settings(data, views)),
        _ => None,
    }
}

fn status_cell(status: TaskStatus) -> (Cell, Key) {
    match status {
        TaskStatus::InProgress => (cell("◐ In progress", Tone::Accent), Key::Num(0)),
        TaskStatus::Todo => (cell("○ Todo", Tone::Secondary), Key::Num(1)),
        TaskStatus::Done => (cell("● Done", Tone::Success), Key::Num(2)),
    }
}

fn task_key(data: &Data, id: Option<i64>) -> String {
    id.and_then(|id| data.task(id))
        .map_or_else(|| "—".to_string(), |t| t.key())
}

fn inbox(views: &Views) -> Sheet {
    let records = views
        .attention
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let failed = matches!(item.label, "CI failed" | "Check failed");
            let tone = if failed { Tone::Error } else { Tone::Warning };
            let mark = if failed { "×" } else { "!" };
            Record {
                cells: vec![
                    cell(format!("{mark} {}", item.label), tone),
                    cell(item.title.clone(), Tone::Primary),
                    cell(item.detail.clone(), Tone::Muted),
                ],
                groups: vec![(Key::Text(item.label.to_string()), item.label.to_string())],
                keys: vec![
                    Key::Num(i64::try_from(i).unwrap_or(i64::MAX)),
                    Key::Text(item.label.to_string()),
                ],
                title: item.title.clone(),
                fields: vec![
                    ("Kind", cell(item.label, tone)),
                    ("About", cell(item.detail.clone(), Tone::Secondary)),
                ],
                target: item.target.clone(),
            }
        })
        .collect();
    Sheet {
        name: "Inbox",
        columns: vec![col("KIND", 16), col("WHAT", 0), col("DETAIL", 0)],
        groupings: vec!["Kind"],
        sortings: vec!["Urgency", "Kind"],
        records,
        empty: "Inbox zero. Nothing needs you; koon stays quiet until something does.",
    }
}

fn tasks(data: &Data) -> Sheet {
    let records = data
        .tasks
        .iter()
        .map(|t| {
            let (status, rank) = status_cell(t.status);
            let last = data.sessions_for(t.id).max_by_key(|s| s.last_seen_at);
            let agent = last.map_or_else(|| "—".to_string(), |s| s.agent.clone());
            let sessions = data.sessions_for(t.id).count();
            let proof = data.evidence_of(t.id).max_by_key(|e| e.at).map_or_else(
                || cell("—", Tone::Muted),
                |e| {
                    if e.passed {
                        cell("✓ passed", Tone::Success)
                    } else {
                        cell("× failed", Tone::Error)
                    }
                },
            );
            let decisions = data
                .notes_of(t.id)
                .filter(|n| n.kind == NoteKind::Decision && n.superseded_at.is_none())
                .count();
            let updated = time::ago(t.updated_at, data.now);
            let description = t
                .description
                .as_deref()
                .and_then(|d| d.lines().next())
                .unwrap_or("No description.")
                .to_string();
            Record {
                cells: vec![
                    cell(t.key(), Tone::Muted),
                    cell(t.title.clone(), Tone::Primary),
                    status.clone(),
                    cell(agent.clone(), Tone::Secondary),
                    proof.clone(),
                    cell(decisions.to_string(), Tone::Secondary),
                    cell(updated.clone(), Tone::Muted),
                ],
                groups: vec![
                    (rank, status.text.clone()),
                    (Key::Text(agent.clone()), agent.clone()),
                ],
                keys: vec![
                    Key::Num(-t.updated_at),
                    Key::Num(t.id),
                    Key::Text(t.title.to_lowercase()),
                ],
                title: t.title.clone(),
                fields: vec![
                    ("ID", cell(t.key(), Tone::Primary)),
                    ("Status", status),
                    ("Agent", cell(agent, Tone::Primary)),
                    ("Sessions", cell(sessions.to_string(), Tone::Primary)),
                    ("Proof", proof),
                    ("Decisions", cell(decisions.to_string(), Tone::Primary)),
                    ("Source", cell(t.source.clone(), Tone::Secondary)),
                    ("Created", cell(time::date(t.created_at), Tone::Secondary)),
                    ("Updated", cell(updated, Tone::Secondary)),
                    ("About", cell(description, Tone::Secondary)),
                ],
                target: crate::model::Target::Task(t.id),
            }
        })
        .collect();
    Sheet {
        name: "Tasks",
        columns: vec![
            col("ID", 6),
            col("TITLE", 0),
            col("STATUS", 14),
            col("AGENT", 9),
            col("PROOF", 9),
            right("DEC", 4),
            right("UPDATED", 9),
        ],
        groupings: vec!["Status", "Agent"],
        sortings: vec!["Updated", "ID", "Title"],
        records,
        empty: "No task yet. Press ctrl-k and type what you want to get done.",
    }
}

fn mark_cell(m: Mark, word: &str) -> Cell {
    let (glyph, tone) = match m {
        Mark::Waiting => ("!", Tone::Warning),
        Mark::Working => ("●", Tone::Accent),
        Mark::Done => ("✓", Tone::Success),
        Mark::Failed => ("×", Tone::Error),
        Mark::Memory => ("◇", Tone::Info),
        Mark::Trace => ("·", Tone::Muted),
        Mark::Idle => ("○", Tone::Muted),
    };
    cell(format!("{glyph} {word}"), tone)
}

fn agents(agents: &[Agent]) -> Sheet {
    let records = agents
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let state = mark_cell(a.mark, a.state);
            let task = a
                .task
                .as_ref()
                .map_or_else(|| "—".to_string(), |(key, title)| format!("{key} {title}"));
            let rank = match a.mark {
                Mark::Waiting => 0,
                Mark::Working => 1,
                Mark::Failed => 2,
                _ => 3,
            };
            let mut fields = vec![
                ("Session", cell(a.key.clone(), Tone::Primary)),
                ("Agent", cell(a.agent.clone(), Tone::Primary)),
                ("State", state.clone()),
                ("Task", cell(task.clone(), Tone::Primary)),
                ("Last seen", cell(a.ago.clone(), Tone::Secondary)),
            ];
            if let Some(m) = &a.message {
                fields.push(("Said", cell(format!("“{m}”"), Tone::Warning)));
            }
            Record {
                cells: vec![
                    cell(a.key.clone(), Tone::Muted),
                    cell(a.agent.clone(), Tone::Secondary),
                    state.clone(),
                    cell(a.title.clone(), Tone::Primary),
                    cell(task.clone(), Tone::Secondary),
                    cell(a.ago.clone(), Tone::Muted),
                ],
                groups: vec![
                    (Key::Num(rank), state.text.clone()),
                    (Key::Text(a.agent.clone()), a.agent.clone()),
                    (Key::Text(task.clone()), task),
                ],
                keys: vec![
                    Key::Num(i64::try_from(i).unwrap_or(i64::MAX)),
                    Key::Num(-a.seen),
                    Key::Num(a.session_id),
                ],
                title: a.title.clone(),
                fields,
                target: Target::Session(a.session_id),
            }
        })
        .collect();
    Sheet {
        name: "Agents",
        columns: vec![
            col("ID", 6),
            col("AGENT", 9),
            col("STATE", 13),
            col("SESSION", 0),
            col("TASK", 0),
            right("SEEN", 10),
        ],
        groupings: vec!["State", "Agent", "Task"],
        sortings: vec!["Urgency", "Last seen", "ID"],
        records,
        empty: "No agent in the last day. Press ctrl-k, then > start.",
    }
}

fn kind_tone(kind: NoteKind) -> (Tone, i64) {
    match kind {
        NoteKind::Decision => (Tone::Accent, 0),
        NoteKind::DeadEnd => (Tone::Error, 1),
        NoteKind::Finding => (Tone::Info, 2),
        NoteKind::Next => (Tone::Success, 3),
        NoteKind::Note => (Tone::Secondary, 4),
    }
}

fn memory(data: &Data) -> Sheet {
    let records = data
        .notes
        .iter()
        .chain(&data.branch_notes)
        .chain(&data.project_notes)
        .filter(|n| n.superseded_at.is_none())
        .map(|n| {
            let (tone, rank) = kind_tone(n.kind);
            let word = kind_word(n.kind);
            let task = task_key(data, n.task_id);
            let line = n.text.lines().next().unwrap_or_default().to_string();
            Record {
                cells: vec![
                    cell(format!("◇ {word}"), tone),
                    cell(line.clone(), Tone::Primary),
                    cell(task.clone(), Tone::Muted),
                    cell(time::ago(n.at, data.now), Tone::Muted),
                ],
                groups: vec![
                    (Key::Num(rank), word.to_string()),
                    (Key::Text(task.clone()), task.clone()),
                ],
                keys: vec![Key::Num(-n.at), Key::Num(rank)],
                title: line,
                fields: vec![
                    ("Kind", cell(word, tone)),
                    ("Task", cell(task, Tone::Primary)),
                    ("Source", cell(n.source.as_str(), Tone::Secondary)),
                    ("When", cell(time::date(n.at), Tone::Secondary)),
                    ("Text", cell(n.text.clone(), Tone::Secondary)),
                ],
                target: Target::Note(n.id),
            }
        })
        .collect();
    Sheet {
        name: "Memory",
        columns: vec![
            col("KIND", 13),
            col("NOTE", 0),
            col("TASK", 6),
            right("WHEN", 10),
        ],
        groupings: vec!["Kind", "Task"],
        sortings: vec!["Newest", "Kind"],
        records,
        empty: "Nothing remembered yet. Decisions and dead ends appear here.",
    }
}

/// One event of the activity: when, what, where it comes from, which task.
struct Event {
    at: i64,
    what: String,
    source: &'static str,
    tone: Tone,
    task: Option<i64>,
    target: Target,
}

fn events(data: &Data) -> Vec<Event> {
    let mut out = Vec::new();
    for (sha, at, subject) in &data.branch_commits {
        out.push(Event {
            at: *at,
            what: format!("{} {subject}", sha.get(..7).unwrap_or(sha)),
            source: "commit",
            tone: Tone::Secondary,
            task: None,
            target: Target::Commit(sha.get(..7).unwrap_or(sha).to_string()),
        });
    }
    for n in data
        .notes
        .iter()
        .chain(&data.branch_notes)
        .chain(&data.project_notes)
    {
        out.push(Event {
            at: n.at,
            what: format!(
                "{}: {}",
                kind_word(n.kind),
                n.text.lines().next().unwrap_or_default()
            ),
            source: "memory",
            tone: kind_tone(n.kind).0,
            task: n.task_id,
            target: Target::Note(n.id),
        });
    }
    for e in &data.evidence {
        out.push(Event {
            at: e.at,
            what: format!("{} {}", e.label, if e.passed { "passed" } else { "failed" }),
            source: "check",
            tone: if e.passed { Tone::Success } else { Tone::Error },
            task: e.task_id,
            target: e.task_id.map_or(Target::None, Target::Task),
        });
    }
    for s in &data.sessions {
        out.push(Event {
            at: s.created_at,
            what: format!("{} started {}", s.key(), s.agent),
            source: "session",
            tone: Tone::Accent,
            task: s.task_id,
            target: Target::Session(s.id),
        });
    }
    for t in &data.tasks {
        if let Some(at) = t.done_at {
            out.push(Event {
                at,
                what: format!("{} done: {}", t.key(), t.title),
                source: "task",
                tone: Tone::Success,
                task: Some(t.id),
                target: Target::Task(t.id),
            });
        }
    }
    for pr in &data.pull_requests {
        if let Some(at) = pr.merged_at {
            out.push(Event {
                at,
                what: format!("PR #{} merged: {}", pr.number, pr.title),
                source: "github",
                tone: Tone::Success,
                task: None,
                target: Target::Url(pr.url.clone()),
            });
        }
    }
    out
}

fn activity(data: &Data) -> Sheet {
    const DAY: i64 = 86_400;
    let records = events(data)
        .into_iter()
        .map(|e| {
            let task = task_key(data, e.task);
            let day = time::date(e.at);
            Record {
                cells: vec![
                    cell(time::ago(e.at, data.now), Tone::Muted),
                    cell(e.what.clone(), e.tone),
                    cell(e.source, Tone::Secondary),
                    cell(task.clone(), Tone::Muted),
                ],
                groups: vec![
                    (Key::Num(-(e.at / DAY)), day.clone()),
                    (Key::Text(e.source.to_string()), e.source.to_string()),
                ],
                keys: vec![Key::Num(-e.at), Key::Num(e.at)],
                title: e.what,
                fields: vec![
                    (
                        "When",
                        cell(
                            format!("{day} · {}", time::ago(e.at, data.now)),
                            Tone::Primary,
                        ),
                    ),
                    ("Source", cell(e.source, Tone::Secondary)),
                    ("Task", cell(task, Tone::Primary)),
                ],
                target: e.target,
            }
        })
        .collect();
    Sheet {
        name: "Activity",
        columns: vec![
            col("WHEN", 10),
            col("WHAT", 0),
            col("SOURCE", 9),
            col("TASK", 6),
        ],
        groupings: vec!["Day", "Source"],
        sortings: vec!["Newest", "Oldest"],
        records,
        empty: "Nothing has happened here yet.",
    }
}

/// The project's tools in Settings: name, what it shows, the koon command.
pub const TOOLS: [(&str, &str, &[&str]); 10] = [
    ("Health", "one line from every doctor", &["health"]),
    ("Doctor", "storage, Git and agents", &["doctor"]),
    ("Environment", "how this project boots, its ports", &["env"]),
    ("Checks", "what koon runs to verify work here", &["checks"]),
    ("Usage", "tokens per session, task and project", &["usage"]),
    ("Stats", "how long your work loops take", &["stats"]),
    (
        "Link suggestions",
        "Work Graph links to accept or reject",
        &["graph", "suggest"],
    ),
    ("Recipes", "saved launches", &["recipe", "--help"]),
    (
        "Claude Code integration",
        "status line and plugin",
        &["init"],
    ),
    (
        "Workspaces",
        "every project koon has seen",
        &["workspace", "list"],
    ),
];

fn setting(
    section: (i64, &str),
    order: i64,
    cells: [Cell; 3],
    fields: Vec<(&'static str, Cell)>,
    target: Target,
) -> Record {
    Record {
        title: cells[0].text.clone(),
        cells: cells.to_vec(),
        groups: vec![(Key::Num(section.0), section.1.to_string())],
        keys: vec![Key::Num(order)],
        fields,
        target,
    }
}

fn settings(data: &Data, views: &Views) -> Sheet {
    let mut records = Vec::new();
    for (i, tr) in views.setup.trackers.iter().enumerate() {
        let name = tr.provider.name();
        let (state, filter) = if tr.connected {
            (
                cell("● Connected", Tone::Success),
                tr.filter.clone().map_or_else(
                    || "everything assigned to you".to_string(),
                    |f| format!("only {f}"),
                ),
            )
        } else {
            (
                cell("○ Not connected", Tone::Muted),
                "→ to connect".to_string(),
            )
        };
        let detail = if tr.connected {
            format!("{filter} · {} issues · {}", tr.issues, tr.synced)
        } else {
            filter.clone()
        };
        let mut fields = vec![
            ("State", state.clone()),
            ("Looks at", cell(filter, Tone::Primary)),
            ("Issues", cell(tr.issues.to_string(), Tone::Primary)),
            (
                "Last sync",
                cell(
                    tr.synced.clone(),
                    if tr.failed {
                        Tone::Error
                    } else {
                        Tone::Secondary
                    },
                ),
            ),
        ];
        if let Some(account) = &tr.account {
            fields.push(("Account", cell(account.clone(), Tone::Secondary)));
        }
        fields.push((
            "About",
            cell(
                "Connected once for all your projects; each project only chooses its team or project. Read-only: koon never writes to your issues, and the key stays in the system keychain.",
                Tone::Secondary,
            ),
        ));
        records.push(setting(
            (0, "Trackers"),
            i64::try_from(i).unwrap_or(0),
            [
                cell(name, Tone::Primary),
                state,
                cell(detail, if tr.failed { Tone::Error } else { Tone::Muted }),
            ],
            fields,
            Target::Tracker(tr.provider),
        ));
    }
    for (i, (agent, installed)) in data.agents.iter().enumerate() {
        let state = if *installed {
            cell("● Installed", Tone::Success)
        } else {
            cell("○ Not found", Tone::Muted)
        };
        records.push(setting(
            (1, "Agents"),
            i64::try_from(i).unwrap_or(0),
            [
                cell(agent.name(), Tone::Primary),
                state.clone(),
                cell("permissions, capabilities, MCP servers", Tone::Muted),
            ],
            vec![("State", state)],
            Target::Agent(*agent),
        ));
    }
    for (i, (title, detail, args)) in TOOLS.iter().enumerate() {
        records.push(setting(
            (2, "Tools"),
            i64::try_from(i).unwrap_or(0),
            [
                cell(*title, Tone::Primary),
                cell("", Tone::Muted),
                cell(*detail, Tone::Muted),
            ],
            vec![(
                "Runs",
                cell(format!("koon {}", args.join(" ")), Tone::Secondary),
            )],
            Target::Tool(i),
        ));
    }
    Sheet {
        name: "Settings",
        columns: vec![col("ITEM", 26), col("STATE", 16), col("DETAIL", 0)],
        groupings: vec!["Section"],
        sortings: vec!["Order"],
        records,
        empty: "Nothing to set up.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{build, tests::data};

    #[test]
    fn tasks_group_by_status_in_progress_first() {
        let d = data();
        let sheet = tasks(&d);
        let lines = sheet.arrange(0, 0, "");
        assert!(
            matches!(lines.first(), Some(Line::Group { label, .. }) if label.contains("In progress"))
        );
    }

    #[test]
    fn the_filter_keeps_records_with_every_word() {
        let d = data();
        let sheet = tasks(&d);
        let all = shown(&sheet.arrange(2, 0, ""));
        let some = shown(&sheet.arrange(2, 0, "recovery"));
        assert!(!some.is_empty() && some.len() < all.len());
        assert!(shown(&sheet.arrange(2, 0, "recovery zzz")).is_empty());
    }

    #[test]
    fn without_grouping_there_are_no_headers() {
        let d = data();
        let sheet = tasks(&d);
        let lines = sheet.arrange(sheet.groupings.len(), 1, "");
        assert!(lines.iter().all(|l| matches!(l, Line::Record(_))));
        assert_eq!(lines.len(), d.tasks.len());
    }

    #[test]
    fn every_view_but_home_is_a_sheet() {
        let d = data();
        let v = build(&d, &[], None);
        assert!(of_view(0, &d, &v).is_none());
        for view in 1..7 {
            let sheet = of_view(view, &d, &v);
            assert!(
                sheet.is_some_and(|s| s.records.iter().all(|r| r.cells.len() == s.columns.len()))
            );
        }
    }
}
