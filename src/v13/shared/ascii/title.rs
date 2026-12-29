//! The title over a text drawing: `measureTextTitle`, `centredTitleLines` and `finish` of
//! `packages/shared/src/ascii/diagram.ts`.

use super::diagram::{text_of, trimmed};
use crate::v13::core::ascii::{cell_width, graphemes, Canvas};
use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::core::text::{
    label_source, layout_label, FontKey, InlineSpans, LabelOptions, LabelSource, MeasuredLabel,
    Measurer,
};
use crate::Result;

/// Whether `markdownAlwaysOn` reads every label as Markdown.
pub(crate) fn markdown_always(config: &Map) -> bool {
    matches!(config.at("markdownAlwaysOn"), Some(Value::Bool(true)))
}

/// A label's source laid out in cells, whatever the font.
pub(crate) fn cell_label(
    source: &LabelSource,
    max: f64,
    inline: Option<&InlineSpans>,
) -> MeasuredLabel {
    let font = FontKey {
        family: String::new(),
        size: 1.0,
        weight: 400.0,
    };
    let options = LabelOptions {
        markup: source.markup,
        inline,
        ..LabelOptions::default()
    };
    layout_label(&source.text, &font, max, &Measurer::cells(), options)
}

/// `prepareTextTitle`: the title's lines as the drawing shows them, or `None` for a blank one.
pub(crate) fn text_title(title: Option<&str>, ctx: &RenderContext<'_>) -> Option<MeasuredLabel> {
    let text = js_trim(title?);
    if text.is_empty() {
        return None;
    }
    let source = label_source(text, false, markdown_always(ctx.config));
    Some(cell_label(&source, f64::INFINITY, None))
}

/// `wrapTitle`: at white space, or after a zero-width space, which stays in the line.
fn wrap_title(text: &str, width: i64) -> Vec<String> {
    if cell_width(text) <= width {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    let mut space = false;
    for word in words(text) {
        if js_trim(word).is_empty() {
            space |= !line.is_empty();
            continue;
        }
        let cells = cell_width(word);
        if used > 0 && used + i64::from(space) + cells > width {
            lines.push(std::mem::take(&mut line));
            used = 0;
            space = false;
        }
        if std::mem::take(&mut space) {
            line.push(' ');
            used += 1;
        }
        line.push_str(word);
        used += cells;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// `/\s+|[^\s\u200b]+\u200b?|\u200b/gu`.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let end = if is_js_space(first) {
            rest.find(|c| !is_js_space(c)).unwrap_or(rest.len())
        } else {
            match rest.find(|c| is_js_space(c) || c == '\u{200b}') {
                Some(i) if rest[i..].starts_with('\u{200b}') => i + '\u{200b}'.len_utf8(),
                Some(i) => i,
                None => rest.len(),
            }
        };
        let (word, tail) = rest.split_at(end);
        rest = tail;
        Some(word)
    })
}

/// `titleRow`: a title line without the marks that have no cell to join and its trailing
/// spaces, and its width before that trim.
fn title_row(line: &str) -> (String, i64) {
    let mut text = String::new();
    let mut cells = 0;
    let mut end = 0;
    for (g, w) in graphemes(line) {
        if cells == 0 && w == 0 && g != "\u{200b}" {
            continue;
        }
        text.push_str(g);
        cells += w;
        if g != " " {
            end = text.len();
        }
    }
    text.truncate(end);
    (text, cells)
}

/// `centredTitleLines`: title lines, wrapped to the wider of `width` and `max_width` when the
/// latter is given, each centred over `width` cells.
pub(crate) fn centred_title_lines<S: AsRef<str>>(
    raw: &[S],
    width: i64,
    max_width: Option<i64>,
) -> Vec<String> {
    let wrapped = raw.iter().flat_map(|line| match max_width {
        None => vec![line.as_ref().to_string()],
        Some(max) => wrap_title(line.as_ref(), width.max(max)),
    });
    let mut rows: Vec<String> = Vec::new();
    for (i, line) in wrapped.enumerate() {
        let (text, cells) = title_row(&line);
        if text.is_empty() && cells == 0 {
            continue;
        }
        let start = if text.is_empty() || cells == 0 {
            0
        } else {
            (width - cells).div_euclid(2).max(0)
        };
        rows.resize(i, String::new());
        rows.push(" ".repeat(start as usize) + &text);
    }
    if rows.is_empty() {
        rows.push(String::new());
    }
    rows
}

/// The widest of `lines`.
pub(crate) fn widest<S: AsRef<str>>(lines: &[S]) -> i64 {
    lines
        .iter()
        .map(|l| cell_width(l.as_ref()))
        .max()
        .unwrap_or(0)
}

/// `textHeading`: the title's lines centred over `body`.
pub(crate) fn text_heading(
    title: Option<&MeasuredLabel>,
    body: &[String],
    max_width: Option<i64>,
) -> Vec<String> {
    let Some(title) = title else {
        return Vec::new();
    };
    let lines: Vec<String> = (0..title.lines.len())
        .map(|i| text_of(title, i))
        .filter(|l| !l.is_empty())
        .collect();
    centred_title_lines(&lines, widest(body), max_width)
}

/// `finish`: the drawing without its empty margin, the title centred over it.
pub(crate) fn finish(
    canvas: &Canvas,
    title: Option<&MeasuredLabel>,
    max_width: Option<i64>,
) -> Result<String> {
    let body = trimmed(canvas.lines()?);
    let mut lines = text_heading(title, &body, max_width);
    lines.extend(body);
    Ok(lines.join("\n"))
}
