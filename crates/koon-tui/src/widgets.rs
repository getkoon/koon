//! The pieces every screen is made of: cards, one-line rows, the menhir.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Padding, Paragraph};

use crate::app::Line as BarLine;
use crate::model::{Mark, Row};
use crate::theme::Theme;

/// The menhir, koon's mark, three rows tall: a standing stone, rounded on top, wider at its foot.
pub const MENHIR: [&str; 3] = ["▗█▖", "▐█▙", "███"];

/// The cursor: the stone standing upright on one row, an I. It stands before whatever
/// is selected.
pub const CURSOR: &str = "█";

/// One row of a list, whatever it comes from: a view's row or a result of the bar.
pub struct Item {
    pub icon: Span<'static>,
    pub title: String,
    pub detail: String,
    pub right: String,
    pub right_style: Style,
}

pub fn mark(t: Theme, m: Mark) -> Span<'static> {
    let (glyph, style) = match m {
        Mark::Working => ("●", t.accent()),
        Mark::Waiting => ("!", t.warning()),
        Mark::Done => ("✓", t.success()),
        Mark::Failed => ("×", t.error()),
        Mark::Memory => ("◇", t.info()),
        Mark::Trace => ("·", t.muted()),
        Mark::Idle => ("○", t.muted()),
    };
    Span::styled(glyph, style)
}

pub fn item_of_row(t: Theme, r: &Row) -> Item {
    Item {
        icon: mark(t, r.mark),
        title: r.title.clone(),
        detail: r.detail.clone(),
        right: r.right.clone(),
        right_style: match r.mark {
            Mark::Waiting => t.warning(),
            Mark::Failed => t.error(),
            _ => t.muted(),
        },
    }
}

pub fn item_of_result(t: Theme, l: &BarLine) -> Item {
    let (icon, style) = if l.answer {
        ('?', t.info())
    } else {
        (l.entry.scope.symbol(), t.accent())
    };
    Item {
        icon: Span::styled(icon.to_string(), style),
        title: l.entry.title.clone(),
        detail: l.entry.detail.clone(),
        right: if l.answer {
            "From memory".to_string()
        } else {
            l.entry.kind.to_string()
        },
        right_style: t.muted(),
    }
}

/// `s` cut to `max` columns, with an ellipsis when it was longer.
pub fn fit(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// The menhir before the selected line, blank space before the others.
pub fn cursor(t: Theme, selected: bool) -> Span<'static> {
    if selected {
        Span::styled(format!(" {CURSOR} "), t.accent())
    } else {
        Span::raw("   ")
    }
}

/// One row on one line: cursor, icon, title, detail, and the accessory on the right.
pub fn item_line(t: Theme, it: &Item, width: usize, selected: bool) -> Line<'static> {
    const LEAD: usize = 5;
    let right = fit(&it.right, width / 3);
    let room = width.saturating_sub(LEAD + right.chars().count() + 3);
    let title = fit(&it.title, room);
    let left = room.saturating_sub(title.chars().count() + 2);
    let detail = if left >= 8 {
        fit(&it.detail, left)
    } else {
        String::new()
    };
    let used =
        LEAD + title.chars().count() + 2 + detail.chars().count() + right.chars().count() + 1;
    let title_style = if selected {
        t.primary().add_modifier(Modifier::BOLD)
    } else {
        t.primary()
    };
    let line = Line::from(vec![
        cursor(t, selected),
        it.icon.clone(),
        Span::raw(" "),
        Span::styled(title, title_style),
        Span::raw("  "),
        Span::styled(detail, t.muted()),
        Span::raw(" ".repeat(width.saturating_sub(used))),
        Span::styled(right, it.right_style),
        Span::raw(" "),
    ]);
    if selected {
        line.style(t.selection())
    } else {
        line
    }
}

/// A card: a rounded frame on the surface, lavender when it holds the cursor.
/// Returns the inside, with one column of air on each side.
pub fn card(
    frame: &mut Frame<'_>,
    area: Rect,
    title: Line<'static>,
    active: bool,
    t: Theme,
) -> Rect {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(if active { t.accent() } else { t.border() })
        .title(title)
        .padding(Padding::horizontal(1))
        .style(t.surface());
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

/// A card's title: a word, and a count when there is one.
pub fn card_title(t: Theme, word: &str, count: Option<usize>, tone: Style) -> Line<'static> {
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(word.to_string(), tone.add_modifier(Modifier::BOLD)),
    ];
    if let Some(n) = count {
        spans.push(Span::styled(format!("  {n}"), t.muted()));
    }
    spans.push(Span::raw(" "));
    Line::from(spans)
}

/// Rows in an area, the selected one kept in sight; a quiet sentence when there are none.
pub fn rows(
    frame: &mut Frame<'_>,
    area: Rect,
    items: &[Item],
    selected: Option<usize>,
    empty: &str,
    t: Theme,
) {
    if items.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw("   "),
                Span::styled(empty.to_string(), t.muted()),
            ])),
            area,
        );
        return;
    }
    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = items
        .iter()
        .enumerate()
        .map(|(i, it)| item_line(t, it, width, selected == Some(i)))
        .collect();
    let offset = selected.map_or(0, |s| (s + 1).saturating_sub(usize::from(area.height)));
    frame.render_widget(
        Paragraph::new(lines).scroll((u16::try_from(offset).unwrap_or(u16::MAX), 0)),
        area,
    );
}

pub fn keycap(t: Theme, key: &str) -> Span<'static> {
    Span::styled(format!(" {key} "), t.selection().patch(t.secondary()))
}
