//! Lines cut, kept and wrapped in cells: `src/ascii/text.ts`.

use super::super::layout::Placed;
use crate::v13::core::ascii::{cell_width, graphemes};
use crate::v13::core::svg::style::is_js_space;
use crate::v13::shared::ascii::text_of;

/// `Written`: a text and its first cell.
pub(super) struct Written {
    pub x: i64,
    pub y: i64,
    pub text: String,
}

/// `linesOf`.
pub(super) fn lines_of(label: Option<&Placed>) -> Vec<String> {
    label.map_or_else(Vec::new, |l| {
        (0..l.text.lines.len())
            .map(|i| text_of(&l.text, i))
            .collect()
    })
}

/// `cut`: `text` in at most `width` cells; `force` puts the ellipsis on a text that fits.
pub(super) fn cut(text: &str, width: i64, ellipsis: &str, force: bool) -> String {
    if width <= 0 {
        return String::new();
    }
    if !force && cell_width(text) <= width {
        return text.to_string();
    }
    let mark = cell_width(ellipsis);
    let marked = mark <= width;
    let room = if marked { width - mark } else { width };
    let mut out = String::new();
    let mut used = 0;
    for (g, w) in graphemes(text) {
        if used + w > room {
            break;
        }
        out.push_str(g);
        used += w;
    }
    if marked {
        out.truncate(out.trim_end_matches(is_js_space).len());
        out.push_str(ellipsis);
    }
    out
}

/// `fit`: the first `rows` lines, the last with an ellipsis when some are left out.
pub(super) fn fit(mut lines: Vec<String>, rows: i64, width: i64, ellipsis: &str) -> Vec<String> {
    let rows = rows.max(0) as usize;
    if lines.len() > rows {
        lines.truncate(rows);
        if let Some(last) = lines.last_mut() {
            *last = cut(last, width, ellipsis, true);
        }
    }
    lines
}

/// `wrapped`: the lines wrapped at `width` cells, longer words cut.
pub(super) fn wrapped(lines: &[String], width: i64, ellipsis: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let mut row = String::new();
        for word in line.split(is_js_space).filter(|w| !w.is_empty()) {
            let next = if row.is_empty() {
                word.to_string()
            } else {
                format!("{row} {word}")
            };
            if cell_width(&next) > width {
                if !row.is_empty() {
                    out.push(row);
                }
                row = cut(word, width, ellipsis, false);
            } else {
                row = next;
            }
        }
        out.push(row);
    }
    out
}
