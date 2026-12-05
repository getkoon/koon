//! A sheet drawn as a table: a header, group headers, one line per record, the menhir
//! before the selected one, the selection kept in sight.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::sheet::{Column, Line as SheetLine, Sheet, Tone};
use crate::theme::Theme;
use crate::widgets::{cursor, fit};

/// Space between two columns.
const GAP: usize = 2;
/// The cursor's place before the first column.
const LEAD: usize = 3;

pub fn tone(t: Theme, tone: Tone) -> Style {
    match tone {
        Tone::Primary => t.primary(),
        Tone::Secondary => t.secondary(),
        Tone::Muted => t.muted(),
        Tone::Accent => t.accent(),
        Tone::Warning => t.warning(),
        Tone::Success => t.success(),
        Tone::Error => t.error(),
        Tone::Info => t.info(),
    }
}

/// The width of each column: fixed ones as asked, flexible ones share the rest.
/// Columns that do not fit, from the right, are dropped (width 0).
fn widths(columns: &[Column], total: usize) -> Vec<usize> {
    let mut keep = columns.len();
    loop {
        let fixed: usize = columns[..keep]
            .iter()
            .map(|c| usize::from(c.width))
            .sum::<usize>()
            + GAP * keep.saturating_sub(1)
            + LEAD;
        let flex = columns[..keep].iter().filter(|c| c.width == 0).count();
        let left = total.saturating_sub(fixed);
        if keep <= 2 || left >= 14 * flex.max(1) {
            let share = left.checked_div(flex).unwrap_or(0);
            return columns
                .iter()
                .enumerate()
                .map(|(i, c)| match (i < keep, c.width) {
                    (false, _) => 0,
                    (true, 0) => share,
                    (true, w) => usize::from(w),
                })
                .collect();
        }
        keep -= 1;
    }
}

fn pad(text: &str, width: usize, right: bool) -> String {
    let text = fit(text, width);
    let fill = " ".repeat(width.saturating_sub(text.chars().count()));
    if right {
        format!("{fill}{text}")
    } else {
        format!("{text}{fill}")
    }
}

pub fn draw(
    frame: &mut Frame<'_>,
    area: Rect,
    sheet: &Sheet,
    lines: &[SheetLine],
    selected: usize,
    focused: bool,
    t: Theme,
) {
    let total = usize::from(area.width);
    let widths = widths(&sheet.columns, total);
    let mut header = vec![Span::raw(" ".repeat(LEAD))];
    for (c, w) in sheet.columns.iter().zip(&widths) {
        if *w == 0 {
            continue;
        }
        header.push(Span::styled(
            pad(c.name, *w, c.right),
            t.muted().add_modifier(Modifier::BOLD),
        ));
        header.push(Span::raw(" ".repeat(GAP)));
    }
    frame.render_widget(
        Paragraph::new(Line::from(header)),
        Rect { height: 1, ..area },
    );
    if area.height < 3 {
        return;
    }
    frame.render_widget(
        Paragraph::new(Span::styled("─".repeat(total), t.border())),
        Rect {
            y: area.y + 1,
            height: 1,
            ..area
        },
    );
    let body = Rect {
        y: area.y + 2,
        height: area.height - 2,
        ..area
    };
    if lines.is_empty() {
        let at = Rect {
            y: body.y + body.height / 3,
            height: 1,
            ..body
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(sheet.empty, t.muted())).centered()),
            at,
        );
        return;
    }

    let mut out = Vec::new();
    let mut index = 0;
    let mut at = 0;
    for line in lines {
        match line {
            SheetLine::Group { label, count } => {
                if !out.is_empty() {
                    out.push(Line::default());
                }
                out.push(Line::from(vec![
                    Span::styled(" ▾ ", t.muted()),
                    Span::styled(label.clone(), t.secondary().add_modifier(Modifier::BOLD)),
                    Span::styled(format!("  {count}"), t.muted()),
                ]));
            }
            SheetLine::Record(i) => {
                let record = &sheet.records[*i];
                let chosen = index == selected;
                if chosen {
                    at = out.len();
                }
                let mut spans = vec![cursor(t, chosen && focused)];
                for (n, ((c, w), cell)) in sheet
                    .columns
                    .iter()
                    .zip(&widths)
                    .zip(&record.cells)
                    .enumerate()
                {
                    if *w == 0 {
                        continue;
                    }
                    let mut style = tone(t, cell.tone);
                    if chosen && n == 1 {
                        style = style.add_modifier(Modifier::BOLD);
                    }
                    spans.push(Span::styled(pad(&cell.text, *w, c.right), style));
                    spans.push(Span::raw(" ".repeat(GAP)));
                }
                let used: usize = spans.iter().map(Span::width).sum();
                spans.push(Span::raw(" ".repeat(total.saturating_sub(used))));
                let row = Line::from(spans);
                out.push(if chosen {
                    row.style(t.selection())
                } else {
                    row
                });
                index += 1;
            }
        }
    }
    let offset = (at + 1).saturating_sub(usize::from(body.height));
    frame.render_widget(
        Paragraph::new(out).scroll((u16::try_from(offset).unwrap_or(u16::MAX), 0)),
        body,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flexible_columns_share_the_rest_and_narrow_tables_drop_columns() {
        let cols = [
            Column {
                name: "ID",
                width: 6,
                right: false,
            },
            Column {
                name: "TITLE",
                width: 0,
                right: false,
            },
            Column {
                name: "UPDATED",
                width: 9,
                right: true,
            },
        ];
        let wide = widths(&cols, 100);
        assert_eq!(wide[0], 6);
        assert_eq!(wide[2], 9);
        assert!(wide[1] > 60);
        let narrow = widths(&cols, 30);
        assert_eq!(narrow[2], 0, "the last column goes first");
    }
}
