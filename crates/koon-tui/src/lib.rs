//! koon-tui: a calm terminal workspace built on the koon SDK.
//!
//! Six views: Home, then Inbox, Tasks, Agents, Memory and Activity as tables to filter,
//! group and sort, actions on every record, and one command bar that finds anything
//! and acts on it (`>` actions, `#` tasks, `@` projects, `/` sessions, `!` memory,
//! `?` ask). The interface never launches an agent itself: it restores
//! the terminal and hands the request back to its caller.

mod actions;
pub mod app;
pub mod bar;
mod home;
pub mod model;
mod sheet;
mod table;
mod theme;
pub mod ui;
mod widgets;

use std::io::stdout;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};

use koon::app::{Data, LaunchRequest};
use koon::context::Context;
use koon::store::TaskStatus;

use app::{App, Effect};

/// What the person chose when they left the interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Quit,
    /// Resume or start an agent: the caller launches it, the terminal is already restored.
    Launch(LaunchRequest),
    /// Open the interface again in another project.
    Switch(PathBuf),
    /// Run a command (koon itself or another program), show its output, then come back.
    Run(bar::Command),
}

/// What one change did, so ctrl-z can put it back.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Undo {
    Status(i64, TaskStatus),
    Archive(i64),
    Attach(i64, Option<i64>),
    Step(i64),
    Note(i64),
}

/// What the interface keeps while the person is away in an agent or a command: where
/// they were, what can be undone, and where the brief starts.
#[derive(Debug, Default)]
pub struct Memory {
    app: App,
    undo: Vec<Undo>,
    since: Option<i64>,
    /// A note asked to be forgotten once; the same key again forgets it for good.
    forgetting: Option<i64>,
    /// A sync started from the interface is still running.
    syncing: bool,
}

/// How often the data is read again while nothing happens.
const RELOAD: Duration = Duration::from_secs(2);
/// How often a running sync is looked at.
const TICK: Duration = Duration::from_millis(250);

/// Everything the interface shows, read again every `RELOAD`.
struct Snapshot {
    data: Data,
    attentions: Vec<koon::store::Attention>,
    /// What changed since the previous sitting: the Morning Brief.
    brief: Vec<koon::brief::Item>,
}

/// Read the workspace. `since` is the start of the brief; `None` finds the previous
/// sitting, which happens once, when the interface opens.
fn read(ctx: &Context, since: Option<i64>) -> Result<(Snapshot, i64)> {
    let root = &ctx.workspace.root;
    let data = Data {
        branch_commits: koon::git::commits_dated(root, &koon::git::default_base(root)),
        ..koon::app::load(ctx)?
    };
    let since = since
        .unwrap_or_else(|| koon::brief::since(&data, koon::time::now(), koon::brief::SITTING_GAP));
    let brief = koon::brief::items(&data, &ctx.store.checkpoints_since(since)?, since);
    let attentions = ctx.store.attentions()?;
    Ok((
        Snapshot {
            data,
            attentions,
            brief,
        },
        since,
    ))
}

/// Run the interface until the person leaves it. The terminal is restored on every
/// exit path, panics included (ratatui's hook).
pub fn run(ctx: &mut Context, memory: &mut Memory) -> Result<Outcome> {
    let theme = ui::Theme::from_env();
    let (mut snap, since) = read(ctx, memory.since)?;
    memory.since = Some(since);
    let mut terminal = ratatui::init();
    // Pasted text arrives whole (a key, a URL), never as keys.
    execute!(stdout(), EnableBracketedPaste)?;
    let result = session(ctx, memory, &mut terminal, &mut snap, since, theme);
    let _ = execute!(stdout(), DisableBracketedPaste);
    ratatui::restore();
    result
}

fn session(
    ctx: &mut Context,
    memory: &mut Memory,
    terminal: &mut ratatui::DefaultTerminal,
    snap: &mut Snapshot,
    since: i64,
    theme: ui::Theme,
) -> Result<Outcome> {
    let Memory {
        app,
        undo,
        forgetting,
        syncing,
        ..
    } = memory;
    app.toast = None;
    let mut loaded = Instant::now();
    loop {
        let data = &snap.data;
        let views = model::Views {
            away: model::away(&snap.brief, data.now),
            setup: setup(ctx, data, *syncing),
            ..model::build(data, &snap.attentions, app.focus)
        };
        let entries = bar::entries(data, &views);
        let mut scene = app::Scene::new(app, data, &views);
        // Data moves under the cursor: keep it on a record that exists.
        let last = scene.targets.len().saturating_sub(1);
        if app.selected > last {
            app.selected = last;
            scene = app::Scene::new(app, data, &views);
        }
        let lines = app.results(&entries, scene.task);
        execute!(stdout(), BeginSynchronizedUpdate)?;
        terminal.draw(|f| ui::draw(f, app, data, &views, &scene, &lines, theme))?;
        execute!(stdout(), EndSynchronizedUpdate)?;
        let mut changed = false;
        if event::poll(RELOAD.saturating_sub(loaded.elapsed()).min(TICK))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    let effect = app.on_key(key, &scene, &entries);
                    let data = snap.data.clone();
                    match apply(ctx, &data, app, undo, forgetting, syncing, effect)? {
                        Flow::Leave(outcome) => return Ok(outcome),
                        Flow::Stay { changed: c } => changed = c,
                    }
                }
                Event::Paste(text) => app.on_paste(&text, &scene),
                _ => {}
            }
        }
        // A sync started here ends in the background; say how it went.
        if *syncing && let Some(errors) = ctx.collect_sync() {
            *syncing = false;
            app.toast = Some(match errors.first() {
                None => "Synced: issues and pull requests are up to date.".into(),
                Some(e) => format!("Sync failed: {e}"),
            });
            changed = true;
        }
        if changed || loaded.elapsed() >= RELOAD {
            *snap = read(ctx, Some(since))?.0;
            loaded = Instant::now();
        }
    }
}

