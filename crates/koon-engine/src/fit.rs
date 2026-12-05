//! Text cut to a number of terminal cells without losing its meaning: titles keep their
//! start, paths their end (the part that names them), ids both ends. Widths are cells,
//! not characters (an emoji or a CJK character takes two), and a cut never falls
//! inside a grapheme (an accent, a flag, a family emoji stay whole).

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const ELLIPSIS: &str = "…";

/// Cells `text` takes on a terminal.
pub fn width(text: &str) -> usize {
    text.width()
}

/// Keeps the start (titles, sentences): `Rate-limit /v1/or…`.
pub fn start(text: &str, cells: usize) -> String {
    if width(text) <= cells {
        return text.to_string();
    }
    format!("{}{ELLIPSIS}", head(text, cells.saturating_sub(1)))
}

/// Keeps the end (paths): `…/repo/src/file.rs`.
pub fn end(text: &str, cells: usize) -> String {
    if width(text) <= cells {
        return text.to_string();
    }
    format!("{ELLIPSIS}{}", tail(text, cells.saturating_sub(1)))
}

/// Keeps both ends (ids, branch names): `feat/rate…-bucket`.
pub fn middle(text: &str, cells: usize) -> String {
    if width(text) <= cells {
        return text.to_string();
    }
    let room = cells.saturating_sub(1);
    let left = head(text, room.div_ceil(2));
    let right = tail(text, room - width(&left));
    format!("{left}{ELLIPSIS}{right}")
}

/// The first graphemes of `text` that fit in `cells`, without an ellipsis (a terminal
/// line is cut, never reflowed).
pub fn head(text: &str, cells: usize) -> String {
    let mut used = 0;
    text.graphemes(true)
        .take_while(|g| {
            used += width(g);
            used <= cells
        })
        .collect()
}

/// The last graphemes of `text` that fit in `cells`.
fn tail(text: &str, cells: usize) -> String {
    let mut used = 0;
    let mut kept: Vec<&str> = text
        .graphemes(true)
        .rev()
        .take_while(|g| {
            used += width(g);
            used <= cells
        })
        .collect();
    kept.reverse();
    kept.concat()
}

/// Exactly `cells` wide: cut at its end, or filled with spaces (a column).
pub fn pad(text: &str, cells: usize) -> String {
    let cut = start(text, cells);
    let fill = cells.saturating_sub(width(&cut));
    format!("{cut}{}", " ".repeat(fill))
}

/// Between the parts of a notice: the last part says what to do.
const PART: &str = " · ";

/// A notice in `cells`: its last part (after ` · `, what to do) stays whole when it
/// fits, and what comes before is cut instead.
pub fn keep_last(text: &str, cells: usize) -> String {
    match text.rsplit_once(PART) {
        Some((before, last)) if width(text) > cells && width(last) + 4 < cells => {
            let room = cells - width(last) - width(PART);
            format!("{}{PART}{last}", start(before, room))
        }
        _ => start(text, cells),
    }
}

/// One line: line breaks and runs of spaces become one space, then cut at the end.
pub fn line(text: &str, cells: usize) -> String {
    start(
        &text.split_whitespace().collect::<Vec<_>>().join(" "),
        cells,
    )
}

#[cfg(test)]
mod tests {
    use super::{end, keep_last, line, middle, pad, start, width};

    #[test]
    fn text_that_fits_is_left_alone() {
        assert_eq!(start("koon", 4), "koon");
        assert_eq!(end("~/code/koon", 20), "~/code/koon");
        assert_eq!(middle("S-42", 4), "S-42");
    }

    #[test]
    fn titles_keep_their_start() {
        assert_eq!(start("Rate-limit /v1/orders", 12), "Rate-limit …");
        assert_eq!(width(&start("Rate-limit /v1/orders", 12)), 12);
    }

    #[test]
    fn paths_keep_their_end() {
        assert_eq!(
            end("~/Documents/workspace/repo/src/file.rs", 18),
            "…/repo/src/file.rs"
        );
        assert_eq!(end("~/Documents/workspace/project", 10), "…e/project");
    }

    #[test]
    fn ids_keep_both_ends() {
        assert_eq!(
            middle("0b6f1c2e-9a7d-4c1e-8f00-12ab34cd56ef", 13),
            "0b6f1c…cd56ef"
        );
        assert_eq!(
            middle("feat/rate-limit-token-bucket", 15),
            "feat/ra…-bucket"
        );
    }

    #[test]
    fn wide_characters_count_two_cells_and_are_never_split() {
        // Each of these takes two cells: five of them are ten cells.
        let wide = "数据库迁移";
        assert_eq!(width(wide), 10);
        assert_eq!(
            start(wide, 6),
            "数据…",
            "5 cells for text: two characters, not 2.5"
        );
        assert_eq!(width(&start(wide, 6)), 5);
        assert_eq!(end("🚀🚀🚀 ship", 8), "…🚀 ship");
    }

    #[test]
    fn a_cut_never_falls_inside_a_grapheme() {
        // A family emoji is one grapheme of several code points; an accent can be two.
        let family = "👨‍👩‍👧 trip";
        assert_eq!(start(family, 3), "👨‍👩‍👧…");
        let accent = "Cafe\u{301} au lait";
        assert_eq!(start(accent, 5), "Cafe\u{301}…");
        assert_eq!(middle("🇫🇷🇫🇷🇫🇷🇫🇷", 5), "🇫🇷…🇫🇷");
    }

    #[test]
    fn a_column_is_as_wide_in_cells_whatever_its_characters() {
        for text in ["catalog", "数据库迁移服务", "🚀 deploy", "Cafe\u{301}", ""] {
            assert_eq!(width(&pad(text, 8)), 8, "{text:?}");
        }
        assert_eq!(pad("数据库迁移服务", 8), "数据库… ");
    }

    #[test]
    fn a_notice_keeps_what_to_do_and_cuts_the_cause() {
        let text = "Git status failed: fatal: index file smaller than expected · run git status";
        assert_eq!(
            keep_last(text, 50),
            "Git status failed: fatal: index … · run git status"
        );
        assert_eq!(width(&keep_last(text, 50)), 50);
        assert_eq!(keep_last(text, 200), text);
        // When even the last part does not fit, the whole is cut at its end.
        assert_eq!(keep_last(text, 12), "Git status …");
    }

    #[test]
    fn a_line_has_no_breaks() {
        assert_eq!(line("first\n  second   third", 12), "first secon…");
    }
}
