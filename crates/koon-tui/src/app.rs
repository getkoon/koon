//! The interface's state and its keys. Pure: a key changes the state and may ask the
//! caller for an effect (launch an agent, change a task, run a command, quit).
//!
//! Everything works with the arrows. The screen has zones side by side: the views, the
//! list, the record's actions. → goes deeper, ← and esc come back, ↑ ↓ choose, Enter does
//! the action written at the bottom. From the top of a table, ↑ climbs into its toolbar
//! (filter, group, sort). Typing in a table filters it; typing on Home searches
//! everything. Letters run actions once they are shown; ctrl-k opens the command bar.

use std::path::PathBuf;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use koon::app::{Data, LaunchRequest};
use koon::store::{NoteKind, TaskStatus};
use koon::trackers::Provider;

use crate::actions::{self, Action};
use crate::bar::{self, Act, Command, Entry, Scope, VIEWS};
use crate::model::{self, Target, Views};
use crate::sheet::{self, Sheet};

/// What the caller must do after a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Quit,
    Launch(LaunchRequest),
    Switch(PathBuf),
    Run(Command),
    CreateTask(String),
    SetStatus(i64, TaskStatus),
    Archive(i64),
    Remember {
        task: Option<i64>,
        kind: NoteKind,
        text: String,
    },
    Confirm(i64),
    Forget(i64),
    Attach {
        session: i64,
        task: Option<i64>,
    },
    ToggleStep(i64),
    Undo,
    /// Open a link in the browser without leaving the interface.
    Open(String),
    Copy(String),
    Connect {
        provider: Provider,
        fields: Vec<String>,
        key: String,
    },
    Disconnect(Provider),
    Filter(Provider, Option<String>),
    Sync,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bar {
    pub scope: Option<Scope>,
    pub query: String,
    pub selected: usize,
}

/// Where the arrows act.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Zone {
    /// The views, in the sidebar.
    Side,
    #[default]
    List,
    /// The table's toolbar: 0 filter, 1 group, 2 sort.
    Tool(usize),
    /// The selected record's actions: the chosen one.
    Actions(usize),
}

/// A list to choose from, over the screen (the task to attach a session to).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picker {
    pub title: String,
    pub choices: Vec<Action>,
    pub selected: usize,
}

/// What a form becomes once filled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    Note { task: Option<i64> },
    Connect(Provider),
    Filter(Provider),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub label: String,
    pub value: String,
    /// Shown as dots (a key).
    pub secret: bool,
}

fn field(label: &str, value: &str, secret: bool) -> Field {
    Field {
        label: label.to_string(),
        value: value.to_string(),
        secret,
    }
}

/// Fields to fill in place, over the bottom of the view: ↑ ↓ move between fields,
/// Enter goes to the next one then submits, pasting works, esc cancels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    pub title: String,
    pub purpose: Purpose,
    /// For a note: its kind, which tab changes.
    pub kind: Option<NoteKind>,
    pub fields: Vec<Field>,
    pub at: usize,
    /// One line said above the fields.
    pub hint: Option<String>,
}

impl Form {
    pub fn note(task: Option<i64>, kind: NoteKind) -> Self {
        let on = task.map_or_else(|| "the project".to_string(), |id| format!("T-{id}"));
        Self {
            title: format!("Note on {on}"),
            purpose: Purpose::Note { task },
            kind: Some(kind),
            fields: vec![field("Text", "", false)],
            at: 0,
            hint: None,
        }
    }

    pub fn connect(provider: Provider, known: &[String]) -> Self {
        let mut fields: Vec<Field> = koon::connect::needs(provider)
            .iter()
            .enumerate()
            .map(|(i, label)| field(label, known.get(i).map_or("", String::as_str), false))
            .collect();
        fields.push(field("Key (paste it)", "", true));
        Self {
            title: format!("Connect {}", provider.name()),
            purpose: Purpose::Connect(provider),
            kind: None,
            at: fields.iter().position(|f| f.value.is_empty()).unwrap_or(0),
            fields,
            hint: Some(format!(
                "The key page is open in your browser: create a key, copy it, paste it here. {}",
                koon::connect::key_page(provider)
            )),
        }
    }

