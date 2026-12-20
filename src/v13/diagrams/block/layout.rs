//! The block custom layout: the model in, every block's cell, outline and label, every edge's
//! points and label, and the bounds out.
//!
//! Ports `src/layout/{layout,grid,kinds,edge-label,metrics}.ts` and `src/labels.ts` of
//! `@mermaid-js/diagram-block`.

// `!(a > b)` keeps JavaScript's reading of NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use std::collections::HashMap;

use super::shapes::{
    block_arrow_polygon, block_arrow_reach, block_arrow_size, clip_outline, outline_extent,
    rect_against_outline, Against, Drawn, Leaf, Outline, Point,
};
use super::{Block, BlockModel, BlockType};
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::check_style;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::shared::shapes::kit::{theme_pads, Pads};
use crate::v13::shared::svg::arrowheads::{
    arrowheads, marker_reach, marker_trim, Arrowheads, MarkerReach,
};
use crate::v13::shared::svg::graph::text_style;

/// `BLOCK_METRICS`.
const PADDING: f64 = 8.0;
const ROUND_RADIUS: f64 = 5.0;
const MARGIN: f64 = 5.0;
const LOOP_ANGLE: f64 = 30.0;
const LOOP_REACH: f64 = 24.0;
const MAX_SIZINGS: u32 = 16;
const MAX_PADDING: f64 = 1000.0;
const LABEL_CLEARANCE: f64 = 2.0;
const LABEL_RIM_STEP: f64 = 1.0;
const LABEL_SLIDE_STRIDE: f64 = 4.0;
/// `CUBIC_MIDDLE`.
const CUBIC_END: f64 = 1.0 / 8.0;
const CUBIC_CONTROL: f64 = 3.0 / 8.0;
/// `NORMAL_WEIGHT`.
const NORMAL_WEIGHT: f64 = 400.0;
/// `TAG_SPATIAL`.
const SPATIAL_MIN_BLOCKS: usize = 32;
const SPATIAL_MAX_DIM: f64 = 64.0;
const SPATIAL_OVERFLOW_CELLS: f64 = 16.0;

/// A rectangle, its top-left corner at `x`, `y`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

fn rect_at(cx: f64, cy: f64, w: f64, h: f64) -> Rect {
    Rect {
        x: cx - w / 2.0,
        y: cy - h / 2.0,
        width: w,
        height: h,
    }
}

/// A measured label placed in a box.
#[derive(Debug, Clone)]
pub(crate) struct PlacedLabel {
    pub text: MeasuredLabel,
    pub rect: Rect,
}

/// `BlockNodeLayout`: one block, or one cell of a `space:n`.
#[derive(Debug, Clone)]
pub(crate) struct BlockNodeLayout {
    pub id: String,
    /// The model block.
    pub block: usize,
    /// `None` for a space.
    pub shape: Option<Drawn>,
    pub parent: Option<usize>,
    pub box_: Rect,
    pub outline: Option<Outline>,
    pub centre: Point,
    pub label: Option<PlacedLabel>,
    pub color_index: Option<usize>,
}

/// `BlockEdgeLayout`.
#[derive(Debug, Clone)]
pub(crate) struct BlockEdgeLayout {
    /// The model edge.
    pub edge: usize,
    pub is_loop: bool,
    pub points: Vec<Point>,
    pub label: Option<PlacedLabel>,
}

/// `BlockLayout`.
#[derive(Debug, Clone)]
pub(crate) struct BlockLayout {
    pub blocks: Vec<BlockNodeLayout>,
    pub edges: Vec<BlockEdgeLayout>,
    pub bounds: Rect,
}

/// `blockPadding`.
fn block_padding(ctx: &RenderContext<'_>) -> f64 {
    match ctx.config.at("block.padding") {
        None => PADDING,
        Some(Value::Num(p)) if p.is_finite() && *p >= 0.0 => {
            if *p > MAX_PADDING {
                MAX_PADDING
            } else {
                *p
            }
        }
        Some(_) => PADDING,
    }
}

/// One node of the grid (`GridNode`), in an arena.
#[derive(Debug, Clone)]
struct GridNode {
    space: bool,
    span: f64,
    columns: Option<f64>,
    band: f64,
    children: Vec<usize>,
    w: f64,
    h: f64,
    x: f64,
    y: f64,
}

/// JavaScript's truthiness of a number.
fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

fn grid_row(columns: f64, pos: f64) -> f64 {
    if columns <= 0.0 {
        0.0
    } else if columns == 1.0 {
        pos
    } else {
        (pos / columns).floor()
    }
}

/// `gridAdvance`.
fn grid_advance(columns: f64, pos: f64, span: f64) -> f64 {
    pos + if columns > 0.0 {
        js_min(span, columns - pos % columns)
    } else {
        span
    }
}

/// `getMaxChildSize`.
fn max_child_size(g: &[GridNode], node: usize) -> (f64, f64) {
    let mut mw = 0.0;
    let mut mh = 0.0;
    for &c in &g[node].children {
        let child = &g[c];
        if child.space {
            continue;
        }
        let per = child.w / child.span;
        if per > mw {
            mw = per;
        }
        if child.h > mh {
            mh = child.h;
        }
    }
    (mw, mh)
}

fn stretch_width(g: &mut [GridNode], node: usize, target: f64, count: f64, padding: f64) {
    let cw = (target - count * padding - padding) / count;
    for i in 0..g[node].children.len() {
        let c = g[node].children[i];
        g[c].w = cw;
    }
}

fn stretch_height(g: &mut [GridNode], node: usize, target: f64, rows: f64, padding: f64) {
    let band = g[node].band;
    let ch = js_max(0.0, (target - band - rows * padding - padding) / rows);
    for i in 0..g[node].children.len() {
        let c = g[node].children[i];
        g[c].h = ch;
    }
}

/// The end of `setBlockSizes` on a container.
fn finish(g: &mut [GridNode], node: usize, max: (f64, f64), sibling: (f64, f64), padding: f64) {
    let (mw, mh) = max;
    let (sw, sh) = sibling;
    let columns = g[node].columns.unwrap_or(-1.0);
    let count = g[node].children.len() as f64;
    let mut num_items = 0.0;
    for &c in &g[node].children {
        num_items += g[c].span;
    }
    let x_size = if columns > 0.0 && columns < num_items {
        columns
    } else {
        count
    };
    let y_size = (num_items / x_size).ceil();
    let mut width = x_size * (mw + padding) + padding;
    let mut height = y_size * (mh + padding) + padding + g[node].band;
    if width < sw {
        width = sw;
        stretch_width(g, node, sw, x_size, padding);
    }
    if height < sh {
        height = sh;
        stretch_height(g, node, sh, y_size, padding);
    }
    let own = g[node].w;
    let min_w = if truthy(own) { own } else { 0.0 };
    if width < min_w {
        width = min_w;
        let num = if columns > 0.0 {
            js_min(count, columns)
        } else {
            count
        };
        stretch_width(g, node, width, num, padding);
    }
    g[node].w = width;
    g[node].h = height;
}