/// Where each tracker stands, from the settings and the last syncs.
fn setup(ctx: &Context, data: &Data, syncing: bool) -> model::Setup {
    use koon::trackers::Provider;
    let states = ctx.store.sync_states().unwrap_or_default();
    let trackers = Provider::ALL
        .into_iter()
        .map(|provider| {
            let state = states.iter().find(|s| s.provider == provider.id());
            let (synced, failed) = match state {
                Some(s) if s.last_error.is_some() => (
                    format!(
                        "last sync failed: {}",
                        s.last_error.as_deref().unwrap_or_default()
                    ),
                    true,
                ),
                Some(s) => (
                    s.last_ok_at.map_or_else(
                        || "never synced".to_string(),
                        |at| format!("synced {}", koon::time::ago(at, data.now)),
                    ),
                    false,
                ),
                None => ("never synced".to_string(), false),
            };
            let account = match provider {
                Provider::Jira => match (&ctx.settings.jira_site, &ctx.settings.jira_email) {
                    (Some(site), Some(email)) => Some(format!("{site} · {email}")),
                    (None, Some(email)) => Some(format!(" · {email}")),
                    _ => None,
                },
                Provider::Linear => None,
            };
            model::Tracker {
                provider,
                connected: ctx.settings.connected(provider),
                filter: koon::connect::current_filter(ctx, provider),
                account,
                issues: data
                    .issues
                    .iter()
                    .filter(|i| i.provider == provider.id())
                    .count(),
                synced: if syncing { "syncing…".into() } else { synced },
                failed,
            }
        })
        .collect();
    model::Setup { trackers, syncing }
}

/// After a key: stay (the data changed or not) or leave with an outcome.
enum Flow {
    Stay { changed: bool },
    Leave(Outcome),
}

fn word(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Todo => "todo",
        TaskStatus::InProgress => "in progress",
        TaskStatus::Done => "done",
    }
}

/// Carry out an effect against the store. Every local change can be undone with ctrl-z,
/// except confirming and forgetting, which say so.
fn apply(
    ctx: &mut Context,
    data: &Data,
    app: &mut App,
    undo: &mut Vec<Undo>,
    forgetting: &mut Option<i64>,
    syncing: &mut bool,
    effect: Effect,
) -> Result<Flow> {
    if let Some(toast) = settings(ctx, syncing, &effect)? {
        app.toast = Some(toast);
        return Ok(Flow::Stay { changed: true });
    }
    let store = &ctx.store;
    if !matches!(effect, Effect::Forget(_) | Effect::None) {
        *forgetting = None;
    }
    let toast = match effect {
        Effect::None
        | Effect::Open(_)
        | Effect::Copy(_)
        | Effect::Connect { .. }
        | Effect::Disconnect(_)
        | Effect::Filter(..)
        | Effect::Sync => return Ok(Flow::Stay { changed: false }),
        Effect::Quit => return Ok(Flow::Leave(Outcome::Quit)),
        Effect::Launch(request) => return Ok(Flow::Leave(Outcome::Launch(request))),
        Effect::Switch(path) => return Ok(Flow::Leave(Outcome::Switch(path))),
        Effect::Run(command) => return Ok(Flow::Leave(Outcome::Run(command))),
        Effect::CreateTask(title) => {
            let created = store.create_task(&title, None)?;
            app.focus = Some(created.id);
            app.view = 0;
            app.selected = 0;
            format!("{} created.", created.key())
        }
        Effect::SetStatus(id, status) => {
            if let Some(before) = data.task(id).map(|t| t.status) {
                undo.push(Undo::Status(id, before));
            }
            store.set_task_status(id, status)?;
            format!("T-{id} is {}. ctrl-z to undo.", word(status))
        }
        Effect::Archive(id) => {
            store.archive_session(id)?;
            undo.push(Undo::Archive(id));
            format!("S-{id} archived. ctrl-z to undo.")
        }
        Effect::Attach { session, task } => {
            let before = data
                .sessions
                .iter()
                .find(|s| s.id == session)
                .and_then(|s| s.task_id);
            store.attach_session(session, task)?;
            undo.push(Undo::Attach(session, before));
            match task {
                Some(t) => format!("S-{session} is attached to T-{t}."),
                None => format!("S-{session} is detached."),
            }
        }
        Effect::ToggleStep(id) => {
            store.toggle_step(id)?;
            undo.push(Undo::Step(id));
            "Step ticked. ctrl-z to undo.".to_string()
        }
        Effect::Remember { task, kind, text } => {
            let scope = match task {
                Some(id) => koon::store::Scope::Task(id),
                None => koon::store::Scope::Project,
            };
            let note = store.remember(&koon::store::NewNote {
                scope: &scope,
                kind,
                source: koon::store::NoteSource::Declared,
                text: &text,
                actor: Some("me"),
                session_id: None,
                replaces: None,
                origin: None,
            })?;
            undo.push(Undo::Note(note.id));
            format!("{} remembered. ctrl-z to undo.", model::kind_word(kind))
        }
        Effect::Confirm(id) => {
            store.confirm_note(id)?;
            "Confirmed: it is part of the memory now.".to_string()
        }
        Effect::Forget(id) => {
            if *forgetting == Some(id) {
                *forgetting = None;
                store.forget(id)?;
                "Forgotten for good.".to_string()
            } else {
                *forgetting = Some(id);
                app.toast = Some("Forget for good? It cannot be undone: press x again.".into());
                return Ok(Flow::Stay { changed: false });
            }
        }
        Effect::Undo => match undo.pop() {
            None => "Nothing to undo.".to_string(),
            Some(Undo::Status(id, before)) => {
                store.set_task_status(id, before)?;
                format!("Undone: T-{id} is {} again.", word(before))
            }
            Some(Undo::Archive(id)) => {
                store.unarchive_session(id)?;
                format!("Undone: S-{id} is back.")
            }
            Some(Undo::Attach(session, before)) => {
                store.attach_session(session, before)?;
                format!("Undone: S-{session} is where it was.")
            }
            Some(Undo::Step(id)) => {
                store.toggle_step(id)?;
                "Undone: the step is as it was.".to_string()
            }
            Some(Undo::Note(id)) => {
                store.forget(id)?;
                "Undone: the note is gone.".to_string()
            }
        },
    };
    app.toast = Some(toast);
    Ok(Flow::Stay { changed: true })
}

