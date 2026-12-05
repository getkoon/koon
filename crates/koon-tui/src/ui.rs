//! Drawing. A sidebar on the left (the menhir, the views and their counts, the projects),
//! the view on the right: Home in cards, every other view as a table with a toolbar to
//! filter, group and sort, and the selected record's properties beside it. Actions open
//! in a panel, the command bar floats in the middle, the keys sit at the bottom.
//! The menhir is the mark and the cursor. One lavender accent; every state is a symbol
//! and a word, never colour alone.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Wrap};

use koon::app::Data;
use koon::store::TaskStatus;

use crate::actions::Action;
use crate::app::{App, Bar, Form, KINDS, Line as BarLine, Scene, Zone};
use crate::bar::{Scope, VIEWS};
use crate::home;
use crate::model::{self, Mood, Views};
use crate::sheet::{Record, Sheet};
use crate::table;
pub use crate::theme::Theme;
use crate::widgets::{MENHIR, card, card_title, cursor, fit, item_of_result, keycap, rows};

const SIDEBAR: u16 = 30;
/// From this width on, the sidebar is shown.
const SIDEBAR_FROM: u16 = 100;
/// From this width of the view on, the selected record's properties stand beside it.
const DETAIL_FROM: u16 = 110;
const DETAIL: u16 = 40;
const MIN_WIDTH: u16 = 50;
const MIN_HEIGHT: u16 = 16;

const ICONS: [&str; 7] = ["⌂", "◉", "▤", "●", "◇", "↯", "⚙"];

pub fn draw(
    frame: &mut Frame<'_>,
    app: &App,
    data: &Data,
    views: &Views,
    scene: &Scene,
    bar_lines: &[BarLine],
    t: Theme,
) {
    let full = frame.area();
    frame.render_widget(Block::new().style(t.canvas()), full);
    if full.width < MIN_WIDTH || full.height < MIN_HEIGHT {
        frame.render_widget(
            Paragraph::new(format!(
                "Terminal too small: {MIN_WIDTH}×{MIN_HEIGHT} minimum."
            ))
            .style(t.muted()),
            full,
        );
        return;
    }
    let [top, footer] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(full);
    let main = if full.width >= SIDEBAR_FROM {
        let [side, main] =
            Layout::horizontal([Constraint::Length(SIDEBAR), Constraint::Min(1)]).areas(top);
        sidebar(frame, side, app, data, views, t);
        main
    } else {
        let [tabs, main] = Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(top);
        tab_line(frame, tabs, app, views, t);
        main
    };
    let main = Rect {
        x: main.x + 2,
        width: main.width.saturating_sub(3),
        y: main.y + 1,
        height: main.height.saturating_sub(1),
    };
    let [field_area, _, content] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Min(3),
    ])
    .areas(main);
    field(frame, field_area, app, scene.sheet.as_ref(), t);

    match &scene.sheet {
        None => home::draw(frame, content, app.selected, views, t),
        Some(sheet) => sheet_view(frame, content, app, scene, sheet, t),
    }
    // The actions show beside the record when there is room, over the screen otherwise.
    let inline = scene.sheet.is_some() && content.width >= DETAIL_FROM;
    if let Zone::Actions(chosen) = app.zone
        && !inline
    {
        panel(frame, content, "Actions", &scene.actions, chosen, t);
    }
    if let Some(p) = &app.picker {
        panel(frame, content, &p.title, &p.choices, p.selected, t);
    }
    if let Some(f) = &app.form {
        form(frame, content, f, t);
    }
    if let Some(bar) = &app.bar {
        command(frame, full, bar, bar_lines, t);
    }
    keys(frame, footer, app, scene, views, t);
}