struct Sizing {
    node: usize,
    sibling: (f64, f64),
    next: usize,
    second: bool,
    max: (f64, f64),
}

/// `sizeGrid`.
fn size_grid(g: &mut [GridNode], root: usize, padding: f64) {
    let mut sizings = vec![0u32; g.len()];
    let mut stack: Vec<Sizing> = Vec::new();
    let call = |g: &mut [GridNode],
                stack: &mut Vec<Sizing>,
                sizings: &mut [u32],
                node: usize,
                sibling: (f64, f64)| {
        let has_kids = !g[node].children.is_empty();
        if has_kids && node != root {
            if sizings[node] >= MAX_SIZINGS {
                return;
            }
            sizings[node] += 1;
        }
        if !truthy(g[node].w) {
            g[node].w = sibling.0;
            g[node].h = sibling.1;
        }
        if has_kids {
            stack.push(Sizing {
                node,
                sibling,
                next: 0,
                second: false,
                max: (0.0, 0.0),
            });
        }
    };
    g[root].w = 0.0;
    call(g, &mut stack, &mut sizings, root, (0.0, 0.0));
    while let Some(top) = stack.last_mut() {
        let node = top.node;
        if top.next < g[node].children.len() {
            let child = g[node].children[top.next];
            top.next += 1;
            let sibling = if top.second { top.max } else { (0.0, 0.0) };
            call(g, &mut stack, &mut sizings, child, sibling);
        } else if !top.second {
            let max = max_child_size(g, node);
            top.max = max;
            top.second = true;
            top.next = 0;
            for i in 0..g[node].children.len() {
                let c = g[node].children[i];
                g[c].w = max.0 * g[c].span + padding * (g[c].span - 1.0);
                g[c].h = max.1;
            }
        } else {
            let (max, sibling) = (top.max, top.sibling);
            stack.pop();
            finish(g, node, max, sibling, padding);
        }
    }
}

/// `placeContainer`.
fn place_container(g: &mut [GridNode], node: usize, padding: f64) {
    let columns = g[node].columns.unwrap_or(-1.0);
    let mut row_heights: Vec<Option<f64>> = Vec::new();
    let mut pos = 0.0;
    for &c in &g[node].children {
        let py = grid_row(columns, pos) as usize;
        if row_heights.len() <= py {
            row_heights.resize(py + 1, None);
        }
        if g[c].h > row_heights[py].unwrap_or(0.0) {
            row_heights[py] = Some(g[c].h);
        }
        pos = grid_advance(columns, pos, g[c].span);
    }
    // `rowHeights` only grows where a row was taller than 0.
    while row_heights.last().is_some_and(Option::is_none) {
        row_heights.pop();
    }
    let mut row_offsets: Vec<Option<f64>> = vec![None; row_heights.len()];
    let mut offset = 0.0;
    for (row, h) in row_heights.iter().enumerate() {
        if let Some(h) = h {
            row_offsets[row] = Some(offset);
            offset += h + padding;
        }
    }
    let n = &g[node];
    let left_x = if truthy(n.x) {
        let half = -n.w / 2.0;
        n.x + if truthy(half) { half } else { 0.0 }
    } else {
        -padding
    };
    let top_y = n.y - n.h / 2.0 + n.band;
    let mut start_x = left_x;
    let mut row_pos = 0.0;
    let mut pos = 0.0;
    for i in 0..g[node].children.len() {
        let c = g[node].children[i];
        let pyf = grid_row(columns, pos);
        let py = pyf as usize;
        if pyf != row_pos {
            row_pos = pyf;
            start_x = left_x;
        }
        let child = &mut g[c];
        child.x = start_x + padding + child.w / 2.0;
        start_x = child.x + child.w / 2.0;
        let row_height = row_heights.get(py).copied().flatten().unwrap_or(child.h);
        child.y = top_y
            + row_offsets.get(py).copied().flatten().unwrap_or(0.0)
            + row_height / 2.0
            + padding;
        pos = grid_advance(columns, pos, child.span);
    }
}

/// `placeGrid`.
fn place_grid(g: &mut [GridNode], root: usize, padding: f64) {
    g[root].x = 0.0;
    g[root].y = 0.0;
    if g[root].children.is_empty() {
        return;
    }
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        place_container(g, node, padding);
        for &c in g[node].children.iter().rev() {
            if !g[c].children.is_empty() {
                stack.push(c);
            }
        }
    }
}

/// A block's natural size (`Natural`).
#[derive(Debug, Clone, Copy, Default)]
struct Natural {
    w: f64,
    h: f64,
    dy: f64,
    band: f64,
}

/// What each block type is drawn as (`SHAPE_OF`); `None` for a space.
pub(crate) fn shape_of(ty: BlockType) -> Option<Drawn> {
    Some(match ty {
        BlockType::Na | BlockType::Square | BlockType::Round => Drawn::Leaf(Leaf::Rect),
        BlockType::Circle => Drawn::Leaf(Leaf::Circle),
        BlockType::DoubleCircle => Drawn::Leaf(Leaf::DblCirc),
        BlockType::Diamond => Drawn::Leaf(Leaf::Diam),
        BlockType::Hexagon => Drawn::Leaf(Leaf::Hex),
        BlockType::Stadium => Drawn::Leaf(Leaf::Stadium),
        BlockType::Subroutine => Drawn::Leaf(Leaf::FrRect),
        BlockType::Cylinder => Drawn::Leaf(Leaf::Cyl),
        BlockType::RectLeftInvArrow => Drawn::Leaf(Leaf::Odd),
        BlockType::LeanRight => Drawn::Leaf(Leaf::LeanR),
        BlockType::LeanLeft => Drawn::Leaf(Leaf::LeanL),
        BlockType::Trapezoid => Drawn::Leaf(Leaf::TrapB),
        BlockType::InvTrapezoid => Drawn::Leaf(Leaf::TrapT),
        BlockType::BlockArrow => Drawn::BlockArrow,
        BlockType::Composite => Drawn::Composite,
        BlockType::Space => return None,
    })
}

