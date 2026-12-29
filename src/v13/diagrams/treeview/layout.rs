//! The treeView custom layout.
//!
//! Ports `src/layout/{layout,metrics,extent}.ts` of `@mermaid-js/diagram-treeview`: the rows in
//! preorder from v12's virtual root `/`, the connectors in v12's drawing order, the description
//! column, the highlight boxes, then the bounds. No recursion: a tree may be deep.

use super::{options, resolve_icon, Options, TreeViewModel};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::preprocess::is_space;
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::{
    decode_entities, label_source, layout_label, style, FontKey, LabelOptions, Markup,
    MeasuredLabel,
};
use crate::v13::shared::layout::{Rect, RectUnion};

// metrics.ts
pub(super) const ICON: f64 = 14.0;
const ICON_GAP: f64 = 4.0;
const DESCRIPTION_GAP: f64 = 16.0;
const HIGHLIGHT_INSET: f64 = 1.0;
pub(super) const HIGHLIGHT_RADIUS: f64 = 3.0;
const HIGHLIGHT_OVERHANG: f64 = 8.0;
const HIGHLIGHT_SLACK: f64 = 2.0;
pub(super) const HIGHLIGHT_STROKE: f64 = 1.0;
const BOLD_WEIGHT: f64 = 700.0;
const NORMAL_WEIGHT: f64 = 400.0;

/// `TreeViewText`: one line of plain text, or a label's lines of runs.
#[derive(Debug, Clone)]
pub(super) struct Text {
    pub text: String,
    pub size: f64,
    pub style: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub runs: Option<MeasuredLabel>,
}

pub(super) struct Row {
    /// The node's arena index; `None` for the root row.
    pub node: Option<usize>,
    pub depth: usize,
    pub directory: bool,
    pub box_: Rect,
    pub label: Text,
    pub icon: Option<(String, Rect)>,
    pub description: Option<Text>,
    pub highlight: Option<Rect>,
}

pub(super) struct Line {
    pub stem: bool,
    pub row: usize,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

pub(super) struct Layout {
    pub rows: Vec<Row>,
    pub lines: Vec<Line>,
    pub line_thickness: f64,
    pub bounds: Rect,
}

struct Frame<'c, 'a> {
    ctx: &'c RenderContext<'a>,
    config: Options,
    font: FontKey,
    bold: FontKey,
    line_height: f64,
    always: bool,
}

/// `RE_NOTHING_READ` and no `](`: a name the label rule reads nothing in.
fn nothing_read(name: &str) -> bool {
    if name.contains("](") || name.contains(['<', '\\', '\n', '\r', '*', '_', '`']) {
        return false;
    }
    // `(?!\s*[-+*]\s)`.
    let mut chars = name.chars().skip_while(|c| is_space(*c));
    !(chars.next().is_some_and(|c| matches!(c, '-' | '+' | '*'))
        && chars.next().is_some_and(is_space))
}

impl Frame<'_, '_> {
    /// One line of `written` (its entities decoded) in `font` and `st`.
    fn measure(&self, written: &str, font: &FontKey, st: u32) -> Text {
        let text = decode_entities(written);
        let empty = text.is_empty();
        Text {
            width: if empty {
                0.0
            } else {
                self.ctx.measurer.width(&text, font, st)
            },
            height: if empty { 0.0 } else { self.line_height },
            text,
            size: font.size,
            style: st,
            x: 0.0,
            y: 0.0,
            runs: None,
        }
    }

    /// A node's label, by the label rule.
    fn label(&self, name: &str, directory: bool, markdown: bool) -> Text {
        let font = if directory { &self.bold } else { &self.font };
        let st = if directory { style::BOLD } else { 0 };
        if !markdown && nothing_read(name) {
            return self.measure(name, font, st);
        }
        let read = if markdown {
            let chars: Vec<char> = name.chars().collect();
            chars[1..chars.len() - 1].iter().collect::<String>()
        } else {
            name.to_string()
        };
        let source = label_source(&read, markdown, self.always);
        if source.markup == Markup::Plain && !name.contains(['<', '\\', '\n', '\r']) {
            return self.measure(name, font, st);
        }
        let laid = layout_label(
            &source.text,
            font,
            f64::INFINITY,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                style: st,
                inline: Some(&self.ctx.inline),
                ..LabelOptions::default()
            },
        );
        let text = decode_entities(name);
        match as_written(&laid, &text, st) {
            None => {
                let lines = laid.lines.len();
                let height = if laid.baselines.is_some() {
                    laid.height
                } else {
                    self.line_height + (lines as f64 - 1.0) * laid.line_height
                };
                Text {
                    text: laid
                        .lines
                        .iter()
                        .map(|l| l.iter().map(|r| r.text.as_str()).collect::<String>())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    size: font.size,
                    style: st,
                    x: 0.0,
                    y: 0.0,
                    width: laid.width,
                    height: if lines == 0 { 0.0 } else { height },
                    runs: Some(laid),
                }
            }
            Some((run_text, width)) if run_text == text && !text.is_empty() => Text {
                text,
                size: font.size,
                style: st,
                x: 0.0,
                y: 0.0,
                width,
                height: self.line_height,
                runs: None,
            },
            Some(_) => self.measure(name, font, st),
        }
    }
}