fn sidebar(frame: &mut Frame<'_>, area: Rect, app: &App, data: &Data, views: &Views, t: Theme) {
    frame.render_widget(Block::new().style(t.surface()), area);
    let inner = Rect {
        x: area.x + 2,
        width: area.width.saturating_sub(3),
        y: area.y + 1,
        height: area.height.saturating_sub(1),
    };
    let width = usize::from(inner.width);
    let mood = if views.mood == Mood::Waiting {
        t.warning()
    } else {
        t.muted()
    };
    let place = format!(
        "{} · {}",
        data.name,
        data.branch.as_deref().unwrap_or("no branch")
    );
    let words = [
        Span::styled("koon", t.primary().add_modifier(Modifier::BOLD)),
        Span::styled(fit(&place, width.saturating_sub(5)), t.secondary()),
        Span::styled(fit(views.mood.words(), width.saturating_sub(5)), mood),
    ];
    let mut lines: Vec<Line<'static>> = MENHIR
        .iter()
        .zip(words)
        .map(|(stone, word)| {
            Line::from(vec![
                Span::styled(*stone, t.accent()),
                Span::raw("  "),
                word,
            ])
        })
        .collect();
    lines.push(Line::default());
    lines.push(Line::default());

    let open = data
        .tasks
        .iter()
        .filter(|t| t.status != TaskStatus::Done)
        .count();
    let memory = data
        .notes
        .iter()
        .chain(&data.branch_notes)
        .chain(&data.project_notes)
        .filter(|n| n.superseded_at.is_none())
        .count();
    let counts = [
        None,
        Some(views.attention.len()),
        Some(open),
        Some(views.agents.len()),
        Some(memory),
        None,
        None,
    ];
    for (i, name) in VIEWS.iter().enumerate() {
        let current = i == app.view;
        // Settings are koon's, for every project: set apart from this project's views.
        if i == VIEWS.len() - 1 {
            lines.push(Line::from(Span::styled(
                format!("  {}", "─".repeat(width.saturating_sub(4))),
                t.border(),
            )));
        }
        let icon_style = if app.zone == Zone::Side && app.side == i {
            t.accent()
        } else if i == 1 && !views.attention.is_empty() {
            t.warning()
        } else if current {
            t.accent()
        } else {
            t.muted()
        };
        let count = counts[i]
            .filter(|n| *n > 0)
            .map(|n| n.to_string())
            .unwrap_or_default();
        let label = if app.zone == Zone::Side && app.side == i {
            " █  ".to_string()
        } else {
            format!("  {} ", ICONS[i])
        };
        let name_style = if current {
            t.primary().add_modifier(Modifier::BOLD)
        } else {
            t.secondary()
        };
        let used = label.chars().count() + name.len() + count.len() + 3;
        let mut line = Line::from(vec![
            Span::styled(label, icon_style),
            Span::styled((*name).to_string(), name_style),
            Span::raw(" ".repeat(width.saturating_sub(used))),
            Span::styled(count, if i == 1 { t.warning() } else { t.muted() }),
            Span::styled(format!(" {}", i + 1), t.border()),
            Span::raw(" "),
        ]);
        if current {
            line = line.style(t.selection());
        }
        lines.push(line);
    }
    lines.push(Line::default());
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        " PROJECTS",
        t.muted().add_modifier(Modifier::BOLD),
    )));
    for (i, w) in data.recent.iter().take(crate::app::PROJECTS).enumerate() {
        let here = w.path == data.root;
        let on = app.zone == Zone::Side && app.side == VIEWS.len() + i;
        let mut line = Line::from(vec![
            if on {
                Span::styled(" █  ", t.accent())
            } else {
                Span::styled("  @ ", if here { t.accent() } else { t.muted() })
            },
            Span::styled(
                fit(&w.name, width.saturating_sub(6)),
                if here { t.primary() } else { t.secondary() },
            ),
            Span::styled(if here { "  here" } else { "" }, t.muted()),
        ]);
        if on {
            line = line.style(t.selection());
        }
        lines.push(line);
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The views on one line, when the sidebar does not fit.
fn tab_line(frame: &mut Frame<'_>, area: Rect, app: &App, views: &Views, t: Theme) {
    let mut spans = vec![Span::styled(" █ ", t.accent())];
    for (i, v) in VIEWS.iter().enumerate() {
        let style = if i == app.view {
            t.selection().patch(t.accent()).add_modifier(Modifier::BOLD)
        } else {
            t.muted()
        };
        spans.push(Span::styled(format!(" {v} "), style));
        spans.push(if i == 1 && !views.attention.is_empty() {
            Span::styled("•", t.warning())
        } else {
            Span::raw(" ")
        });
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)),
        Rect { height: 1, ..area },
    );
}