/// `kind.natural`.
fn natural(
    b: &Block,
    shape: Drawn,
    label: Option<(f64, f64)>,
    padding: f64,
    pads: &Pads,
) -> Natural {
    match shape {
        Drawn::Composite => match label {
            None => Natural::default(),
            Some((w, h)) => {
                let band = padding + h;
                Natural {
                    w,
                    h: band + padding,
                    dy: 0.0,
                    band,
                }
            }
        },
        Drawn::BlockArrow => {
            let (lw, lh) = label.unwrap_or((0.0, 0.0));
            let (w, h) = block_arrow_size(lw, lh, padding, &b.directions);
            Natural {
                w,
                h,
                dy: 0.0,
                band: 0.0,
            }
        }
        Drawn::Leaf(l) => {
            let (lw, lh) = label.unwrap_or((0.0, 0.0));
            let s = l.size(lw, lh, pads);
            Natural {
                w: s.w,
                h: s.h,
                dy: s.dy,
                band: 0.0,
            }
        }
    }
}

/// `kind.draw`: the outline in the cell and the label's centre from the cell's.
#[allow(clippy::too_many_arguments)]
fn draw(
    b: &Block,
    shape: Drawn,
    label: Option<(f64, f64)>,
    nat: Natural,
    cw: f64,
    ch: f64,
    padding: f64,
    pads: &Pads,
) -> (Outline, Point) {
    match shape {
        Drawn::Composite => (
            Outline::Rect {
                width: cw,
                height: ch,
                rx: 0.0,
            },
            match label {
                Some((_, h)) => Point {
                    x: 0.0,
                    y: -ch / 2.0 + padding + h / 2.0,
                },
                None => Point::default(),
            },
        ),
        Drawn::BlockArrow => {
            let (lw, lh) = label.unwrap_or((0.0, 0.0));
            let reach = 2.0 * block_arrow_reach(&b.directions, padding);
            let width = if b.span > 1.0 && cw > nat.w {
                cw - reach
            } else {
                nat.w - reach
            };
            (
                Outline::Polygon {
                    points: block_arrow_polygon(&b.directions, lw, lh, padding, width),
                    r: None,
                    rounded: None,
                },
                Point::default(),
            )
        }
        Drawn::Leaf(l) => {
            let keep = l.keeps_size();
            let w = if keep { nat.w } else { js_max(nat.w, cw) };
            let h = if keep { nat.h } else { js_max(nat.h, ch) };
            let rx = if b.ty == BlockType::Round {
                ROUND_RADIUS
            } else {
                0.0
            };
            (l.outline(w, h, pads, rx), Point { x: 0.0, y: nat.dy })
        }
    }
}

/// `outlineBox`.
fn outline_box(o: &Outline, gx: f64, gy: f64, gw: f64, gh: f64, cell: Rect) -> Rect {
    match o {
        Outline::Rect { width, height, .. } | Outline::Cylinder { width, height, .. } => {
            if *width == gw && *height == gh {
                cell
            } else {
                rect_at(gx, gy, *width, *height)
            }
        }
        Outline::Ellipse { rx, ry } => rect_at(gx, gy, 2.0 * rx, 2.0 * ry),
        Outline::Polygon { .. } => {
            let [x0, y0, x1, y1] = outline_extent(o);
            Rect {
                x: gx + x0,
                y: gy + y0,
                width: x1 - x0,
                height: y1 - y0,
            }
        }
    }
}

/// Measures labels as the layout does.
pub(crate) struct Measure<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    always: bool,
}

impl<'a, 'c> Measure<'a, 'c> {
    pub(crate) fn new(ctx: &'a RenderContext<'c>) -> Self {
        Measure {
            ctx,
            always: ctx.config.flag("markdownAlwaysOn") == Some(true),
        }
    }

    /// `blockLabelSource` then `layoutLabel` without wrapping.
    fn label(&self, text: &str, font: &FontKey, style: u32) -> MeasuredLabel {
        let src = label_source(text, false, self.always);
        layout_label(
            &src.text,
            font,
            f64::INFINITY,
            &self.ctx.measurer,
            LabelOptions {
                markup: src.markup,
                style,
                keep_words: false,
                inline: Some(&self.ctx.inline),
            },
        )
    }
}

/// `fonts`: the font each block's label is measured in, cached per declaration list.
struct Fonts<'m> {
    base: FontKey,
    defs: HashMap<&'m str, Vec<&'m str>>,
    cache: HashMap<String, (FontKey, u32)>,
}

impl<'m> Fonts<'m> {
    fn new(model: &'m BlockModel, ctx: &RenderContext<'_>) -> Self {
        let mut defs: HashMap<&str, Vec<&str>> = HashMap::new();
        for c in &model.class_defs {
            defs.insert(
                &c.id,
                c.styles
                    .iter()
                    .chain(&c.text_styles)
                    .map(String::as_str)
                    .collect(),
            );
        }
        Fonts {
            base: FontKey {
                family: ctx.theme.value("fontFamily"),
                size: ctx.theme.number("fontSize"),
                weight: NORMAL_WEIGHT,
            },
            defs,
            cache: HashMap::new(),
        }
    }

    fn of(&mut self, b: &Block) -> (FontKey, u32) {
        if b.classes.is_empty() && b.styles.is_empty() {
            return (self.base.clone(), 0);
        }
        let mut decls: Vec<&str> = Vec::new();
        for name in &b.classes {
            if let Some(d) = self.defs.get(name.as_str()) {
                decls.extend(d.iter().copied());
            }
        }
        decls.extend(b.styles.iter().map(String::as_str));
        if decls.is_empty() {
            return (self.base.clone(), 0);
        }
        let key = decls.join(";");
        if let Some(hit) = self.cache.get(&key) {
            return hit.clone();
        }
        let hit = text_style(&check_style(&decls, false), &self.base);
        self.cache.insert(key, hit.clone());
        hit
    }
}

/// One item of the grid: a block, or a cell of a space.
struct Item {
    grid: usize,
    block: usize,
    id: String,
    parent: Option<usize>,
    label: Option<MeasuredLabel>,
    natural: Natural,
}

