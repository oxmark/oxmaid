//! The tree view's text output, `src/ascii/draw.ts` and `src/ascii/names.ts`: the `tree`
//! command's drawing, each name written so that it reads back.

use std::collections::HashMap;

use super::{parse, TreeNode, TreeViewModel};
use crate::v13::core::ascii::cell_width;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::preprocess::preprocess;
use crate::v13::core::svg::style::is_js_space;
use crate::v13::core::text::decode_entities;
use crate::v13::shared::ascii::outline::{outline_rows, OutlineRow};
use crate::Result;

/// The columns between the longest name and the descriptions.
const DESCRIPTION_GAP: i64 = 2;

/// `plain`: control characters and line separators as spaces.
fn plain(text: &str) -> String {
    text.replace(
        |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'),
        " ",
    )
}

/// `/^(?:title|acc|treeView)/i`.
fn starts_like_keyword(text: &str) -> bool {
    ["title", "acc", "treeView"].iter().any(|word| {
        text.get(..word.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(word))
    })
}

/// `plainlyBare`: whether the name reads back unquoted, without parsing it.
fn plainly_bare(w: &str) -> bool {
    !w.is_empty()
        && !w.ends_with(is_js_space)
        && !w.contains(|c| is_js_space(c) && c != ' ')
        && !w.starts_with(' ')
        && !starts_like_keyword(w)
        && !w.contains(":::")
        && !w.contains("icon(")
        && !w.contains([
            '"', '\'', '#', '%', '&', '<', '─', '━', '│', '┃', '└', '┗', '├', '┣',
        ])
}

/// Where a name is written: the top of a box drawing, or a branch of one.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Line {
    Top,
    Branch,
}

/// `readsBack`: whether `w` parses back to the node.
fn reads_back(w: &str, name: &str, node: &TreeNode, line: Line, ctx: &RenderContext<'_>) -> bool {
    let (text, nodes, children) = match line {
        Line::Top => (format!("treeView-beta\n{w}\n└── x\n"), 2, 1),
        Line::Branch => (format!("treeView-beta\n├── {w}\n"), 1, 0),
    };
    let Ok(pre) = preprocess(&text) else {
        return false;
    };
    let Ok(model) = parse(&text, &pre, &ctx.limits) else {
        return false;
    };
    model.nodes.len() == nodes
        && model.roots.first() == Some(&0)
        && model.nodes.first().is_some_and(|n| {
            n.name == name
                && n.directory == node.directory
                && n.markdown == node.markdown
                && n.children.len() == children
                && n.icon.is_none()
                && n.css_class.is_none()
                && n.description.is_none()
        })
}

/// `written`: a node's name as the drawing shows it, quoted only when it must be.
fn written(
    node: &TreeNode,
    line: Line,
    seen: &mut HashMap<(Line, bool, String), String>,
    ctx: &RenderContext<'_>,
) -> String {
    let name = decode_entities(&node.name);
    let bare = if node.directory {
        format!("{name}/")
    } else {
        name.clone()
    };
    let shown = plain(&bare);
    if shown != bare {
        return shown;
    }
    let form = || {
        if !node.markdown && plainly_bare(&bare) {
            return bare.clone();
        }
        ["", "\"", "'"]
            .iter()
            .filter(|q| q.is_empty() || !name.contains(**q))
            .map(|q| format!("{q}{bare}{q}"))
            .find(|w| reads_back(w, &name, node, line, ctx))
            .unwrap_or_else(|| bare.clone())
    };
    seen.entry((line, node.markdown, bare.clone()))
        .or_insert_with(form)
        .clone()
}

pub(crate) fn ascii(model: &TreeViewModel, ctx: &RenderContext<'_>) -> Result<String> {
    let mut seen = HashMap::new();
    let mut rows: Vec<(OutlineRow<usize>, String)> = Vec::new();
    outline_rows(
        &model.roots,
        |i| model.nodes[i].children.clone(),
        !ctx.ascii.ascii,
        false,
        |row| -> Result<()> {
            // Only a root has no connectors.
            let line = if row.prefix.is_empty() {
                Line::Top
            } else {
                Line::Branch
            };
            let name = written(&model.nodes[row.node], line, &mut seen, ctx);
            let text = format!("{}{name}", row.prefix);
            rows.push((row, text));
            Ok(())
        },
    )?;
    let highlighted = |i: usize| model.nodes[i].css_class.as_deref() == Some("highlight");
    let gutter = |on: bool| match (on, ctx.ascii.ascii) {
        (false, _) => " ",
        (true, true) => ">",
        (true, false) => "▶",
    };
    let marked = rows.iter().any(|(r, _)| highlighted(r.node));
    let widths: Vec<i64> = rows.iter().map(|(_, text)| cell_width(text)).collect();
    let column = widths.iter().copied().max().unwrap_or(0) + DESCRIPTION_GAP;
    let mut lines = Vec::new();
    for (i, (row, text)) in rows.iter().enumerate() {
        if ctx.ascii.roomy && i > 0 {
            let blank = if marked { gutter(false) } else { "" };
            let line = format!("{blank}{}", row.above);
            lines.push(line.trim_end_matches(' ').to_string());
        }
        let mut line = String::new();
        if marked {
            line.push_str(gutter(highlighted(row.node)));
        }
        line.push_str(text);
        if let Some(description) = &model.nodes[row.node].description {
            line.push_str(&" ".repeat((column - widths[i]) as usize));
            line.push_str(&plain(&decode_entities(description)));
        }
        lines.push(line.trim_end_matches(' ').to_string());
    }
    Ok(lines.join("\n"))
}
