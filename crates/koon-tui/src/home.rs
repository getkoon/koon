//! Home: the work to resume on top; below, what needs you, what runs, and what changed
//! while you were away, each in a card shown only when it holds something.
//! The cursor walks the cards in the order of `model::sections(views, 0)`.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::model::{self, Resume, Views};
use crate::theme::Theme;
use crate::widgets::{Item, card, card_title, cursor, fit, item_of_row, rows};

/// From this width on, Needs you and Agents at work stand side by side.
const SIDE_BY_SIDE: u16 = 100;

/// A card of rows on Home, with where its rows start in the cursor's order.
struct Group {
    title: &'static str,
    tone: Style,
    items: Vec<Item>,
    start: usize,
}

impl Group {
    /// Rows plus the frame; a card is as tall as what it holds.
    fn height(&self) -> u16 {
        u16::try_from(self.items.len() + 2).unwrap_or(u16::MAX)
    }

    fn draw(&self, frame: &mut Frame<'_>, area: Rect, selected: usize, t: Theme) {
        let local = (selected >= self.start && selected < self.start + self.items.len())
            .then(|| selected - self.start);
        let inner = card(
            frame,
            area,
            card_title(t, self.title, Some(self.items.len()), self.tone),
            local.is_some(),
            t,
        );
        rows(frame, inner, &self.items, local, "", t);
    }
}

/// The cards below Resume, in the cursor's order. Empty ones are left out: Home shows
/// what there is, never a zero.
fn groups(views: &Views, t: Theme) -> Vec<Group> {
    let mut at = 0;
    let mut out = Vec::new();
    for (title, rs) in model::sections(views, 0) {
        let start = at;
        at += rs.len();
        let (title, tone) = match title {
            "Resume" => continue,
            "Needs you" => ("! Needs you", t.warning()),
            "Agents at work" => ("● Agents at work", t.accent()),
            _ => ("◇ While you were away", t.info()),
        };
        out.push(Group {
            title,
            tone,
            items: rs.iter().map(|r| item_of_row(t, r)).collect(),
            start,
        });
    }
    out
}

/// The part of `area` from `y` down, `height` tall at most.
fn band(area: Rect, y: u16, height: u16) -> Option<Rect> {
    let bottom = area.y + area.height;
    (y + 2 < bottom).then(|| Rect {
        y,
        height: height.min(bottom - y),
        ..area
    })
}

pub fn draw(frame: &mut Frame<'_>, area: Rect, selected: usize, views: &Views, t: Theme) {
    let resume_height = views
        .resume
        .as_ref()
        .map_or(4, |r| if r.next.is_some() { 7 } else { 6 });
    let top = Rect {
        height: resume_height.min(area.height),
        ..area
    };
    resume(
        frame,
        top,
        views.resume.as_ref(),
        selected == 0 && views.resume.is_some(),
        t,
    );

    let groups = groups(views, t);
    let (pair, rest): (Vec<&Group>, Vec<&Group>) = groups
        .iter()
        .partition(|g| !g.title.contains("While you were away"));
    let mut y = top.y + top.height + 1;
    if let [a, b] = pair.as_slice()
        && area.width >= SIDE_BY_SIDE
    {
        let height = a.height().max(b.height());
        if let Some(row) = band(area, y, height) {
            let [l, _, r] = Layout::horizontal([
                Constraint::Percentage(50),
                Constraint::Length(1),
                Constraint::Min(1),
            ])
            .areas(row);
            a.draw(frame, l, selected, t);
            b.draw(frame, r, selected, t);
            y += height + 1;
        }
    } else {
        for g in &pair {
            if let Some(row) = band(area, y, g.height()) {
                g.draw(frame, row, selected, t);
                y += g.height() + 1;
            }
        }
    }
    for g in rest {
        if let Some(row) = band(area, y, g.height()) {
            g.draw(frame, row, selected, t);
            y += g.height() + 1;
        }
    }
}

fn resume(frame: &mut Frame<'_>, area: Rect, r: Option<&Resume>, selected: bool, t: Theme) {
    let inner = card(
        frame,
        area,
        card_title(t, "Resume", None, t.primary()),
        selected,
        t,
    );
    let Some(r) = r else {
        frame.render_widget(
            Paragraph::new(vec![Line::from(vec![
                Span::raw("   "),
                Span::styled(
                    "Nothing in progress. Press / and say what you want to get done.",
                    t.muted(),
                ),
            ])]),
            inner,
        );
        return;
    };
    let width = usize::from(inner.width).saturating_sub(4);
    let mut lines = vec![
        Line::from(vec![
            cursor(t, selected),
            Span::styled(
                fit(&r.title, width),
                t.primary().add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::raw("   "),
            Span::styled(
                format!(
                    "{} · {} · {}",
                    r.key,
                    r.branch.as_deref().unwrap_or("no branch"),
                    r.agent.as_deref().unwrap_or("no session yet")
                ),
                t.muted(),
            ),
        ]),
    ];
    if let Some(next) = &r.next {
        lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled("Next  ", t.accent()),
            Span::styled(fit(next, width.saturating_sub(6)), t.secondary()),
        ]));
    }
    let mut chips = vec![Span::raw("   ")];
    chips.push(Span::styled(
        format!(
            " {} decision{} ",
            r.decisions,
            if r.decisions == 1 { "" } else { "s" }
        ),
        t.selection().patch(t.secondary()),
    ));
    if let Some((label, passed)) = &r.proof {
        chips.push(Span::raw(" "));
        let (sym, tone) = if *passed {
            ("✓", t.success())
        } else {
            ("×", t.error())
        };
        chips.push(Span::styled(
            format!(" {sym} {} ", fit(label, 30)),
            t.selection().patch(tone),
        ));
    }
    lines.push(Line::default());
    lines.push(Line::from(chips));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);

    let action = match (&r.session, &r.agent) {
        (Some(_), Some(agent)) => format!("Resume with {agent}"),
        _ => "Start Claude".to_string(),
    };
    let last = Rect {
        y: inner.y + inner.height.saturating_sub(1),
        height: 1,
        ..inner
    };
    frame.render_widget(
        Paragraph::new(
            Line::from(vec![
                Span::styled(
                    format!("{action} "),
                    if selected { t.accent() } else { t.secondary() }.add_modifier(Modifier::BOLD),
                ),
                Span::styled(" ↵ ", t.selection().patch(t.primary())),
            ])
            .right_aligned(),
        ),
        last,
    );
}