/// `layoutBlock`.
pub(crate) fn layout(model: &BlockModel, ctx: &RenderContext<'_>) -> BlockLayout {
    let padding = block_padding(ctx);
    let pads = theme_pads(&ctx.theme, padding);
    let mut fonts = Fonts::new(model, ctx);
    let measure = Measure::new(ctx);

    // `measureGrid`: pre-order, each block's grid node in its parent's list.
    let mut g: Vec<GridNode> = vec![GridNode {
        space: false,
        span: 1.0,
        columns: Some(model.columns),
        band: 0.0,
        children: Vec::new(),
        w: 0.0,
        h: 0.0,
        x: 0.0,
        y: 0.0,
    }];
    let mut items: Vec<Item> = Vec::new();
    let mut stack: Vec<(usize, usize, Option<usize>)> =
        model.top.iter().rev().map(|&b| (b, 0, None)).collect();
    while let Some((bi, into, parent)) = stack.pop() {
        let b = &model.blocks[bi];
        let Some(shape) = shape_of(b.ty) else {
            let cells = b.cells.unwrap_or(1.0) as usize;
            for j in 0..cells {
                let gi = g.len();
                g.push(GridNode {
                    space: true,
                    span: 1.0,
                    columns: None,
                    band: 0.0,
                    children: Vec::new(),
                    w: 0.0,
                    h: 0.0,
                    x: 0.0,
                    y: 0.0,
                });
                g[into].children.push(gi);
                items.push(Item {
                    grid: gi,
                    block: bi,
                    id: format!("{}-{j}", b.id),
                    parent,
                    label: None,
                    natural: Natural::default(),
                });
            }
            continue;
        };
        let label = if b.is_composite() && b.label.is_empty() {
            None
        } else {
            let (font, bits) = fonts.of(b);
            Some(measure.label(&b.label, &font, bits))
        };
        let size = label.as_ref().map(|l| (l.width, l.height));
        let nat = natural(b, shape, size, padding, &pads);
        let gi = g.len();
        g.push(GridNode {
            space: false,
            span: b.span,
            columns: b.columns,
            band: nat.band,
            children: Vec::new(),
            w: nat.w,
            h: nat.h,
            x: 0.0,
            y: 0.0,
        });
        g[into].children.push(gi);
        let index = items.len();
        items.push(Item {
            grid: gi,
            block: bi,
            id: b.id.clone(),
            parent,
            label,
            natural: nat,
        });
        for &c in b.children.iter().rev() {
            stack.push((c, gi, Some(index)));
        }
    }

    size_grid(&mut g, 0, padding);
    place_grid(&mut g, 0, padding);

    let mut blocks = Vec::with_capacity(items.len());
    let mut index_by_id: HashMap<&str, usize> = HashMap::new();
    for item in items {
        let n = &g[item.grid];
        let b = &model.blocks[item.block];
        let cell = rect_at(n.x, n.y, n.w, n.h);
        let centre = Point { x: n.x, y: n.y };
        let shape = shape_of(b.ty);
        let mut out = BlockNodeLayout {
            id: item.id,
            block: item.block,
            shape,
            parent: item.parent,
            box_: cell,
            outline: None,
            centre,
            label: None,
            color_index: if b.is_composite() {
                b.color_index
            } else {
                None
            },
        };
        if let Some(shape) = shape {
            let size = item.label.as_ref().map(|l| (l.width, l.height));
            let (outline, offset) = draw(b, shape, size, item.natural, n.w, n.h, padding, &pads);
            out.box_ = outline_box(&outline, n.x, n.y, n.w, n.h, cell);
            out.outline = Some(outline);
            if let Some(text) = item.label {
                let rect = Rect {
                    x: n.x + offset.x - text.width / 2.0,
                    y: n.y + offset.y - text.height / 2.0,
                    width: text.width,
                    height: text.height,
                };
                out.label = Some(PlacedLabel { text, rect });
            }
        }
        blocks.push(out);
    }
    for (i, b) in blocks.iter().enumerate() {
        if b.shape.is_some() {
            index_by_id
                .entry(model.blocks[b.block].id.as_str())
                .or_insert(i);
        }
    }

    // `edgesOf`.
    let angle = (LOOP_ANGLE * std::f64::consts::PI) / 180.0;
    let mut edges = Vec::new();
    for (ei, e) in model.edges.iter().enumerate() {
        let (Some(&ai), Some(&bi)) = (
            index_by_id.get(e.start.as_str()),
            index_by_id.get(e.end.as_str()),
        ) else {
            continue;
        };
        let (points, middle) = if ai == bi {
            loop_geometry(&blocks[ai], angle)
        } else {
            line_geometry(&blocks[ai], &blocks[bi])
        };
        let label = if e.label.is_empty() {
            None
        } else {
            let text = measure.label(&e.label, &fonts.base, 0);
            (!blank(&text)).then(|| {
                let width = text.width + PX_BUILDER.label_patch.0;
                let height = text.height + PX_BUILDER.label_patch.1;
                PlacedLabel {
                    text,
                    rect: Rect {
                        x: middle.x - width / 2.0,
                        y: middle.y - height / 2.0,
                        width,
                        height,
                    },
                }
            })
        };
        edges.push(BlockEdgeLayout {
            edge: ei,
            is_loop: ai == bi,
            points,
            label,
        });
    }
    clear_tags(model, &mut edges, &blocks, &index_by_id, ctx);
    let bounds = bounds_of(&blocks, &edges);
    BlockLayout {
        blocks,
        edges,
        bounds,
    }
}

/// Whether a measured label shows nothing.
fn blank(label: &MeasuredLabel) -> bool {
    label.lines.iter().all(|line| {
        line.iter()
            .all(|r| !r.is_box() && crate::v13::core::svg::style::js_trim(&r.text).is_empty())
    })
}

fn clip_at(b: &BlockNodeLayout, dx: f64, dy: f64) -> Point {
    match &b.outline {
        Some(o) => {
            let p = clip_outline(o, dx, dy);
            Point {
                x: b.centre.x + p.x,
                y: b.centre.y + p.y,
            }
        }
        None => b.centre,
    }
}

/// `loopGeometry`.
fn loop_geometry(a: &BlockNodeLayout, angle: f64) -> (Vec<Point>, Point) {
    let sin = crate::fdlibm::sin(angle);
    let cos = crate::fdlibm::cos(angle);
    let (u1x, u1y) = (sin, -cos);
    let (u2x, u2y) = (cos, -sin);
    let s = clip_at(a, u1x, u1y);
    let t = clip_at(a, u2x, u2y);
    let c1 = Point {
        x: s.x + LOOP_REACH * u1x,
        y: s.y + LOOP_REACH * u1y,
    };
    let c2 = Point {
        x: t.x + LOOP_REACH * u2x,
        y: t.y + LOOP_REACH * u2y,
    };
    let middle = Point {
        x: CUBIC_END * (s.x + t.x) + CUBIC_CONTROL * (c1.x + c2.x),
        y: CUBIC_END * (s.y + t.y) + CUBIC_CONTROL * (c1.y + c2.y),
    };
    (vec![s, c1, c2, t], middle)
}