/// The effects that touch the settings, the browser or the clipboard; `None` for the
/// others. Errors become toasts: a wrong key must not close the interface.
fn settings(ctx: &mut Context, syncing: &mut bool, effect: &Effect) -> Result<Option<String>> {
    let said = match effect {
        Effect::Open(url) => match open(url) {
            Ok(()) => format!("Opened in your browser: {url}"),
            Err(e) => format!("Could not open the browser ({e}): {url}"),
        },
        Effect::Copy(text) => {
            copy(text);
            format!("Copied: {}", widgets::fit(text, 60))
        }
        Effect::Connect {
            provider,
            fields,
            key,
        } => match koon::connect::connect(ctx, *provider, fields, key) {
            Ok(()) => {
                *syncing = ctx.start_sync() || *syncing;
                format!("{} connected, read-only. Syncing…", provider.name())
            }
            Err(e) => format!("{} not connected: {e:#}", provider.name()),
        },
        Effect::Disconnect(provider) => match koon::connect::disconnect(ctx, *provider) {
            Ok(()) => format!(
                "{} disconnected; its key left the keychain.",
                provider.name()
            ),
            Err(e) => format!("{} not disconnected: {e:#}", provider.name()),
        },
        Effect::Filter(provider, value) => {
            match koon::connect::filter(ctx, *provider, value.as_deref()) {
                Ok(kept) => {
                    if ctx.settings.connected(*provider) {
                        *syncing = ctx.start_sync() || *syncing;
                    }
                    match kept {
                        Some(v) => format!("{} here: {v} only. Syncing…", provider.name()),
                        None => format!("{} here: everything assigned to you.", provider.name()),
                    }
                }
                Err(e) => format!("Filter not saved: {e:#}"),
            }
        }
        Effect::Sync => {
            *syncing = ctx.start_sync() || *syncing;
            if *syncing {
                "Syncing trackers and pull requests…".into()
            } else {
                "Nothing to sync: connect a tracker in Settings.".into()
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(said))
}

/// Opens a link with the system's opener, without leaving the interface.
fn open(url: &str) -> std::io::Result<()> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

/// Puts text on the clipboard: the system's tool when there is one, and the terminal's
/// own clipboard sequence (OSC 52) for remote sessions.
fn copy(text: &str) {
    use std::io::Write;
    let tools: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else {
        &[("wl-copy", &[]), ("xclip", &["-selection", "clipboard"])]
    };
    for (tool, args) in tools {
        if let Ok(mut child) = std::process::Command::new(tool)
            .args(*args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            if let Some(stdin) = child.stdin.as_mut() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
            return;
        }
    }
    let _ = write!(stdout(), "\x1b]52;c;{}\x07", base64(text.as_bytes()));
    let _ = stdout().flush();
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ABC[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(super::base64(b"koon"), "a29vbg==");
        assert_eq!(super::base64(b"ab"), "YWI=");
        assert_eq!(super::base64(b"abc"), "YWJj");
    }
}