/// `asWritten`: the one run of `laid` when the label rule read nothing in `text`.
fn as_written(laid: &MeasuredLabel, text: &str, st: u32) -> Option<(String, f64)> {
    if laid.lines.len() > 1 {
        return None;
    }
    let line = laid.lines.first().map_or(&[][..], |l| &l[..]);
    if line.len() > 1 {
        return None;
    }
    if line
        .first()
        .is_some_and(|r| r.is_box() || r.link().is_some())
    {
        return None;
    }
    let (run_text, run_style, width) = match line.first() {
        Some(r) => (r.text.clone(), r.style, r.width),
        None => (String::new(), st, 0.0),
    };
    if run_style != st {
        return None;
    }
    // `text.replace(/[ \t]+/g, ' ').trim()`.
    let mut squeezed = String::new();
    let mut blank = false;
    for c in text.chars() {
        if c == ' ' || c == '\t' {
            if !blank {
                squeezed.push(' ');
            }
            blank = true;
        } else {
            squeezed.push(c);
            blank = false;
        }
    }
    (run_text == js_trim(&squeezed)).then_some((run_text, width))
}

/// Lays out a treeView in px.
pub(super) fn layout(model: &TreeViewModel, ctx: &RenderContext<'_>) -> Layout {
    let font = FontKey {
        family: ctx.theme.value("fontFamily"),
        size: ctx.theme.number("treeViewLabelFontSize"),
        weight: NORMAL_WEIGHT,
    };
    let m = ctx.measurer.metrics(&font);
    let bold = FontKey {
        weight: BOLD_WEIGHT,
        ..font.clone()
    };
    let frame = Frame {
        ctx,
        config: options(ctx.config),
        line_height: m.ascent + m.descent,
        font,
        bold,
        always: ctx.config.flag("markdownAlwaysOn") == Some(true),
    };
    let (mut rows, parents) = place_rows(model, &frame);
    let lines = connect(&rows, &parents, &frame.config);
    let mut width = 0.0_f64;
    for r in &rows {
        width = width.max(r.box_.x + r.box_.width);
    }
    width = add_descriptions(model, &mut rows, &frame, width);
    width = add_highlights(model, &mut rows, width);
    let last = rows.last().map_or(Rect::default(), |r| r.box_);
    let height = last.y + last.height;
    let thickness = frame.config.line_thickness;
    let mut u = RectUnion::new();
    u.add(&Rect::new(0.0 - thickness / 2.0, 0.0, width, height));
    for r in &rows {
        let t = &r.label;
        u.add(&Rect::new(t.x, t.y - t.height / 2.0, t.width, t.height));
        if let Some((_, b)) = &r.icon {
            u.add(b);
        }
        if let Some(t) = &r.description {
            u.add(&Rect::new(t.x, t.y - t.height / 2.0, t.width, t.height));
        }
        if let Some(h) = &r.highlight {
            let by = HIGHLIGHT_STROKE / 2.0;
            u.add(&Rect::new(
                h.x - by,
                h.y - by,
                h.width + 2.0 * by,
                h.height + 2.0 * by,
            ));
        }
    }
    for l in &lines {
        let half = thickness / 2.0;
        let x = l.x1.min(l.x2);
        let y = l.y1.min(l.y2);
        u.add(&if l.y1 == l.y2 {
            Rect::new(x, y - half, (l.x2 - l.x1).abs(), thickness)
        } else {
            Rect::new(x - half, y, thickness, (l.y2 - l.y1).abs())
        });
    }
    Layout {
        rows,
        lines,
        line_thickness: thickness,
        bounds: u.rect(),
    }
}