/// `lineGeometry`.
fn line_geometry(a: &BlockNodeLayout, b: &BlockNodeLayout) -> (Vec<Point>, Point) {
    let mut dx = b.centre.x - a.centre.x;
    let mut dy = b.centre.y - a.centre.y;
    let same = !(dx != 0.0 || dy != 0.0);
    if same {
        dx = 0.0;
        dy = 1.0;
    }
    let s = clip_at(a, dx, dy);
    let t = if same {
        clip_at(b, dx, dy)
    } else {
        clip_at(b, -dx, -dy)
    };
    let (ax, ay) = (a.centre.x, a.centre.y);
    let mut middle = Point {
        x: (ax + b.centre.x) / 2.0,
        y: (ay + b.centre.y) / 2.0,
    };
    let ls = (s.x - ax) * dx + (s.y - ay) * dy;
    let lm = (middle.x - ax) * dx + (middle.y - ay) * dy;
    let lt = (t.x - ax) * dx + (t.y - ay) * dy;
    if !(js_min(ls, lt) <= lm && lm <= js_max(ls, lt)) {
        middle = Point {
            x: (s.x + t.x) / 2.0,
            y: (s.y + t.y) / 2.0,
        };
    }
    (vec![s, middle, t], middle)
}

/// `boundsOf`.
fn bounds_of(blocks: &[BlockNodeLayout], edges: &[BlockEdgeLayout]) -> Rect {
    let mut acc = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let rect = |acc: &mut [f64; 4], r: &Rect| {
        let rx1 = r.x + r.width;
        let ry1 = r.y + r.height;
        if r.x < acc[0] {
            acc[0] = r.x;
        }
        if r.y < acc[1] {
            acc[1] = r.y;
        }
        if rx1 > acc[2] {
            acc[2] = rx1;
        }
        if ry1 > acc[3] {
            acc[3] = ry1;
        }
    };
    for b in blocks {
        if b.outline.is_none() {
            continue;
        }
        rect(&mut acc, &b.box_);
        if let Some(l) = &b.label {
            rect(&mut acc, &l.rect);
        }
    }
    for e in edges {
        for p in &e.points {
            if p.x < acc[0] {
                acc[0] = p.x;
            }
            if p.y < acc[1] {
                acc[1] = p.y;
            }
            if p.x > acc[2] {
                acc[2] = p.x;
            }
            if p.y > acc[3] {
                acc[3] = p.y;
            }
        }
        if let Some(l) = &e.label {
            rect(&mut acc, &l.rect);
        }
    }
    let empty = acc[0] > acc[2];
    let [x0, y0, x1, y1] = if empty { [0.0; 4] } else { acc };
    Rect {
        x: x0 - MARGIN,
        y: y0 - MARGIN,
        width: x1 - x0 + 2.0 * MARGIN,
        height: y1 - y0 + 2.0 * MARGIN,
    }
}

// ---------------------------------------------------------------------------------------------
// Edge labels (`edge-label.ts`).

const BORDER_EPS: f64 = 1e-6;

/// `againstScalar`.
fn against(b: &BlockNodeLayout, rx0: f64, ry0: f64, rx1: f64, ry1: f64) -> Against {
    let Some(outline) = &b.outline else {
        return Against::Out;
    };
    let bx0 = b.box_.x;
    let by0 = b.box_.y;
    let bx1 = bx0 + b.box_.width;
    let by1 = by0 + b.box_.height;
    if !(rx0 < bx1 - BORDER_EPS
        && bx0 < rx1 - BORDER_EPS
        && ry0 < by1 - BORDER_EPS
        && by0 < ry1 - BORDER_EPS)
    {
        return Against::Out;
    }
    if bx0 >= rx0 && by0 >= ry0 && bx1 <= rx1 && by1 <= ry1 {
        return Against::Cross;
    }
    rect_against_outline(
        outline,
        rx0 - b.centre.x,
        ry0 - b.centre.y,
        rx1 - b.centre.x,
        ry1 - b.centre.y,
    )
}

/// The blocks a tag is placed among (indexes), and the ones it may sit inside.
struct Field<'a> {
    blocks: &'a [BlockNodeLayout],
    nearby: &'a [usize],
    homes: &'a [usize],
}

/// `clearScalar`.
fn clear(rx0: f64, ry0: f64, rx1: f64, ry1: f64, f: &Field<'_>) -> bool {
    for &i in f.nearby {
        let w = against(&f.blocks[i], rx0, ry0, rx1, ry1);
        if w == Against::Cross || (w == Against::In && !f.homes.contains(&i)) {
            return false;
        }
    }
    true
}

/// `TagTrack`.
#[derive(Clone, Copy)]
struct Track {
    s: Point,
    t: Point,
    head_start: f64,
    head_end: f64,
    reach_start: MarkerReach,
    reach_end: MarkerReach,
}

struct HeadBox {
    cx: f64,
    cy: f64,
    lim_x: f64,
    lim_y: f64,
    lim_u: f64,
    lim_v: f64,
}

fn head_box(
    end: Point,
    dir_x: f64,
    dir_y: f64,
    hw: f64,
    hh: f64,
    reach: MarkerReach,
) -> Option<HeadBox> {
    if !(reach.back > 0.0) {
        return None;
    }
    let ax = dir_x.abs();
    let ay = dir_y.abs();
    let along = reach.back / 2.0;
    Some(HeadBox {
        cx: end.x + dir_x * along,
        cy: end.y + dir_y * along,
        lim_x: hw + ax * along + ay * reach.side,
        lim_y: hh + ay * along + ax * reach.side,
        lim_u: along + hw * ax + hh * ay,
        lim_v: reach.side + hw * ay + hh * ax,
    })
}

fn hits_head(cx: f64, cy: f64, ux: f64, uy: f64, h: &HeadBox) -> bool {
    let dx = cx - h.cx;
    let dy = cy - h.cy;
    dx.abs() < h.lim_x
        && dy.abs() < h.lim_y
        && (dx * ux + dy * uy).abs() < h.lim_u
        && (dy * ux - dx * uy).abs() < h.lim_v
}

#[derive(Clone, Copy)]
struct ScanRange {
    lo: f64,
    hi: f64,
    home: f64,
    max_idx: f64,
    left: f64,
    right: f64,
}