    pub fn filter(provider: Provider, current: Option<&str>) -> Self {
        let label = match provider {
            Provider::Linear => "Team key (ENG), empty for everything assigned to you",
            Provider::Jira => "Project key (PROJ), empty for everything assigned to you",
        };
        Self {
            title: format!("What {} this project looks at", provider.name()),
            purpose: Purpose::Filter(provider),
            kind: None,
            fields: vec![field(label, current.unwrap_or(""), false)],
            at: 0,
            hint: None,
        }
    }

    /// What the filled form asks for.
    fn submit(&self) -> Effect {
        let values: Vec<String> = self
            .fields
            .iter()
            .map(|f| f.value.trim().to_string())
            .collect();
        match &self.purpose {
            Purpose::Note { task } => {
                let text = values.first().cloned().unwrap_or_default();
                if text.is_empty() {
                    return Effect::None;
                }
                Effect::Remember {
                    task: *task,
                    kind: self.kind.unwrap_or(NoteKind::Note),
                    text,
                }
            }
            Purpose::Connect(provider) => {
                let (key, fields) = values
                    .split_last()
                    .map_or((String::new(), Vec::new()), |(k, f)| {
                        (k.clone(), f.to_vec())
                    });
                if key.is_empty() {
                    return Effect::None;
                }
                Effect::Connect {
                    provider: *provider,
                    fields,
                    key,
                }
            }
            Purpose::Filter(provider) => {
                Effect::Filter(*provider, values.first().cloned().filter(|v| !v.is_empty()))
            }
        }
    }
}

/// The kinds of note, in the order Tab walks them.
pub const KINDS: [NoteKind; 5] = [
    NoteKind::Decision,
    NoteKind::DeadEnd,
    NoteKind::Finding,
    NoteKind::Next,
    NoteKind::Note,
];

const COUNT: usize = VIEWS.len();
/// Recent projects shown in the sidebar.
pub const PROJECTS: usize = 6;

#[derive(Clone, Debug, Default)]
pub struct App {
    /// 0 Home, 1 Inbox, 2 Tasks, 3 Agents, 4 Memory, 5 Activity.
    pub view: usize,
    /// The selected record, in the order shown.
    pub selected: usize,
    pub zone: Zone,
    /// The command bar (ctrl-k), when open.
    pub bar: Option<Bar>,
    pub picker: Option<Picker>,
    pub form: Option<Form>,
    /// In the sidebar: the view or project the arrows are on (views first).
    pub side: usize,
    pub toast: Option<String>,
    /// The task chosen to look at on Home; `None` is the current task.
    pub focus: Option<i64>,
    /// Per view: the grouping, the sorting and the filter of its table.
    pub group: [usize; COUNT],
    pub sort: [usize; COUNT],
    pub filter: [String; COUNT],
}

/// One line of the command bar's results: an entry, and whether it answers a question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub entry: Entry,
    pub answer: bool,
}

/// What the current view shows, computed once per frame and shared by keys and drawing.
pub struct Scene {
    pub sheet: Option<Sheet>,
    pub lines: Vec<sheet::Line>,
    /// What each selectable record leads to, in the order shown.
    pub targets: Vec<Target>,
    /// The actions on the selected record; the first is what Enter does.
    pub actions: Vec<Action>,
    /// The task new sessions attach to.
    pub task: Option<i64>,
    /// Choices for a picker, by session: the tasks it can be attached to.
    pub attach: Vec<Action>,
    /// The recent projects of the sidebar, in order: name, folder, here.
    pub projects: Vec<(String, PathBuf, bool)>,
    /// Jira's site and e-mail when already known, offered again on connect.
    pub jira: Vec<String>,
    /// The filter of each tracker, offered again when changing it.
    pub filters: Vec<(Provider, Option<String>)>,
    /// What can be set for each tracker, from the command bar.
    pub integrations: Vec<(Provider, Vec<Action>)>,
}