/// The field on top of the view: the table's filter, or on Home the way to the command bar.
fn field(frame: &mut Frame<'_>, area: Rect, app: &App, sheet: Option<&Sheet>, t: Theme) {
    let active = app.zone == Zone::Tool(0);
    let inner = card(frame, area, Line::default(), active, t);
    let mut spans = vec![Span::styled("⌕  ", t.accent())];
    match sheet {
        Some(s) => {
            let filter = &app.filter[app.view];
            if filter.is_empty() && !active {
                spans.push(Span::styled(
                    format!("Type to filter {}…", s.name.to_lowercase()),
                    t.muted(),
                ));
            } else {
                spans.push(Span::styled(filter.clone(), t.primary()));
                if active {
                    spans.push(Span::styled("▏", t.accent()));
                }
            }
        }
        None => spans.push(Span::styled("Type what you want to get done…", t.muted())),
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), inner);
    let hint = vec![keycap(t, "ctrl-k"), Span::styled(" command", t.muted())];
    frame.render_widget(Paragraph::new(Line::from(hint).right_aligned()), inner);
}

fn sheet_view(
    frame: &mut Frame<'_>,
    area: Rect,
    app: &App,
    scene: &Scene,
    sheet: &Sheet,
    t: Theme,
) {
    let [bar, _, body] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(area);
    // Toolbar: the name and the count, then how the table is grouped and sorted.
    let shown = scene.targets.len();
    let total = sheet.records.len();
    let count = if shown == total {
        format!("{total}")
    } else {
        format!("{shown} of {total}")
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(sheet.name, t.primary().add_modifier(Modifier::BOLD)),
            Span::styled(format!("  {count}"), t.muted()),
        ])),
        bar,
    );
    let chip = |label: &str, value: &str, on: bool| {
        let value_style = if on {
            t.selection().patch(t.accent()).add_modifier(Modifier::BOLD)
        } else {
            t.surface().patch(t.secondary())
        };
        vec![
            Span::styled(format!(" {label} "), t.muted()),
            Span::styled(format!(" {value} "), value_style),
            Span::styled(if on { " ↑" } else { "  " }, t.accent()),
            Span::raw("  "),
        ]
    };
    let mut tools = chip(
        "Group",
        sheet.grouping(app.group[app.view]),
        app.zone == Zone::Tool(1),
    );
    tools.extend(chip(
        "Sort",
        sheet.sorting(app.sort[app.view]),
        app.zone == Zone::Tool(2),
    ));
    frame.render_widget(Paragraph::new(Line::from(tools).right_aligned()), bar);

    let (list, detail) = if body.width >= DETAIL_FROM {
        let [l, _, d] = Layout::horizontal([
            Constraint::Min(1),
            Constraint::Length(2),
            Constraint::Length(DETAIL),
        ])
        .areas(body);
        (l, Some(d))
    } else {
        (body, None)
    };
    table::draw(
        frame,
        list,
        sheet,
        &scene.lines,
        app.selected,
        app.zone == Zone::List,
        t,
    );
    let chosen = crate::sheet::shown(&scene.lines)
        .get(app.selected)
        .and_then(|i| sheet.records.get(*i));
    if let (Some(d), Some(r)) = (detail, chosen) {
        let chosen = match app.zone {
            Zone::Actions(i) => Some(i),
            _ => None,
        };
        properties(frame, d, r, &scene.actions, chosen, t);
    }
}

/// The selected record's properties and actions, like an expanded record.
fn properties(
    frame: &mut Frame<'_>,
    area: Rect,
    r: &Record,
    actions: &[Action],
    chosen: Option<usize>,
    t: Theme,
) {
    let inner = card(
        frame,
        area,
        card_title(t, "Details", None, t.muted()),
        chosen.is_some(),
        t,
    );
    let width = usize::from(inner.width);
    let mut lines = vec![
        Line::from(Span::styled(
            r.title.clone(),
            t.primary().add_modifier(Modifier::BOLD),
        )),
        Line::default(),
    ];
    let long = |label: &str| matches!(label, "About" | "Text" | "Said");
    for (label, cell) in r.fields.iter().filter(|(l, _)| !long(l)) {
        lines.push(Line::from(vec![
            Span::styled(format!("{label:<11}"), t.muted()),
            Span::styled(
                fit(&cell.text, width.saturating_sub(11)),
                table::tone(t, cell.tone),
            ),
        ]));
    }
    for (label, cell) in r.fields.iter().filter(|(l, _)| long(l)) {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled((*label).to_string(), t.muted())));
        lines.push(Line::from(Span::styled(
            cell.text.clone(),
            table::tone(t, cell.tone),
        )));
    }
    if !actions.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            if chosen.is_some() {
                "Actions"
            } else {
                "Actions  →"
            },
            t.muted(),
        )));
        for (i, a) in actions.iter().enumerate() {
            lines.push(action_line(t, a, width, chosen == Some(i)));
        }
    }
    // Keep the chosen action in sight when the list is long.
    let at = chosen.map_or(0, |c| lines.len() - actions.len() + c);
    let offset = (at + 1).saturating_sub(usize::from(inner.height));
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((u16::try_from(offset).unwrap_or(u16::MAX), 0)),
        inner,
    );
}