struct Cursor {
    lo: f64,
    hi: f64,
    home: f64,
    step: f64,
    max_idx: f64,
    d_hi: f64,
    hi_pending: bool,
    l_idx: f64,
    r_idx: f64,
    spot: f64,
    dist: f64,
}

/// `advanceCursor`.
fn advance(c: &mut Cursor, stride: f64) -> bool {
    if !c.hi_pending && c.l_idx < 0.0 && c.r_idx > c.max_idx {
        return false;
    }
    let d_l = if c.l_idx >= 0.0 {
        (c.lo + c.l_idx * c.step - c.home).abs()
    } else {
        f64::INFINITY
    };
    let d_r = if c.r_idx <= c.max_idx {
        (c.lo + c.r_idx * c.step - c.home).abs()
    } else {
        f64::INFINITY
    };
    let use_left = d_l <= d_r;
    let d_grid = if use_left { d_l } else { d_r };
    if c.hi_pending && c.d_hi <= d_grid {
        c.spot = c.hi;
        c.dist = c.d_hi;
        c.hi_pending = false;
    } else if use_left {
        c.spot = c.lo + c.l_idx * c.step;
        c.dist = d_l;
        c.l_idx -= stride;
    } else {
        c.spot = c.lo + c.r_idx * c.step;
        c.dist = d_r;
        c.r_idx += stride;
    }
    true
}

fn refine_left_start(r: &ScanRange, step: f64, lo_dist: f64) -> f64 {
    let mut idx = if lo_dist < 0.0 {
        r.left
    } else {
        js_max(
            -1.0,
            js_min(r.left, ((r.home - r.lo - lo_dist) / step).floor()),
        )
    };
    while idx >= 0.0 && (r.lo + idx * step - r.home).abs() <= lo_dist {
        idx -= 1.0;
    }
    while idx < r.left && (r.lo + (idx + 1.0) * step - r.home).abs() > lo_dist {
        idx += 1.0;
    }
    idx
}

fn refine_right_start(r: &ScanRange, step: f64, lo_dist: f64) -> f64 {
    let mut idx = if lo_dist < 0.0 {
        r.right
    } else {
        js_min(
            r.max_idx + 1.0,
            js_max(r.right, ((r.home + lo_dist - r.lo) / step).ceil()),
        )
    };
    while idx <= r.max_idx && (r.lo + idx * step - r.home).abs() <= lo_dist {
        idx += 1.0;
    }
    while idx > r.right && (r.lo + (idx - 1.0) * step - r.home).abs() > lo_dist {
        idx -= 1.0;
    }
    idx
}

fn scan_coarse(
    r: &ScanRange,
    ok: &mut dyn FnMut(f64) -> bool,
    phase1_limit: f64,
) -> Option<(f64, f64)> {
    let step = LABEL_RIM_STEP;
    let stride = LABEL_SLIDE_STRIDE;
    let mut c = Cursor {
        lo: r.lo,
        hi: r.hi,
        home: r.home,
        step,
        max_idx: r.max_idx,
        d_hi: (r.hi - r.home).abs(),
        hi_pending: true,
        l_idx: if r.left >= 0.0 {
            r.left - r.left % stride
        } else {
            -1.0
        },
        r_idx: if r.right <= r.max_idx {
            (r.right / stride).ceil() * stride
        } else {
            r.max_idx + 1.0
        },
        spot: 0.0,
        dist: 0.0,
    };
    while advance(&mut c, stride) {
        if c.dist >= phase1_limit {
            return None;
        }
        if ok(c.spot) {
            return Some((c.spot, c.dist));
        }
    }
    None
}

fn scan_fine(
    r: &ScanRange,
    first: f64,
    first_dist: f64,
    ok: &mut dyn FnMut(f64) -> bool,
    max_dist: f64,
) -> Option<f64> {
    let step = LABEL_RIM_STEP;
    let lo_dist = first_dist - LABEL_SLIDE_STRIDE * step;
    let d_hi = (r.hi - r.home).abs();
    let mut c = Cursor {
        lo: r.lo,
        hi: r.hi,
        home: r.home,
        step,
        max_idx: r.max_idx,
        d_hi,
        hi_pending: d_hi > lo_dist && d_hi <= first_dist,
        l_idx: refine_left_start(r, step, lo_dist),
        r_idx: refine_right_start(r, step, lo_dist),
        spot: 0.0,
        dist: 0.0,
    };
    while advance(&mut c, 1.0) {
        if c.dist >= max_dist {
            return None;
        }
        if c.spot == first || ok(c.spot) {
            return Some(c.spot);
        }
    }
    None
}

/// `nearestSpot`.
fn nearest_spot(
    lo: f64,
    hi: f64,
    home: f64,
    ok: &mut dyn FnMut(f64) -> bool,
    max_dist: f64,
) -> Option<f64> {
    let step = LABEL_RIM_STEP;
    if !(lo < hi) {
        return ((hi - home).abs() < max_dist && ok(hi)).then_some(hi);
    }
    let mut max_idx = ((hi - lo) / step).floor();
    while max_idx >= 0.0 && lo + max_idx * step >= hi {
        max_idx -= 1.0;
    }
    while lo + (max_idx + 1.0) * step < hi {
        max_idx += 1.0;
    }
    let mid = ((home - lo) / step).floor();
    let range = ScanRange {
        lo,
        hi,
        home,
        max_idx,
        left: js_min(max_idx, mid),
        right: js_max(0.0, mid + 1.0),
    };
    let phase1_limit = max_dist + LABEL_SLIDE_STRIDE * step;
    let (first, first_dist) = scan_coarse(&range, ok, phase1_limit)?;
    scan_fine(&range, first, first_dist, ok, max_dist)
}