impl Scene {
    pub fn new(app: &App, data: &Data, views: &Views) -> Self {
        let sheet = sheet::of_view(app.view, data, views);
        let (lines, targets) = match &sheet {
            Some(s) => {
                let lines = s.arrange(
                    app.group[app.view],
                    app.sort[app.view],
                    &app.filter[app.view],
                );
                let targets: Vec<Target> = sheet::shown(&lines)
                    .into_iter()
                    .map(|i| s.records[i].target.clone())
                    .collect();
                (lines, targets)
            }
            None => (
                Vec::new(),
                model::sections(views, 0)
                    .into_iter()
                    .flat_map(|(_, rows)| rows)
                    .map(|r| r.target)
                    .collect(),
            ),
        };
        let target = targets.get(app.selected);
        let actions = target
            .map(|t| actions::for_target(data, views, t))
            .unwrap_or_default();
        let attach = match target {
            Some(Target::Session(id)) => actions::attach_choices(data, *id),
            _ => Vec::new(),
        };
        let account = views
            .setup
            .trackers
            .iter()
            .find(|t| t.provider == Provider::Jira)
            .and_then(|t| t.account.clone())
            .unwrap_or_default();
        Self {
            sheet,
            lines,
            targets,
            actions,
            task: app.focus.or_else(|| model::current_task(data)),
            attach,
            projects: data
                .recent
                .iter()
                .take(PROJECTS)
                .map(|w| (w.name.clone(), w.path.clone(), w.path == data.root))
                .collect(),
            jira: account
                .split(" · ")
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            filters: views
                .setup
                .trackers
                .iter()
                .map(|t| (t.provider, t.filter.clone()))
                .collect(),
            integrations: Provider::ALL
                .into_iter()
                .map(|p| (p, actions::tracker_actions(views, p)))
                .collect(),
        }
    }
}

impl App {
    /// What the bar shows now: suggestions, results, an answer, or fallbacks.
    pub fn results(&self, entries: &[Entry], task: Option<i64>) -> Vec<Line> {
        let Some(bar) = &self.bar else {
            return Vec::new();
        };
        let plain = |e: &Entry| Line {
            entry: e.clone(),
            answer: false,
        };
        let query = bar.query.trim();
        if bar.scope == Some(Scope::Ask) {
            if query.is_empty() {
                return Vec::new();
            }
            let mut out: Vec<Line> = bar::answer(entries, query)
                .map(|e| Line {
                    entry: e.clone(),
                    answer: true,
                })
                .into_iter()
                .collect();
            out.extend(bar::fallbacks(query, task).iter().take(1).map(plain));
            return out;
        }
        if query.is_empty() && bar.scope.is_none() {
            return bar::suggestions(entries).into_iter().map(plain).collect();
        }
        let found: Vec<Line> = bar::search(entries, bar.scope, query)
            .into_iter()
            .take(12)
            .map(plain)
            .collect();
        if found.is_empty() && !query.is_empty() {
            return bar::fallbacks(query, task).iter().map(plain).collect();
        }
        found
    }

    pub fn open_bar(&mut self, scope: Option<Scope>) {
        self.bar = Some(Bar {
            scope,
            ..Bar::default()
        });
        self.toast = None;
    }

    fn go(&mut self, view: usize) {
        self.view = view % COUNT;
        self.side = self.view;
        self.selected = 0;
        if self.zone != Zone::Side {
            self.zone = Zone::List;
        }
    }