/// `placeRows`: the rows, stacked from y = 0 in preorder from the root row.
fn place_rows(model: &TreeViewModel, frame: &Frame<'_, '_>) -> (Vec<Row>, Vec<Option<usize>>) {
    let c = &frame.config;
    let mut rows: Vec<Row> = Vec::new();
    let mut parents: Vec<Option<usize>> = Vec::new();
    let mut todo: Vec<(Option<usize>, Option<usize>)> = vec![(None, None)];
    let mut top = 0.0;
    while let Some((node, parent)) = todo.pop() {
        let (name, directory, icon, markdown) = match node {
            Some(i) => {
                let n = &model.nodes[i];
                (n.name.as_str(), n.directory, n.icon.as_deref(), n.markdown)
            }
            None => ("/", true, None, false),
        };
        let depth = parent.map_or(0, |p| rows[p].depth + 1);
        let indent = depth as f64 * (c.row_indent + c.padding_x);
        let icon = resolve_icon(name, directory, icon, c);
        let slot = if icon.is_some() { ICON + ICON_GAP } else { 0.0 };
        let mut label = frame.label(name, directory, markdown);
        let height = label.height + 2.0 * c.padding_y;
        label.x = indent + c.padding_x + slot;
        label.y = top + height / 2.0;
        let index = rows.len();
        rows.push(Row {
            node,
            depth,
            directory,
            box_: Rect::new(indent, top, label.width + 2.0 * c.padding_x + slot, height),
            icon: icon.map(|name| {
                (
                    name,
                    Rect::new(indent + c.padding_x, top + c.padding_y, ICON, ICON),
                )
            }),
            label,
            description: None,
            highlight: None,
        });
        parents.push(parent);
        top += height;
        let children = match node {
            Some(i) => &model.nodes[i].children,
            None => &model.roots,
        };
        for &child in children.iter().rev() {
            todo.push((Some(child), Some(index)));
        }
    }
    (rows, parents)
}

/// `connect`: the connectors in v12's drawing order.
fn connect(rows: &[Row], parents: &[Option<usize>], c: &Options) -> Vec<Line> {
    let mut last_child: Vec<Option<usize>> = vec![None; rows.len()];
    for (i, p) in parents.iter().enumerate() {
        if let Some(p) = p {
            last_child[*p] = Some(i);
        }
    }
    let mut lines = Vec::new();
    let stem = |p: usize, lines: &mut Vec<Line>| {
        let Some(last) = last_child[p] else { return };
        let parent = rows[p].box_;
        let child = rows[last].box_;
        let x = parent.x + c.padding_x;
        lines.push(Line {
            stem: true,
            row: p,
            x1: x,
            y1: parent.y + parent.height,
            x2: x,
            y2: child.y + child.height / 2.0 + c.line_thickness / 2.0,
        });
    };
    let mut open: Vec<usize> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        while let Some(&top) = open.last() {
            if Some(top) == parents[i] {
                break;
            }
            open.pop();
            stem(top, &mut lines);
        }
        open.push(i);
        if i == 0 {
            continue;
        }
        let y = r.box_.y + r.box_.height / 2.0;
        lines.push(Line {
            stem: false,
            row: i,
            x1: r.box_.x - c.row_indent,
            y1: y,
            x2: r.box_.x,
            y2: y,
        });
    }
    while let Some(top) = open.pop() {
        stem(top, &mut lines);
    }
    lines
}

/// `addDescriptions`: the description column.
fn add_descriptions(
    model: &TreeViewModel,
    rows: &mut [Row],
    frame: &Frame<'_, '_>,
    width: f64,
) -> f64 {
    let description = |r: &Row| r.node.and_then(|i| model.nodes[i].description.as_deref());
    if !rows.iter().any(|r| description(r).is_some()) {
        return width;
    }
    let mut right = f64::NEG_INFINITY;
    for r in rows.iter() {
        right = right.max(r.label.x + r.label.width);
    }
    let x = right + DESCRIPTION_GAP;
    let mut out = width;
    for r in rows.iter_mut() {
        let Some(text) = description(r) else { continue };
        let mut d = frame.measure(text, &frame.font, style::ITALIC);
        d.x = x;
        d.y = r.label.y;
        out = out.max(x + d.width + frame.config.padding_x);
        r.description = Some(d);
    }
    out
}

/// `addHighlights`: the highlight boxes, in preorder.
fn add_highlights(model: &TreeViewModel, rows: &mut [Row], width: f64) -> f64 {
    let mut out = width;
    for r in rows.iter_mut() {
        let Some(i) = r.node else { continue };
        if model.nodes[i].css_class.as_deref() != Some("highlight") {
            continue;
        }
        let w = out - r.box_.x + HIGHLIGHT_OVERHANG;
        let b = Rect::new(
            r.box_.x,
            r.box_.y + HIGHLIGHT_INSET,
            w,
            (r.box_.height - 2.0 * HIGHLIGHT_INSET).max(0.0),
        );
        out = out.max(b.x + w + HIGHLIGHT_SLACK);
        r.highlight = Some(b);
    }
    out
}