/// One action: the menhir when chosen, its label, its letter on the right.
fn action_line(t: Theme, a: &Action, width: usize, chosen: bool) -> Line<'static> {
    let label = fit(&a.label, width.saturating_sub(8));
    let fill = " ".repeat(width.saturating_sub(label.chars().count() + 8));
    let line = Line::from(vec![
        cursor(t, chosen),
        Span::styled(
            label,
            if chosen {
                t.primary().add_modifier(Modifier::BOLD)
            } else {
                t.secondary()
            },
        ),
        Span::raw(fill),
        if a.key == ' ' {
            Span::raw("   ")
        } else {
            keycap(t, &a.key.to_string())
        },
        Span::raw("  "),
    ]);
    if chosen {
        line.style(t.selection())
    } else {
        line
    }
}

/// A list over the screen: the actions of a record, or a choice to make.
fn panel(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    actions: &[Action],
    chosen: usize,
    t: Theme,
) {
    let height = u16::try_from(actions.len() + 3)
        .unwrap_or(u16::MAX)
        .min(area.height);
    let width = 56.min(area.width);
    let rect = Rect {
        x: area.x + area.width - width,
        y: area.y + area.height - height,
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(t.accent())
        .title(card_title(t, title, None, t.primary()))
        .padding(Padding::new(1, 1, 1, 0))
        .style(t.surface());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let w = usize::from(inner.width);
    let lines: Vec<Line<'static>> = actions
        .iter()
        .enumerate()
        .map(|(i, a)| action_line(t, a, w, i == chosen))
        .collect();
    let offset = (chosen + 1).saturating_sub(usize::from(inner.height));
    frame.render_widget(
        Paragraph::new(lines).scroll((u16::try_from(offset).unwrap_or(u16::MAX), 0)),
        inner,
    );
}

/// A form over the bottom of the view: a hint, a note's kind, then its fields.
fn form(frame: &mut Frame<'_>, area: Rect, f: &Form, t: Theme) {
    let rows =
        f.fields.len() * 2 + usize::from(f.kind.is_some()) * 2 + usize::from(f.hint.is_some()) * 2;
    let height = u16::try_from(rows + 2).unwrap_or(u16::MAX).min(area.height);
    let rect = Rect {
        y: area.y + area.height - height,
        height,
        ..area
    };
    frame.render_widget(Clear, rect);
    let inner = card(
        frame,
        rect,
        card_title(t, &f.title, None, t.primary()),
        true,
        t,
    );
    let mut lines = Vec::new();
    if let Some(hint) = &f.hint {
        lines.push(Line::from(Span::styled(hint.clone(), t.secondary())));
        lines.push(Line::default());
    }
    if let Some(kind) = f.kind {
        let mut kinds = Vec::new();
        for k in KINDS {
            let style = if k == kind {
                t.selection().patch(t.accent()).add_modifier(Modifier::BOLD)
            } else {
                t.muted()
            };
            kinds.push(Span::styled(format!(" {} ", model::kind_word(k)), style));
            kinds.push(Span::raw(" "));
        }
        lines.push(Line::from(kinds));
        lines.push(Line::default());
    }
    for (i, field) in f.fields.iter().enumerate() {
        let on = i == f.at;
        let value = if field.secret && !field.value.is_empty() {
            format!(
                "{} ({} characters)",
                "•".repeat(field.value.chars().count().min(24)),
                field.value.chars().count()
            )
        } else {
            field.value.clone()
        };
        if f.fields.len() > 1 || f.kind.is_none() {
            lines.push(Line::from(Span::styled(
                field.label.clone(),
                if on { t.accent() } else { t.muted() },
            )));
        }
        lines.push(Line::from(vec![
            Span::styled(if on { "› " } else { "  " }, t.accent()),
            Span::styled(value, if on { t.primary() } else { t.secondary() }),
            Span::styled(if on { "▏" } else { "" }, t.accent()),
        ]));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

/// The command bar, floating in the middle: find anything, do anything.
fn command(frame: &mut Frame<'_>, area: Rect, bar: &Bar, lines: &[BarLine], t: Theme) {
    let width = (area.width * 7 / 10).clamp(MIN_WIDTH - 4, 96);
    let height = u16::try_from(lines.len().max(3) + 7)
        .unwrap_or(u16::MAX)
        .min(area.height.saturating_sub(4));
    let rect = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 3,
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(t.accent())
        .padding(Padding::horizontal(1))
        .style(t.surface());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let [input, rule, list, _, legend] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    let mut spans = vec![Span::styled("› ", t.accent())];
    if let Some(s) = bar.scope {
        spans.push(Span::styled(
            format!(" {} {} ", s.symbol(), s.word()),
            t.selection().patch(t.accent()),
        ));
        spans.push(Span::raw(" "));
    }
    if bar.query.is_empty() && bar.scope.is_none() {
        spans.push(Span::styled("▏", t.accent()));
        spans.push(Span::styled(
            "Search tasks, sessions, memory, or type what you want to get done",
            t.muted(),
        ));
    } else {
        spans.push(Span::styled(bar.query.clone(), t.primary()));
        spans.push(Span::styled("▏", t.accent()));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), input);
    frame.render_widget(
        Paragraph::new(Span::styled(
            "─".repeat(usize::from(rule.width)),
            t.border(),
        )),
        rule,
    );
    let items: Vec<_> = lines.iter().map(|l| item_of_result(t, l)).collect();
    let empty = if bar.scope == Some(Scope::Ask) {
        "Ask anything about your work. koon answers from memory first."
    } else {
        "Nothing to show."
    };
    rows(frame, list, &items, Some(bar.selected), empty, t);
    let mut scopes = Vec::new();
    for s in Scope::ALL {
        let style = if bar.scope == Some(s) {
            t.accent()
        } else {
            t.muted()
        };
        scopes.push(Span::styled(format!("{} {}", s.symbol(), s.word()), style));
        scopes.push(Span::raw("   "));
    }
    frame.render_widget(Paragraph::new(Line::from(scopes)), legend);
    frame.render_widget(
        Paragraph::new(
            Line::from(vec![
                Span::styled("Open ", t.accent().add_modifier(Modifier::BOLD)),
                keycap(t, "↵"),
                Span::styled("  Scope ", t.secondary()),
                keycap(t, "tab"),
            ])
            .right_aligned(),
        ),
        legend,
    );
}

/// The keys, at the bottom: the toast or the mood on the left, what the keys do on the right.
fn keys(frame: &mut Frame<'_>, area: Rect, app: &App, scene: &Scene, views: &Views, t: Theme) {
    frame.render_widget(Block::new().style(t.surface()), area);
    let left = match &app.toast {
        Some(toast) => Line::from(vec![
            Span::styled(" ✓ ", t.success()),
            Span::styled(toast.clone(), t.secondary()),
        ]),
        None => Line::from(vec![
            Span::styled(" ◆ ", t.accent()),
            Span::styled(
                views.mood.words(),
                if views.mood == Mood::Waiting {
                    t.warning()
                } else {
                    t.muted()
                },
            ),
        ]),
    };
    let mut right: Vec<Span<'static>> = Vec::new();
    let mut key = |word: &str, cap: &str, strong: bool| {
        right.push(Span::styled(
            format!("  {word} "),
            if strong {
                t.accent().add_modifier(Modifier::BOLD)
            } else {
                t.secondary()
            },
        ));
        right.push(keycap(t, cap));
    };
    if let Some(f) = &app.form {
        let last = f.at + 1 >= f.fields.len();
        key(if last { "Save" } else { "Next" }, "↵", true);
        if f.kind.is_some() {
            key("Kind", "tab", false);
        } else if f.fields.len() > 1 {
            key("Field", "↑↓", false);
        }
        key("Paste", "cmd-v", false);
        key("Cancel", "esc", false);
    } else if app.picker.is_some() {
        key("Choose", "↵", true);
        key("Back", "←", false);
    } else if app.bar.is_some() {
        key("Open", "↵", true);
        key("Scope", "tab", false);
        key("Close", "esc", false);
    } else {
        match app.zone {
            Zone::Side => {
                key("Open", "→", true);
                key("Views", "↑↓", false);
                key("Quit", "ctrl-q", false);
            }
            Zone::Tool(0) => {
                key("Type to filter", "abc", true);
                key("Group, sort", "→", false);
                key("Back", "↓", false);
            }
            Zone::Tool(_) => {
                key("Next value", "↑", true);
                key("Filter, group, sort", "←→", false);
                key("Back", "↓", false);
            }
            Zone::Actions(i) => {
                if let Some(a) = scene.actions.get(i) {
                    key(&fit(&a.label, 28), "↵", true);
                }
                key("Back", "←", false);
            }
            Zone::List => {
                if let Some(a) = scene.actions.first() {
                    key(&fit(&a.label, 28), "↵", true);
                }
                if !scene.actions.is_empty() {
                    key("All actions", "→", false);
                }
                if !app.filter[app.view].is_empty() {
                    key("Clear filter", "esc", false);
                }
                key("Views", "←", false);
                key("Command", "ctrl-k", false);
            }
        }
    }
    right.push(Span::raw(" "));
    let right = Line::from(right);
    if left.width() + right.width() < usize::from(area.width) {
        frame.render_widget(Paragraph::new(left), area);
    }
    frame.render_widget(Paragraph::new(right.right_aligned()), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bar::entries;
    use crate::model::{build, tests::data};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;

    fn screen(app: &App, w: u16, h: u16, color: bool) -> (String, ratatui::buffer::Buffer) {
        let d = data();
        let v = build(&d, &[], app.focus);
        let e = entries(&d, &v);
        let scene = Scene::new(app, &d, &v);
        let lines = app.results(&e, Some(1));
        let mut term = match Terminal::new(TestBackend::new(w, h)) {
            Ok(t) => t,
            Err(err) => match err {},
        };
        let _ = term.draw(|f| draw(f, app, &d, &v, &scene, &lines, Theme { color }));
        let buf = term.backend().buffer().clone();
        let text = buf.content().iter().map(|c| c.symbol()).collect::<String>();
        (text, buf)
    }

    #[test]
    fn home_shows_the_task_to_resume_and_the_sidebar() {
        let (text, _) = screen(&App::default(), 160, 40, true);
        assert!(text.contains("Implement session recovery"));
        assert!(text.contains("Inbox") && text.contains("Activity"));
    }

    #[test]
    fn tasks_is_a_table_with_its_toolbar_and_properties() {
        let app = App {
            view: 2,
            ..App::default()
        };
        let (text, _) = screen(&app, 180, 40, true);
        assert!(text.contains("TITLE") && text.contains("STATUS"));
        assert!(text.contains("Group") && text.contains("Sort"));
        assert!(text.contains("Details") && text.contains("Actions"));
    }

    #[test]
    fn every_view_renders_at_every_size_with_every_overlay() {
        for view in 0..7 {
            for (w, h) in [(30, 8), (50, 16), (80, 24), (120, 40), (250, 60)] {
                let mut app = App {
                    view,
                    ..App::default()
                };
                screen(&app, w, h, true);
                app.zone = Zone::Actions(0);
                screen(&app, w, h, true);
                app.zone = Zone::Tool(1);
                screen(&app, w, h, true);
                app.zone = Zone::Side;
                app.form = Some(crate::app::Form::note(
                    Some(1),
                    koon::store::NoteKind::Decision,
                ));
                screen(&app, w, h, true);
                app.form = Some(crate::app::Form::connect(
                    koon::trackers::Provider::Jira,
                    &[],
                ));
                screen(&app, w, h, true);
                app.form = None;
                app.zone = Zone::List;
                app.open_bar(Some(Scope::Tasks));
                screen(&app, w, h, true);
            }
        }
    }

    #[test]
    fn no_color_paints_no_colour() {
        let (_, buf) = screen(&App::default(), 120, 30, false);
        assert!(
            buf.content()
                .iter()
                .all(|c| c.fg == Color::Reset && c.bg == Color::Reset)
        );
    }

    #[test]
    fn the_command_bar_shows_its_scopes_and_results() {
        let mut app = App::default();
        app.open_bar(None);
        let (text, _) = screen(&app, 140, 40, true);
        assert!(text.contains("# tasks") && text.contains("? ask"));
        assert!(text.contains("Resume work"));
    }
}