/// `slide`: the placed tag, and whether a head blocked a spot.
fn slide(
    room: Rect,
    track: &Track,
    g: f64,
    field: &Field<'_>,
    side: f64,
    max_dist: f64,
) -> (Option<Rect>, bool) {
    let Track {
        s,
        t,
        head_start,
        head_end,
        ..
    } = *track;
    let len = (t.x - s.x).hypot(t.y - s.y);
    if !(len > 0.0) {
        return (None, false);
    }
    let ux = (t.x - s.x) / len;
    let uy = (t.y - s.y) / len;
    let ax = ux.abs();
    let ay = uy.abs();
    let rw2 = room.width / 2.0;
    let rh2 = room.height / 2.0;
    let ghw = rw2 + g;
    let ghh = rh2 + g;
    let half = if side == 0.0 {
        js_min(
            if ax > 0.0 { ghw / ax } else { f64::INFINITY },
            if ay > 0.0 { ghh / ay } else { f64::INFINITY },
        )
    } else {
        0.0
    };
    let lo = if side == 0.0 { half + head_start } else { 0.0 };
    let hi = if side == 0.0 {
        len - half - head_end
    } else {
        len
    };
    if lo > hi {
        return (None, false);
    }
    let home = (room.x + rw2 - s.x) * ux + (room.y + rh2 - s.y) * uy;
    let off = side * (ghw * ay + ghh * ax);
    let h_start = head_box(s, ux, uy, ghw, ghh, track.reach_start);
    let h_end = head_box(t, -ux, -uy, ghw, ghh, track.reach_end);
    let mut blocked = false;
    let k = nearest_spot(
        lo,
        hi,
        home,
        &mut |spot| {
            let x = s.x + ux * spot - uy * off - rw2;
            let y = s.y + uy * spot + ux * off - rh2;
            let cx = x + rw2;
            let cy = y + rh2;
            if h_start
                .as_ref()
                .is_some_and(|h| hits_head(cx, cy, ux, uy, h))
                || h_end.as_ref().is_some_and(|h| hits_head(cx, cy, ux, uy, h))
            {
                blocked = true;
                return false;
            }
            clear(x - g, y - g, x + room.width + g, y + room.height + g, field)
        },
        max_dist,
    );
    match k {
        None => (None, blocked),
        Some(k) => (
            Some(Rect {
                x: s.x + ux * k - uy * off - rw2,
                y: s.y + uy * k + ux * off - rh2,
                ..room
            }),
            blocked,
        ),
    }
}

fn apart(a: &Rect, b: &Rect) -> f64 {
    (a.x + a.width / 2.0 - b.x - b.width / 2.0).powi(2)
        + (a.y + a.height / 2.0 - b.y - b.height / 2.0).powi(2)
}

/// `beside`.
fn beside(room: Rect, track: &Track, field: &Field<'_>) -> Option<Rect> {
    let g = LABEL_CLEARANCE;
    let Some(one) = slide(room, track, g, field, -1.0, f64::INFINITY).0 else {
        return slide(room, track, g, field, 1.0, f64::INFINITY).0;
    };
    let Track { s, t, .. } = *track;
    let len = (t.x - s.x).hypot(t.y - s.y);
    if !(len > 0.0) {
        return Some(one);
    }
    let ux = (t.x - s.x) / len;
    let uy = (t.y - s.y) / len;
    let abs_off = (room.width / 2.0 + g) * uy.abs() + (room.height / 2.0 + g) * ux.abs();
    let p_off = -(room.x + room.width / 2.0 - s.x) * uy + (room.y + room.height / 2.0 - s.y) * ux;
    let max_d2 = apart(&one, &room) - (abs_off - p_off) * (abs_off - p_off);
    if !(max_d2 > 0.0) {
        return Some(one);
    }
    let Some(other) = slide(room, track, g, field, 1.0, max_d2.sqrt() + 1e-6).0 else {
        return Some(one);
    };
    Some(if apart(&other, &room) < apart(&one, &room) {
        other
    } else {
        one
    })
}

const NO_HEAD: MarkerReach = MarkerReach {
    back: 0.0,
    side: 0.0,
};

/// `clearTag`.
fn clear_tag(room: Rect, track: &Track, field: &Field<'_>) -> Rect {
    if clear(
        room.x,
        room.y,
        room.x + room.width,
        room.y + room.height,
        field,
    ) {
        return room;
    }
    let g = LABEL_CLEARANCE;
    let cleared = slide(room, track, g, field, 0.0, f64::INFINITY);
    if let Some(p) = cleared.0 {
        return p;
    }
    let tight = slide(room, track, 0.0, field, 0.0, f64::INFINITY);
    if let Some(p) = tight.0 {
        return p;
    }
    if let Some(p) = beside(room, track, field) {
        return p;
    }
    if !cleared.1 && !tight.1 {
        return room;
    }
    let tips = Track {
        reach_start: NO_HEAD,
        reach_end: NO_HEAD,
        ..*track
    };
    if cleared.1 {
        if let Some(p) = slide(room, &tips, g, field, 0.0, f64::INFINITY).0 {
            return p;
        }
    }
    if tight.1 {
        if let Some(p) = slide(room, &tips, 0.0, field, 0.0, f64::INFINITY).0 {
            return p;
        }
    }
    room
}

/// `homesOf`: the edge's ends and the composites that hold both.
fn homes_of(si: Option<usize>, ei: Option<usize>, blocks: &[BlockNodeLayout]) -> Vec<usize> {
    let mut homes = Vec::new();
    if let Some(s) = si {
        homes.push(s);
    }
    if let Some(e) = ei {
        if !homes.contains(&e) {
            homes.push(e);
        }
    }
    let (Some(si), Some(ei)) = (si, ei) else {
        return homes;
    };
    if blocks[si].parent.is_none() && blocks[ei].parent.is_none() {
        return homes;
    }
    let mut lineage = Vec::new();
    let mut at = Some(si);
    while let Some(a) = at {
        lineage.push(a);
        at = blocks[a].parent;
    }
    let mut at = Some(ei);
    while let Some(a) = at {
        if lineage.contains(&a) && !homes.contains(&a) {
            homes.push(a);
        }
        at = blocks[a].parent;
    }
    homes
}

