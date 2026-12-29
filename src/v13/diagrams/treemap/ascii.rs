//! The treemap's text output, `src/ascii.ts`: nested boxes on a grid of at most 54 by 16
//! cells, and a numbered key for the tiles too small for their label.

use super::format::ValueFormat;
use super::layout::{layout, value_options, Item, Layout};
use super::{TreemapModel, TreemapNode};
use crate::v13::core::ascii::{
    cell_width, draw_box, draw_text, BoxOptions, Canvas, CellBudget, CellRect, GlyphSet,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::js_round;
use crate::v13::core::text::label_source;
use crate::v13::shared::ascii::chart::draw_label;
use crate::v13::shared::ascii::{cell_label, markdown_always};
use crate::v13::shared::layout::{union_rects, Rect};
use crate::Result;

/// The widest drawing, and its rows without the title and the key.
const WIDTH: i64 = 54;
const HEIGHT: i64 = 16;

struct Drawing<'a> {
    canvas: Canvas,
    budget: CellBudget,
    path: Vec<String>,
    glyphs: &'static GlyphSet,
    model: &'a TreemapModel,
    /// By node, its tile.
    items: Vec<Option<&'a Item>>,
    labels: Labels<'a>,
    /// The tiles their box has no room to name.
    keys: Vec<String>,
}

/// `labels`.
struct Labels<'a> {
    ctx: &'a RenderContext<'a>,
    format: ValueFormat,
    shown: bool,
    always: bool,
}

impl Labels<'_> {
    /// A tile's name and value.
    fn of(&self, node: &TreemapNode, item: &Item) -> (String, String) {
        let written = &node.name;
        let inner = if node.markdown && written.len() >= 2 {
            &written[1..written.len() - 1]
        } else {
            written
        };
        let source = label_source(inner, node.markdown, self.always);
        let label = cell_label(&source, f64::INFINITY, Some(&self.ctx.inline));
        let mut name = String::new();
        for (i, line) in label.lines.iter().enumerate() {
            if i > 0 {
                name.push(' ');
            }
            name.extend(line.iter().map(|run| run.text.as_str()));
        }
        if let Some((_, n)) = node.ast_id.rsplit_once('@') {
            if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
                name.push('@');
                name.push_str(n);
            }
        }
        let value = if self.shown && item.value != 0.0 && item.value.is_finite() {
            format!("  {}", self.format.format(item.value))
        } else {
            String::new()
        };
        (name, value)
    }
}

/// `place`: `rect` of the area `from`, in the cells of `into`.
fn place(rect: &Rect, from: &Rect, into: &CellRect) -> CellRect {
    let scale = |n: f64, start: f64, size: f64, cells: i64| {
        let size = if size == 0.0 { 1.0 } else { size };
        js_round((n - start) / size * cells as f64) as i64
    };
    let x = |n: f64| into.x + scale(n, from.x, from.width, into.width);
    let y = |n: f64| into.y + scale(n, from.y, from.height, into.height);
    CellRect::new(
        x(rect.x),
        y(rect.y),
        x(rect.x + rect.width) - x(rect.x),
        y(rect.y + rect.height) - y(rect.y),
    )
}

impl Drawing<'_> {
    fn tile(&mut self, item: &Item, rect: &CellRect, path_work: usize) -> Result<()> {
        let model = self.model;
        let node = &model.nodes[item.node];
        let (name, value) = self.labels.of(node, item);
        let label = format!("{name}{value}");
        let CellRect {
            x,
            y,
            width,
            height,
        } = *rect;
        if width >= 2 && height >= 2 {
            draw_box(&mut self.canvas, self.glyphs, rect, &BoxOptions::default());
        }
        if width >= 2 && height >= 3 && cell_width(&label) <= width - 2 {
            draw_text(&mut self.canvas, x + 1, y + 1, &label);
        } else {
            let key = (self.keys.len() + 1).to_string();
            self.budget.reserve(key.len() + 2 + path_work)?;
            self.keys
                .push(format!("{key}  {}{label}", self.path.concat()));
            if width >= key.len() as i64 + 2 && height >= 3 {
                draw_text(&mut self.canvas, x + 1, y + 1, &key);
            }
        }
        if node.children.is_empty() {
            return Ok(());
        }
        let inside = CellRect::new(x + 1, y + 2, (width - 2).max(0), (height - 3).max(0));
        let longest = name.encode_utf16().count().max(cell_width(&name) as usize);
        self.path.push(format!("{name} / "));
        self.group(&node.children, &inside, path_work + longest + 3)?;
        self.path.pop();
        Ok(())
    }

    fn group(&mut self, nodes: &[usize], rect: &CellRect, path_work: usize) -> Result<()> {
        let items: Vec<&Item> = nodes.iter().filter_map(|&n| self.items[n]).collect();
        let boxes: Vec<Rect> = items.iter().map(|i| i.bbox).collect();
        let bounds = union_rects(&boxes);
        for item in items {
            self.tile(item, &place(&item.bbox, &bounds, rect), path_work)?;
        }
        Ok(())
    }
}

pub(crate) fn ascii(model: &TreemapModel, ctx: &RenderContext<'_>) -> Result<String> {
    let laid: Layout = layout(model, ctx);
    let budget = CellBudget::new(ctx.limits.max_layout_work);
    let mut items = vec![None; model.nodes.len()];
    for item in laid.sections.iter().chain(&laid.leaves) {
        items[item.node] = Some(item);
    }
    let (format, shown) = value_options(ctx.config);
    let mut d = Drawing {
        canvas: Canvas::with_budget(&budget),
        budget,
        path: Vec::new(),
        glyphs: ctx.ascii.glyphs(),
        model,
        items,
        labels: Labels {
            ctx,
            format,
            shown,
            always: markdown_always(ctx.config),
        },
        keys: Vec::new(),
    };
    let mut y = 0;
    if let Some(title) = laid.title.as_ref().filter(|t| !t.text.is_empty()) {
        match &title.block {
            Some(block) => {
                draw_label(&mut d.canvas, 0, 0, block);
            }
            None => {
                draw_text(&mut d.canvas, 0, 0, &title.text);
            }
        }
        y = title.text.split('\n').count() as i64;
    }
    let width = ctx.ascii.max_width.unwrap_or(WIDTH).clamp(4, WIDTH);
    d.group(&model.roots, &CellRect::new(0, y, width, HEIGHT), 0)?;
    let first = if d.canvas.rows() > y { y + HEIGHT } else { y };
    for (row, key) in (first..).zip(&d.keys) {
        draw_text(&mut d.canvas, 0, row, key);
    }
    d.canvas.text()
}
