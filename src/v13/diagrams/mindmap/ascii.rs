//! The mindmap's text output, `src/ascii.ts`: its nodes a tree outline.

use super::{layout, MindmapModel};
use crate::v13::core::ascii::{cell_width, CellBudget};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::is_js_space;
use crate::v13::core::text::MeasuredLabel;
use crate::v13::shared::ascii::outline::outline_rows;
use crate::v13::shared::ascii::{ascii_bullet, centred_title_lines, text_of, text_title};
use crate::Result;

/// A line of the outline: its connectors, its label's indent and its text.
struct Row<'a> {
    prefix: &'a str,
    indent: usize,
    text: String,
}

/// Gives `visit` each line, until it returns `false`.
fn rows(
    model: &MindmapModel,
    labels: &[MeasuredLabel],
    ctx: &RenderContext<'_>,
    narrow: bool,
    mut visit: impl FnMut(Row<'_>) -> Result<bool>,
) -> Result<()> {
    let roots: &[usize] = if model.nodes.is_empty() { &[] } else { &[0] };
    let children = |i: usize| model.nodes[i].children.clone();
    // `None` stops the walk without an error.
    let walk = outline_rows(roots, children, !ctx.ascii.ascii, narrow, |row| {
        let mut give = |prefix: &str, indent, text| match visit(Row {
            prefix,
            indent,
            text,
        }) {
            Ok(true) => Ok(()),
            Ok(false) => Err(None),
            Err(e) => Err(Some(e)),
        };
        if ctx.ascii.roomy && !row.above.is_empty() {
            give(&row.above, 0, String::new())?;
        }
        let label = &labels[row.node];
        for i in 0..label.lines.len().max(1) {
            let prefix = if i == 0 {
                &row.prefix
            } else {
                &row.continuation
            };
            let indent = label.indents.get(i).copied().unwrap_or(0.0) as usize;
            let text = text_of(label, i);
            let text = if ctx.ascii.ascii && label.left {
                ascii_bullet(&text)
            } else {
                text
            };
            give(prefix, indent, text)?;
        }
        Ok(())
    });
    match walk {
        Err(Some(e)) => Err(e),
        _ => Ok(()),
    }
}

/// The widest line, or the first width past `stop`.
fn width_of(
    model: &MindmapModel,
    labels: &[MeasuredLabel],
    ctx: &RenderContext<'_>,
    narrow: bool,
    stop: i64,
) -> Result<i64> {
    let probe = CellBudget::new(ctx.limits.max_layout_work);
    let mut width = 0;
    rows(model, labels, ctx, narrow, |row| {
        let prefix = row.prefix.chars().count();
        let counted = if narrow || ctx.ascii.max_width.is_none() {
            prefix
        } else {
            prefix.div_ceil(2)
        };
        let cells = cell_width(&row.text) as usize;
        probe.reserve((counted + row.indent + cells).max(1))?;
        let shown = row.text.trim_end_matches(is_js_space);
        let used = if shown.is_empty() {
            row.prefix.trim_end_matches(is_js_space).chars().count() as i64
        } else {
            (prefix + row.indent) as i64 + cell_width(shown)
        };
        width = width.max(used);
        Ok(width <= stop)
    })?;
    Ok(width)
}

pub(crate) fn ascii(model: &MindmapModel, ctx: &RenderContext<'_>) -> Result<String> {
    let labels = layout::labels(model, ctx);
    let max_width = ctx.ascii.max_width;
    let budget = CellBudget::new(ctx.limits.max_layout_work);
    let title = text_title(ctx.title, ctx);
    let wide = if max_width.is_some() || title.is_some() {
        width_of(model, &labels, ctx, false, max_width.unwrap_or(i64::MAX))?
    } else {
        0
    };
    let narrow = max_width.is_some_and(|max| wide > max);
    let mut lines = Vec::new();
    if let Some(title) = title {
        let raw: Vec<String> = (0..title.lines.len())
            .map(|i| text_of(&title, i))
            .filter(|l| !l.is_empty())
            .collect();
        let width = if narrow {
            width_of(model, &labels, ctx, true, i64::MAX)?
        } else {
            wide
        };
        lines = centred_title_lines(&raw, width, max_width);
        for line in &lines {
            budget.reserve((cell_width(line) as usize).max(1))?;
        }
    }
    rows(model, &labels, ctx, narrow, |row| {
        let cells = row.prefix.chars().count() + row.indent + cell_width(&row.text) as usize;
        budget.reserve(cells.max(1))?;
        let line = format!("{}{}{}", row.prefix, " ".repeat(row.indent), row.text);
        lines.push(line.trim_end_matches(is_js_space).to_string());
        Ok(true)
    })?;
    Ok(lines.join("\n"))
}