    pub fn on_key(&mut self, key: KeyEvent, scene: &Scene, entries: &[Entry]) -> Effect {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c' | 'q') if ctrl => return Effect::Quit,
            KeyCode::Char('z') if ctrl => return Effect::Undo,
            KeyCode::Char('k') if ctrl => {
                if self.bar.is_some() {
                    self.bar = None;
                } else {
                    self.open_bar(None);
                }
                return Effect::None;
            }
            _ => {}
        }
        if self.form.is_some() {
            return self.on_form_key(key);
        }
        if let Some(picker) = self.picker.clone() {
            return self.on_picker_key(key, picker, scene);
        }
        if self.bar.is_some() {
            return self.on_bar_key(key, entries, scene);
        }
        self.toast = None;
        match self.zone {
            Zone::Side => self.on_side_key(key, scene),
            Zone::List => self.on_list_key(key, scene),
            Zone::Tool(tool) => self.on_tool_key(key, tool, scene),
            Zone::Actions(chosen) => self.on_actions_key(key, chosen, scene),
        }
    }

    fn on_side_key(&mut self, key: KeyEvent, scene: &Scene) -> Effect {
        let last = COUNT + scene.projects.len() - 1;
        match key.code {
            KeyCode::Up | KeyCode::Down => {
                let side = if key.code == KeyCode::Up {
                    self.side.saturating_sub(1)
                } else {
                    (self.side + 1).min(last)
                };
                // On a view, the view shows at once; on a project, Enter opens it.
                if side < COUNT {
                    self.go(side);
                } else {
                    self.side = side;
                }
            }
            KeyCode::Right | KeyCode::Enter => {
                if let Some((_, path, here)) = self
                    .side
                    .checked_sub(COUNT)
                    .and_then(|i| scene.projects.get(i))
                {
                    if !here {
                        return Effect::Switch(path.clone());
                    }
                    self.side = self.view;
                }
                self.zone = Zone::List;
            }
            KeyCode::Char(c @ '1'..='7') => self.go(usize::from(c as u8 - b'1')),
            KeyCode::Esc => return Effect::Quit,
            _ => {}
        }
        Effect::None
    }

    fn on_list_key(&mut self, key: KeyEvent, scene: &Scene) -> Effect {
        let last = scene.targets.len().saturating_sub(1);
        match key.code {
            KeyCode::Up if self.selected == 0 && scene.sheet.is_some() => {
                self.zone = Zone::Tool(0);
            }
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(last),
            KeyCode::PageDown => self.selected = (self.selected + 10).min(last),
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(10),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            KeyCode::Right if !scene.actions.is_empty() => self.zone = Zone::Actions(0),
            KeyCode::Left => {
                self.zone = Zone::Side;
                self.side = self.view;
            }
            KeyCode::Tab => self.go(self.view + 1),
            KeyCode::BackTab => self.go(self.view + COUNT - 1),
            KeyCode::Enter => {
                return match scene.actions.first() {
                    Some(a) => self.run(&a.act, scene),
                    None if scene.targets.is_empty() && self.view == 0 => {
                        self.open_bar(None);
                        Effect::None
                    }
                    None => Effect::None,
                };
            }
            KeyCode::Esc => {
                if !self.filter[self.view].is_empty() {
                    self.filter[self.view].clear();
                    self.selected = 0;
                } else if self.focus.is_some() {
                    self.focus = None;
                } else {
                    self.zone = Zone::Side;
                    self.side = self.view;
                }
            }
            KeyCode::Backspace if scene.sheet.is_some() => {
                self.filter[self.view].pop();
                self.selected = 0;
            }
            KeyCode::Char(c @ '1'..='7') => self.go(usize::from(c as u8 - b'1')),
            KeyCode::Char(c) if Scope::from_symbol(c).is_some() && c != '/' => {
                self.open_bar(Scope::from_symbol(c));
            }
            KeyCode::Char(c) => {
                if scene.sheet.is_some() {
                    // Typing in a table filters it.
                    self.filter[self.view].push(c);
                    self.selected = 0;
                } else {
                    // Typing on Home searches everything.
                    self.open_bar(None);
                    if let Some(bar) = &mut self.bar {
                        bar.query.push(c);
                    }
                }
            }
            _ => {}
        }
        Effect::None
    }

    fn on_tool_key(&mut self, key: KeyEvent, tool: usize, scene: &Scene) -> Effect {
        let Some(sheet) = &scene.sheet else {
            self.zone = Zone::List;
            return Effect::None;
        };
        match key.code {
            KeyCode::Left => self.zone = Zone::Tool(tool.saturating_sub(1)),
            KeyCode::Right => self.zone = Zone::Tool((tool + 1).min(2)),
            KeyCode::Down | KeyCode::Enter | KeyCode::Esc => self.zone = Zone::List,
            KeyCode::Up if tool == 1 => {
                self.group[self.view] = (self.group[self.view] + 1) % (sheet.groupings.len() + 1);
                self.selected = 0;
            }
            KeyCode::Up if tool == 2 => {
                self.sort[self.view] = (self.sort[self.view] + 1) % sheet.sortings.len().max(1);
                self.selected = 0;
            }
            KeyCode::Backspace => {
                self.filter[self.view].pop();
                self.selected = 0;
            }
            KeyCode::Char(c) => {
                self.filter[self.view].push(c);
                self.zone = Zone::Tool(0);
                self.selected = 0;
            }
            _ => {}
        }
        Effect::None
    }

    fn on_actions_key(&mut self, key: KeyEvent, chosen: usize, scene: &Scene) -> Effect {
        let actions = &scene.actions;
        let pick = match key.code {
            KeyCode::Left | KeyCode::Esc => {
                self.zone = Zone::List;
                return Effect::None;
            }
            KeyCode::Down => {
                self.zone = Zone::Actions((chosen + 1).min(actions.len().saturating_sub(1)));
                return Effect::None;
            }
            KeyCode::Up => {
                self.zone = Zone::Actions(chosen.saturating_sub(1));
                return Effect::None;
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') => actions.get(chosen),
            KeyCode::Char(c) => actions.iter().find(|a| a.key == c),
            _ => None,
        };
        let Some(a) = pick.cloned() else {
            return Effect::None;
        };
        // A step stays where it is so the next one can be ticked; other actions return.
        if !matches!(a.act, Act::ToggleStep(_)) {
            self.zone = Zone::List;
        }
        self.run(&a.act, scene)
    }

    fn on_picker_key(&mut self, key: KeyEvent, mut picker: Picker, scene: &Scene) -> Effect {
        match key.code {
            KeyCode::Esc | KeyCode::Left => self.picker = None,
            KeyCode::Up => {
                picker.selected = picker.selected.saturating_sub(1);
                self.picker = Some(picker);
            }
            KeyCode::Down => {
                picker.selected = (picker.selected + 1).min(picker.choices.len().saturating_sub(1));
                self.picker = Some(picker);
            }
            KeyCode::Enter | KeyCode::Right => {
                self.picker = None;
                if let Some(a) = picker.choices.get(picker.selected) {
                    return self.run(&a.act, scene);
                }
            }
            _ => {}
        }
        Effect::None
    }

    fn on_form_key(&mut self, key: KeyEvent) -> Effect {
        let Some(mut form) = self.form.take() else {
            return Effect::None;
        };
        let last = form.fields.len().saturating_sub(1);
        let cycle = |form: &mut Form, step: usize| {
            if let Some(kind) = form.kind {
                let i = KINDS.iter().position(|k| *k == kind).unwrap_or(0);
                form.kind = Some(KINDS[(i + step) % KINDS.len()]);
            }
        };
        match key.code {
            KeyCode::Esc => return Effect::None,
            KeyCode::Enter if form.at < last => form.at += 1,
            KeyCode::Enter => return form.submit(),
            // A note has one field: tab and the arrows choose its kind.
            KeyCode::Tab | KeyCode::Down if form.kind.is_some() => cycle(&mut form, 1),
            KeyCode::BackTab | KeyCode::Up if form.kind.is_some() => {
                cycle(&mut form, KINDS.len() - 1)
            }
            KeyCode::Tab | KeyCode::Down => form.at = (form.at + 1).min(last),
            KeyCode::BackTab | KeyCode::Up => form.at = form.at.saturating_sub(1),
            KeyCode::Backspace => {
                if let Some(f) = form.fields.get_mut(form.at) {
                    f.value.pop();
                }
            }
            KeyCode::Char(c) => {
                if let Some(f) = form.fields.get_mut(form.at) {
                    f.value.push(c);
                }
            }
            _ => {}
        }
        self.form = Some(form);
        Effect::None
    }

    /// Pasted text goes where the keys would: a form, the command bar, a table's filter.
    pub fn on_paste(&mut self, text: &str, scene: &Scene) {
        let text: String = text.lines().map(str::trim).collect::<Vec<_>>().join(" ");
        if let Some(form) = &mut self.form {
            if let Some(f) = form.fields.get_mut(form.at) {
                f.value.push_str(text.trim());
            }
        } else if let Some(bar) = &mut self.bar {
            bar.query.push_str(&text);
            bar.selected = 0;
        } else if scene.sheet.is_some() && matches!(self.zone, Zone::List | Zone::Tool(0)) {
            self.filter[self.view].push_str(&text);
            self.selected = 0;
        } else if scene.sheet.is_none() {
            self.open_bar(None);
            if let Some(bar) = &mut self.bar {
                bar.query.push_str(&text);
            }
        }
    }

    fn on_bar_key(&mut self, key: KeyEvent, entries: &[Entry], scene: &Scene) -> Effect {
        let task = scene.task;
        let Some(mut bar) = self.bar.clone() else {
            return Effect::None;
        };
        match key.code {
            KeyCode::Esc => {
                if bar.scope.is_some() {
                    bar.scope = None;
                } else {
                    self.bar = None;
                    return Effect::None;
                }
            }
            KeyCode::Tab => {
                bar.scope = Scope::next(bar.scope);
                bar.selected = 0;
            }
            KeyCode::Backspace => {
                if bar.query.is_empty() {
                    bar.scope = None;
                } else {
                    bar.query.pop();
                }
                bar.selected = 0;
            }
            KeyCode::Down => bar.selected += 1,
            KeyCode::Up => bar.selected = bar.selected.saturating_sub(1),
            KeyCode::Enter | KeyCode::Right => {
                self.bar = Some(bar);
                let lines = self.results(entries, task);
                let pick = self
                    .bar
                    .as_ref()
                    .map_or(0, |b| b.selected)
                    .min(lines.len().saturating_sub(1));
                self.bar = None;
                return lines
                    .get(pick)
                    .map_or(Effect::None, |l| self.run(&l.entry.act, scene));
            }
            KeyCode::Char(c) => {
                // A scope symbol typed first becomes the scope chip.
                if bar.query.is_empty() && bar.scope.is_none() && Scope::from_symbol(c).is_some() {
                    bar.scope = Scope::from_symbol(c);
                } else {
                    bar.query.push(c);
                }
                bar.selected = 0;
            }
            _ => {}
        }
        self.bar = Some(bar.clone());
        let count = self.results(entries, task).len();
        bar.selected = bar.selected.min(count.saturating_sub(1));
        self.bar = Some(bar);
        Effect::None
    }

    /// Carry out an action on the current scene (some open a picker or a prompt).
    pub fn run(&mut self, act: &Act, scene: &Scene) -> Effect {
        match act {
            Act::Attach(_) => {
                self.picker = Some(Picker {
                    title: "Attach to a task".into(),
                    choices: scene.attach.clone(),
                    selected: 0,
                });
                Effect::None
            }
            Act::Connect(provider) => {
                let known = if *provider == Provider::Jira {
                    scene.jira.clone()
                } else {
                    Vec::new()
                };
                self.form = Some(Form::connect(*provider, &known));
                // The key page opens in the browser while the form waits for the key.
                Effect::Open(koon::connect::key_page(*provider).to_string())
            }
            Act::Integration(provider) => {
                let choices = scene
                    .integrations
                    .iter()
                    .find(|(p, _)| p == provider)
                    .map(|(_, a)| a.clone())
                    .unwrap_or_default();
                self.picker = Some(Picker {
                    title: format!("{} integration", provider.name()),
                    choices,
                    selected: 0,
                });
                Effect::None
            }
            Act::Filter(provider) => {
                let current = scene
                    .filters
                    .iter()
                    .find(|(p, _)| p == provider)
                    .and_then(|(_, f)| f.as_deref());
                self.form = Some(Form::filter(*provider, current));
                Effect::None
            }
            _ => self.effect(act),
        }
    }

    fn effect(&mut self, act: &Act) -> Effect {
        match act {
            Act::Resume(id) => Effect::Launch(LaunchRequest::Resume { session_id: *id }),
            Act::NewSession {
                agent,
                task,
                prompt,
            } => Effect::Launch(LaunchRequest::New {
                agent: *agent,
                task_id: *task,
                prompt: prompt.clone(),
            }),
            Act::View(v) => {
                self.go(*v);
                Effect::None
            }
            Act::FocusTask(id) => {
                self.focus = Some(*id);
                self.go(0);
                Effect::None
            }
            Act::ShowNote(_) => {
                self.go(4);
                Effect::None
            }
            Act::Note { task, kind } => {
                self.form = Some(Form::note(*task, *kind));
                Effect::None
            }
            Act::Open(url) => Effect::Open(url.clone()),
            Act::Copy(text) => Effect::Copy(text.clone()),
            Act::Disconnect(p) => Effect::Disconnect(*p),
            Act::Sync => Effect::Sync,
            Act::Connect(p) => {
                self.form = Some(Form::connect(*p, &[]));
                Effect::Open(koon::connect::key_page(*p).to_string())
            }
            Act::Filter(p) => {
                self.form = Some(Form::filter(*p, None));
                Effect::None
            }
            Act::Attach(_) | Act::Integration(_) => Effect::None,
            Act::AttachTo { session, task } => Effect::Attach {
                session: *session,
                task: *task,
            },
            Act::Switch(path) => Effect::Switch(path.clone()),
            Act::CreateTask(title) => Effect::CreateTask(title.clone()),
            Act::SetStatus(id, status) => Effect::SetStatus(*id, *status),
            Act::Archive(id) => Effect::Archive(*id),
            Act::Confirm(id) => Effect::Confirm(*id),
            Act::Forget(id) => Effect::Forget(*id),
            Act::ToggleStep(id) => Effect::ToggleStep(*id),
            Act::Run(command) => Effect::Run(command.clone()),
            Act::Quit => Effect::Quit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bar::entries;
    use crate::model::{build, tests::data};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    /// Press keys the way the interface does: a fresh scene before each key.
    fn press(app: &mut App, keys: &[KeyCode]) -> Effect {
        let d = data();
        let mut effect = Effect::None;
        for k in keys {
            let v = build(&d, &[], app.focus);
            let e = entries(&d, &v);
            let scene = Scene::new(app, &d, &v);
            effect = app.on_key(key(*k), &scene, &e);
        }
        effect
    }

    fn on(view: usize) -> App {
        App {
            view,
            ..App::default()
        }
    }

    #[test]
    fn enter_on_home_resumes_the_session() {
        let mut app = App::default();
        assert_eq!(
            press(&mut app, &[KeyCode::Enter]),
            Effect::Launch(LaunchRequest::Resume { session_id: 7 })
        );
    }

    #[test]
    fn left_reaches_the_views_where_up_and_down_change_view() {
        let mut app = App::default();
        press(&mut app, &[KeyCode::Left, KeyCode::Down, KeyCode::Down]);
        assert_eq!((app.zone, app.view), (Zone::Side, 2));
        press(&mut app, &[KeyCode::Right]);
        assert_eq!(app.zone, Zone::List);
    }

    #[test]
    fn right_opens_the_actions_and_enter_runs_the_chosen_one() {
        let mut app = on(2);
        press(&mut app, &[KeyCode::Right]);
        assert_eq!(app.zone, Zone::Actions(0));
        let effect = press(&mut app, &[KeyCode::Char('d')]);
        assert!(matches!(effect, Effect::SetStatus(_, TaskStatus::Done)));
        assert_eq!(app.zone, Zone::List);
    }

    #[test]
    fn up_from_the_top_of_a_table_reaches_its_toolbar() {
        let mut app = on(2);
        press(&mut app, &[KeyCode::Up, KeyCode::Right, KeyCode::Up]);
        assert_eq!(app.zone, Zone::Tool(1));
        assert_eq!(app.group[2], 1, "up on Group takes the next grouping");
        press(&mut app, &[KeyCode::Right, KeyCode::Up, KeyCode::Down]);
        assert_eq!((app.sort[2], app.zone), (1, Zone::List));
    }

    #[test]
    fn typing_in_a_table_filters_it_and_esc_clears_it() {
        let mut app = on(2);
        press(&mut app, &[KeyCode::Char('q'), KeyCode::Char('x')]);
        assert_eq!(app.filter[2], "qx", "letters filter, they never quit");
        press(&mut app, &[KeyCode::Esc]);
        assert!(app.filter[2].is_empty());
    }

    #[test]
    fn typing_on_home_searches_everything() {
        let mut app = App::default();
        press(&mut app, &[KeyCode::Char('r')]);
        assert_eq!(app.bar.as_ref().map(|b| b.query.as_str()), Some("r"));
    }

    #[test]
    fn a_note_is_typed_its_kind_chosen_with_tab_and_remembered() {
        let mut app = on(2);
        app.form = Some(Form::note(Some(1), NoteKind::Decision));
        let mut keys: Vec<KeyCode> = "keep the pool".chars().map(KeyCode::Char).collect();
        keys.push(KeyCode::Tab);
        keys.push(KeyCode::Enter);
        let effect = press(&mut app, &keys);
        assert_eq!(
            effect,
            Effect::Remember {
                task: Some(1),
                kind: NoteKind::DeadEnd,
                text: "keep the pool".into()
            }
        );
        assert!(app.form.is_none());
    }

    #[test]
    fn attaching_a_session_opens_a_picker_of_tasks() {
        let mut app = on(3);
        press(&mut app, &[KeyCode::Right, KeyCode::Char('t')]);
        assert!(app.picker.is_some());
        let effect = press(&mut app, &[KeyCode::Enter]);
        assert!(matches!(
            effect,
            Effect::Attach {
                session: 7,
                task: Some(_)
            }
        ));
    }

    #[test]
    fn the_sidebar_reaches_the_projects_below_the_views_and_enter_opens_one() {
        let d = data();
        let v = build(&d, &[], None);
        let mut app = App {
            zone: Zone::Side,
            ..App::default()
        };
        let mut scene = Scene::new(&app, &d, &v);
        scene.projects = vec![
            ("koon".into(), PathBuf::from("/work/koon"), true),
            ("forge".into(), PathBuf::from("/work/forge"), false),
        ];
        for _ in 0..(VIEWS.len() + 1) {
            app.on_key(key(KeyCode::Down), &scene, &[]);
        }
        assert_eq!(
            app.side,
            VIEWS.len() + 1,
            "past the views, the arrows reach projects"
        );
        assert_eq!(app.view, VIEWS.len() - 1, "the last view stays shown");
        assert_eq!(
            app.on_key(key(KeyCode::Enter), &scene, &[]),
            Effect::Switch(PathBuf::from("/work/forge"))
        );
    }

    #[test]
    fn connecting_opens_the_key_page_and_asks_for_the_key_then_sends_it() {
        let mut app = App {
            view: 6,
            ..App::default()
        };
        let effect = press(&mut app, &[KeyCode::Right, KeyCode::Char('c')]);
        assert!(matches!(effect, Effect::Open(url) if url.contains("linear.app")));
        assert!(app.form.is_some());
        let d = data();
        let v = build(&d, &[], None);
        let scene = Scene::new(&app, &d, &v);
        app.on_paste("lin_api_123\n", &scene);
        let effect = press(&mut app, &[KeyCode::Enter]);
        assert!(matches!(effect, Effect::Connect { key, .. } if key == "lin_api_123"));
    }

    #[test]
    fn the_command_bar_sets_up_jira_with_the_arrows() {
        let mut app = App::default();
        let mut keys = vec![KeyCode::Char('j')];
        keys.extend("ira".chars().map(KeyCode::Char));
        press(&mut app, &keys);
        press(&mut app, &[KeyCode::Enter]);
        let picker = app.picker.clone();
        assert!(
            picker
                .as_ref()
                .is_some_and(|p| p.title == "Jira integration")
        );
        let effect = press(&mut app, &[KeyCode::Enter]);
        assert!(matches!(effect, Effect::Open(url) if url.contains("atlassian")));
        assert!(app.form.as_ref().is_some_and(|f| f.fields.len() == 3));
    }

    #[test]
    fn a_scope_symbol_opens_the_bar_with_its_chip() {
        let mut app = App::default();
        press(&mut app, &[KeyCode::Char('#'), KeyCode::Char('q')]);
        assert_eq!(app.bar.as_ref().and_then(|b| b.scope), Some(Scope::Tasks));
        assert_eq!(app.bar.as_ref().map(|b| b.query.as_str()), Some("q"));
    }

    #[test]
    fn a_question_without_answer_offers_to_ask_claude() {
        let mut app = App::default();
        app.open_bar(Some(Scope::Ask));
        let keys: Vec<KeyCode> = "kubernetes".chars().map(KeyCode::Char).collect();
        press(&mut app, &keys);
        let effect = press(&mut app, &[KeyCode::Enter]);
        assert!(
            matches!(effect, Effect::Launch(LaunchRequest::New { prompt: Some(p), .. }) if p == "kubernetes")
        );
    }

    #[test]
    fn ctrl_c_quits_and_ctrl_z_undoes_from_anywhere() {
        let mut app = App::default();
        app.open_bar(None);
        let d = data();
        let v = build(&d, &[], None);
        let scene = Scene::new(&app, &d, &v);
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        assert_eq!(app.on_key(ctrl('z'), &scene, &[]), Effect::Undo);
        assert_eq!(app.on_key(ctrl('c'), &scene, &[]), Effect::Quit);
    }
}