/// A box a candidate tag can be tested in (`SweepBox`).
#[derive(Clone, Copy)]
struct Sweep {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn meets(b: &Rect, q: &Sweep) -> bool {
    q.x0 < b.x + b.width && b.x < q.x1 && q.y0 < b.y + b.height && b.y < q.y1
}

/// `sweepBounds`.
fn sweep_bounds(room: &Rect, s: Point, t: Point) -> Sweep {
    let len = (t.x - s.x).hypot(t.y - s.y);
    if !(len > 0.0) {
        return Sweep {
            x0: room.x,
            y0: room.y,
            x1: room.x + room.width,
            y1: room.y + room.height,
        };
    }
    let g = LABEL_CLEARANCE;
    let hw = room.width / 2.0 + g;
    let hh = room.height / 2.0 + g;
    let ax = (t.x - s.x).abs() / len;
    let ay = (t.y - s.y).abs() / len;
    let max_off = hw * ay + hh * ax;
    let pad_x = hw + ay * max_off;
    let pad_y = hh + ax * max_off;
    Sweep {
        x0: js_min(room.x, js_min(s.x, t.x) - pad_x),
        y0: js_min(room.y, js_min(s.y, t.y) - pad_y),
        x1: js_max(room.x + room.width, js_max(s.x, t.x) + pad_x),
        y1: js_max(room.y + room.height, js_max(s.y, t.y) + pad_y),
    }
}

/// The spatial index over drawn blocks (`SpatialGrid`): only an optimisation.
struct Spatial {
    origin_x: f64,
    origin_y: f64,
    max_x: f64,
    max_y: f64,
    cols: f64,
    rows: f64,
    inv_w: f64,
    inv_h: f64,
    buckets: Vec<Vec<usize>>,
    large: Vec<usize>,
    seen: Vec<u32>,
    query: u32,
}

fn clamp_cell(v: f64, origin: f64, inv: f64, limit: f64) -> f64 {
    js_max(0.0, js_min(limit, ((v - origin) * inv).floor()))
}

impl Spatial {
    fn build(blocks: &[BlockNodeLayout]) -> Option<Spatial> {
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        let (mut sum_w, mut sum_h, mut count) = (0.0, 0.0, 0.0);
        for b in blocks {
            if b.outline.is_none() {
                continue;
            }
            let r = b.box_;
            min_x = js_min(min_x, r.x);
            min_y = js_min(min_y, r.y);
            max_x = js_max(max_x, r.x + r.width);
            max_y = js_max(max_y, r.y + r.height);
            sum_w += r.width;
            sum_h += r.height;
            count += 1.0;
        }
        if count == 0.0 {
            return None;
        }
        let span_x = max_x - min_x;
        let span_y = max_y - min_y;
        let cell_w = js_max(1.0, (sum_w / count) * 2.0);
        let cell_h = js_max(1.0, (sum_h / count) * 2.0);
        let cols = js_max(1.0, js_min(SPATIAL_MAX_DIM, (span_x / cell_w).ceil()));
        let rows = js_max(1.0, js_min(SPATIAL_MAX_DIM, (span_y / cell_h).ceil()));
        let mut s = Spatial {
            origin_x: min_x,
            origin_y: min_y,
            max_x,
            max_y,
            cols,
            rows,
            inv_w: if span_x > 0.0 { cols / span_x } else { 0.0 },
            inv_h: if span_y > 0.0 { rows / span_y } else { 0.0 },
            buckets: vec![Vec::new(); (cols * rows) as usize],
            large: Vec::new(),
            seen: vec![0; blocks.len()],
            query: 0,
        };
        for (i, b) in blocks.iter().enumerate() {
            if b.outline.is_none() {
                continue;
            }
            let r = b.box_;
            let cx0 = clamp_cell(r.x, s.origin_x, s.inv_w, s.cols - 1.0);
            let cx1 = clamp_cell(r.x + r.width, s.origin_x, s.inv_w, s.cols - 1.0);
            let cy0 = clamp_cell(r.y, s.origin_y, s.inv_h, s.rows - 1.0);
            let cy1 = clamp_cell(r.y + r.height, s.origin_y, s.inv_h, s.rows - 1.0);
            if (cx1 - cx0 + 1.0) * (cy1 - cy0 + 1.0) > SPATIAL_OVERFLOW_CELLS {
                s.large.push(i);
                continue;
            }
            for cy in cy0 as usize..=cy1 as usize {
                for cx in cx0 as usize..=cx1 as usize {
                    s.buckets[cy * s.cols as usize + cx].push(i);
                }
            }
        }
        Some(s)
    }

    fn query(&mut self, blocks: &[BlockNodeLayout], q: &Sweep, out: &mut Vec<usize>) {
        out.clear();
        if q.x1 <= self.origin_x
            || q.x0 >= self.max_x
            || q.y1 <= self.origin_y
            || q.y0 >= self.max_y
        {
            return;
        }
        self.query += 1;
        let cx0 = clamp_cell(q.x0, self.origin_x, self.inv_w, self.cols - 1.0) as usize;
        let cx1 = clamp_cell(q.x1, self.origin_x, self.inv_w, self.cols - 1.0) as usize;
        let cy0 = clamp_cell(q.y0, self.origin_y, self.inv_h, self.rows - 1.0) as usize;
        let cy1 = clamp_cell(q.y1, self.origin_y, self.inv_h, self.rows - 1.0) as usize;
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                for &i in &self.buckets[cy * self.cols as usize + cx] {
                    if self.seen[i] == self.query {
                        continue;
                    }
                    self.seen[i] = self.query;
                    if meets(&blocks[i].box_, q) {
                        out.push(i);
                    }
                }
            }
        }
        for &i in &self.large {
            if meets(&blocks[i].box_, q) {
                out.push(i);
            }
        }
    }
}

/// `clearTags`: every straight edge's tag placed by `clearTag`.
fn clear_tags(
    model: &BlockModel,
    edges: &mut [BlockEdgeLayout],
    blocks: &[BlockNodeLayout],
    index_by_id: &HashMap<&str, usize>,
    ctx: &RenderContext<'_>,
) {
    let labelled = edges
        .iter()
        .filter(|e| !e.is_loop && e.label.is_some())
        .count();
    if labelled == 0 {
        return;
    }
    let heads: Arrowheads = arrowheads(&ctx.theme);
    let mut grid = if labelled > 1 && blocks.len() > SPATIAL_MIN_BLOCKS {
        Spatial::build(blocks)
    } else {
        None
    };
    let mut nearby = Vec::new();
    for e in edges.iter_mut() {
        if e.is_loop {
            continue;
        }
        let Some(label) = &mut e.label else {
            continue;
        };
        let me = &model.edges[e.edge];
        let s = e.points[0];
        let t = e.points[e.points.len() - 1];
        let sweep = sweep_bounds(&label.rect, s, t);
        match &mut grid {
            Some(grid) => grid.query(blocks, &sweep, &mut nearby),
            None => {
                nearby.clear();
                for (i, b) in blocks.iter().enumerate() {
                    if b.outline.is_some() && meets(&b.box_, &sweep) {
                        nearby.push(i);
                    }
                }
            }
        }
        let track = Track {
            s,
            t,
            head_start: marker_trim(me.arrow_start, &heads),
            head_end: marker_trim(me.arrow_end, &heads),
            reach_start: marker_reach(me.arrow_start, &heads),
            reach_end: marker_reach(me.arrow_end, &heads),
        };
        let homes = homes_of(
            index_by_id.get(me.start.as_str()).copied(),
            index_by_id.get(me.end.as_str()).copied(),
            blocks,
        );
        let field = Field {
            blocks,
            nearby: &nearby,
            homes: &homes,
        };
        label.rect = clear_tag(label.rect, &track, &field);
    }
}
