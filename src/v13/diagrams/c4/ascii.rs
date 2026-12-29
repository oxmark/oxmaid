//! The C4 diagram's text output, `src/ascii.ts` and `src/ascii/draw.ts`: the layout, in px with
//! its text measured in cells, drawn cell by cell, its relations routed again around the boxes.

mod grid;
mod label;
mod route;
mod text;

use std::collections::HashMap;

use self::grid::{CellSet, Grid};
use self::label::relation_label;
use self::route::{route_line, Bounds, RouteBudget, RouteField, RouteRequest};
use self::text::{cut, fit, lines_of, Written};
use super::layout::{layout, BoundaryOut, C4Layout, ElementOut, End, Placed, RelationOut};
use super::route::RouteKind;
use super::shapes::{Form, Rect};
use super::C4Model;
use crate::v13::core::ascii::{
    arm_of, cell, cell_width, check_cell_work, draw_box, draw_frame, draw_text, glyph_for,
    opposite, BoxOptions, BoxShape, Canvas, Cell, CellRect, Dir4, GlyphSet, DX, DY,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::js_trim;
use crate::v13::shared::ascii::{dir_of, finish};
use crate::Result;

/// `ROUTE_BUDGET`: the work the lines and the labels take before they are drawn plainly.
const ROUTE_BUDGET: i64 = 1_000_000;
/// `ROUTE_MARGIN`: the cells around the drawing that a line may use.
const ROUTE_MARGIN: i64 = 3;
/// The most cells the drawing's boxes may span: what a canvas holds.
const MAX_CELLS: usize = 8_000_000;

/// `Line`: a relation's cells, and the direction from each end into its box.
struct Line<'a> {
    rel: &'a RelationOut,
    cells: Vec<Cell>,
    start_into: Dir4,
    end_into: Dir4,
}

/// `Pen`.
struct Pen {
    canvas: Canvas,
    glyphs: &'static GlyphSet,
    grid: Grid,
    ellipsis: &'static str,
    /// What no label may cover.
    label_blocks: CellSet,
    /// The boundaries' borders.
    frame_cells: CellSet,
    budget: RouteBudget,
    /// The labels wrap.
    wrap: bool,
}

fn floor_half(n: i64) -> i64 {
    n.div_euclid(2)
}

impl Pen {
    /// `centred`.
    fn centred(&self, r: &CellRect, lines: &[String], top: i64, out: &mut Vec<Written>) {
        for (y, line) in (top..).zip(lines) {
            let text = cut(line, r.width - 4, self.ellipsis, false);
            out.push(Written {
                x: r.x + floor_half(r.width - cell_width(&text)),
                y,
                text,
            });
        }
    }

    /// `headerText`: a boundary's label on its top border, its type and description below.
    fn header_text(&self, b: &BoundaryOut, out: &mut Vec<Written>) {
        let r = self.grid.rect(&b.rect);
        let label = lines_of(b.label.as_ref()).join(" ");
        let label = js_trim(&label);
        if !label.is_empty() && r.width >= 5 {
            let text = cut(label, r.width - 4, self.ellipsis, false);
            let width = cell_width(&text) + 2;
            out.push(Written {
                x: r.x + 1 + floor_half(r.width - 2 - width),
                y: r.y,
                text: format!(" {text} "),
            });
        }
        let last = self.grid.row(b.rect.y + b.head).min(r.y + r.height - 2);
        let mut rest = lines_of(b.ty.as_ref());
        rest.extend(lines_of(b.descr.as_ref()));
        let lines = fit(rest, last - r.y, r.width - 4, self.ellipsis);
        self.centred(&r, &lines, r.y + 1, out);
    }

    /// `elementText`.
    fn element_text(&self, e: &ElementOut, out: &mut Vec<Written>) {
        let r = self.grid.rect(&e.rect);
        let parts = || [&e.name, &e.ty, &e.descr].into_iter().flatten();
        let (Some(first), Some(end)) = (parts().next(), parts().last()) else {
            return;
        };
        let lines = parts().flat_map(|p| lines_of(Some(p))).collect();
        let lines = fit(lines, r.height - 2, r.width - 4, self.ellipsis);
        let rows = self.grid.row(first.y) + self.grid.row(end.y + end.height);
        let count = lines.len() as i64;
        let top = cell(rows as f64 / 2.0 - count as f64 / 2.0);
        let top = top.min(r.y + r.height - 1 - count).max(r.y + 1);
        self.centred(&r, &lines, top, out);
    }

    /// `titleText`.
    fn title_text(&self, title: Option<&Placed>, out: &mut Vec<Written>) {
        let Some(title) = title else {
            return;
        };
        let centre = self.grid.col(title.x + title.width / 2.0);
        for (y, text) in (self.grid.row(title.y)..).zip(lines_of(Some(title))) {
            let x = (centre - cell_width(&text) / 2).max(0);
            out.push(Written { x, y, text });
        }
    }

    fn write(&mut self, texts: &[Written]) {
        for t in texts {
            draw_text(&mut self.canvas, t.x, t.y, &t.text);
        }
    }

    /// `requestOf`.
    fn request_of(&self, rel: &RelationOut, from: &EndBox, to: &EndBox) -> RouteRequest {
        let at = |p: (f64, f64)| self.grid.at(p.0, p.1);
        let mut guide: Vec<(f64, f64)> = rel.points.iter().map(|&p| at(p)).collect();
        let (first, last) = (guide[0], guide[guide.len() - 1]);
        let start_into = into(&rel.start, &from.px);
        let end_into = into(&rel.end, &to.px);
        let start = outside(&from.cells, start_into, first);
        let mut end = outside(&to.cells, end_into, last);
        if rel.kind == RouteKind::Loop && end == start {
            let below = start.y + 1 < to.cells.y + to.cells.height - 1;
            end.y = start.y + if below { 1 } else { -1 };
        }
        if let Some([a, b]) = rel.controls {
            guide = vec![first, at(a), at(b), last];
        }
        RouteRequest {
            start,
            start_into,
            end,
            end_into,
            guide,
        }
    }

    /// `drawLine`.
    fn draw_line(&mut self, line: &Line<'_>) {
        let cells = &line.cells;
        for (k, &c) in cells.iter().enumerate() {
            let last = k + 1 == cells.len();
            let mut arms = 0;
            if k > 0 {
                arms |= arm_of(dir_of(c, cells[k - 1]), 1);
            }
            if !last {
                arms |= arm_of(dir_of(c, cells[k + 1]), 1);
            }
            if k == 0 && !line.rel.start_arrow {
                arms |= arm_of(line.start_into, 1);
            }
            if last && !line.rel.end_arrow {
                arms |= arm_of(line.end_into, 1);
            }
            if let Some(glyph) = glyph_for(arms, self.glyphs) {
                self.canvas.draw(c.x, c.y, glyph);
            }
        }
    }

    /// `drawEnds`.
    fn draw_ends(&mut self, line: &Line<'_>) {
        let (first, last) = (line.cells[0], line.cells[line.cells.len() - 1]);
        for (c, d, arrow) in [
            (first, line.start_into, line.rel.start_arrow),
            (last, line.end_into, line.rel.end_arrow),
        ] {
            let i = usize::from(d);
            if arrow {
                self.canvas.set(c.x, c.y, self.glyphs.head[i]);
                self.label_blocks.add(c.x, c.y);
            } else if let Some(tee) = glyph_for(arm_of(opposite(d), 1), self.glyphs) {
                self.canvas.draw(c.x + DX[i], c.y + DY[i], tee);
            }
        }
    }
}

/// `EndBox`: a relation's end box, in px and in cells.
struct EndBox {
    px: Rect,
    cells: CellRect,
}

fn sign(v: f64) -> i64 {
    i64::from(v > 0.0) - i64::from(v < 0.0)
}

/// `into`: the direction a relation enters its box in.
fn into(end: &End, r: &Rect) -> Dir4 {
    let (cx, cy) = (r.x + r.width / 2.0, r.y + r.height / 2.0);
    let gap = |d: Dir4| {
        let (dx, dy) = (DX[usize::from(d)] as f64, DY[usize::from(d)] as f64);
        if dx != 0.0 {
            (end.x - (cx - (dx * r.width) / 2.0)).abs()
        } else {
            (end.y - (cy - (dy * r.height) / 2.0)).abs()
        }
    };
    let least = (0..4).map(gap).fold(f64::INFINITY, f64::min);
    let near = |d: Dir4| gap(d) - least < 1e-6;
    let level = end.dx.abs() >= end.dy.abs();
    let pointed = (0..4).find(|&d| {
        let i = usize::from(d);
        if level {
            DX[i] != 0 && DX[i] == sign(end.dx)
        } else {
            DY[i] != 0 && DY[i] == sign(end.dy)
        }
    });
    pointed
        .filter(|&d| near(d))
        .or_else(|| (0..4).find(|&d| near(d)))
        .unwrap_or(0)
}

/// `outside`: the cell just outside `r` that a line entering it in direction `d` ends on.
fn outside(r: &CellRect, d: Dir4, p: (f64, f64)) -> Cell {
    let (dx, dy) = (DX[usize::from(d)], DY[usize::from(d)]);
    let across = |from: i64, size: i64, step: i64| if step > 0 { from - 1 } else { from + size };
    let along = |v: f64, from: i64, size: i64| cell(v).min(from + size - 2).max(from + 1);
    Cell::new(
        if dx == 0 {
            along(p.0, r.x, r.width)
        } else {
            across(r.x, r.width, dx)
        },
        if dy == 0 {
            along(p.1, r.y, r.height)
        } else {
            across(r.y, r.height, dy)
        },
    )
}

/// `routeBounds`: where the lines may go.
fn route_bounds(rects: &[CellRect], requests: &[(&RelationOut, RouteRequest)]) -> Bounds {
    let mut b = Bounds::EMPTY;
    for r in rects {
        b.grow(r.x, r.y);
        b.grow(r.right(), r.bottom());
    }
    for (_, req) in requests {
        b.grow(req.start.x, req.start.y);
        b.grow(req.end.x, req.end.y);
        for p in &req.guide {
            b.grow(cell(p.0), cell(p.1));
        }
    }
    Bounds {
        x0: (b.x0 - ROUTE_MARGIN).max(0),
        y0: (b.y0 - ROUTE_MARGIN).max(0),
        x1: b.x1 + ROUTE_MARGIN,
        y1: b.y1 + ROUTE_MARGIN,
    }
}

/// The boundaries' borders, on the canvas and in the way of the lines.
fn draw_frames(pen: &mut Pen, field: &mut RouteField, model: &C4Model, layout: &C4Layout) {
    for b in &layout.boundaries {
        let r = pen.grid.rect(&b.rect);
        let node = model.boundaries[b.index].node_kind.is_some();
        let glyphs = pen.glyphs;
        let stroke = if node { &glyphs.solid } else { &glyphs.dotted };
        draw_frame(&mut pen.canvas, stroke, &r);
        pen.frame_cells.border(&r);
        let (right, bottom) = (r.right(), r.bottom());
        for x in r.x + 1..right {
            field.frame_level.add(x, r.y);
            field.frame_level.add(x, bottom);
        }
        for y in r.y + 1..bottom {
            field.frame_upright.add(r.x, y);
            field.frame_upright.add(right, y);
        }
        for (x, y) in [(r.x, r.y), (right, r.y), (r.x, bottom), (right, bottom)] {
            field.blocked.add(x, y);
        }
    }
}

/// The relations with both ends drawn, each with the route it asks for.
fn requests_of<'a>(
    pen: &Pen,
    model: &C4Model,
    layout: &'a C4Layout,
) -> Vec<(&'a RelationOut, RouteRequest)> {
    let mut boxes: HashMap<&str, EndBox> = HashMap::new();
    // An element first, then a boundary; the first of an alias.
    let elements = layout.elements.iter();
    let elements = elements.map(|e| (&model.elements[e.index].alias, e.rect));
    let boundaries = layout.boundaries.iter();
    let boundaries = boundaries.map(|b| (&model.boundaries[b.index].alias, b.rect));
    for (alias, px) in elements.chain(boundaries) {
        boxes.entry(alias).or_insert_with(|| EndBox {
            px,
            cells: pen.grid.rect(&px),
        });
    }
    let relations = layout.relations.iter();
    relations
        .filter_map(|r| {
            let rel = &model.relations[r.index];
            let from = boxes.get(rel.from.as_str())?;
            let to = boxes.get(rel.to.as_str())?;
            Some((r, pen.request_of(r, from, to)))
        })
        .collect()
}

pub(crate) fn ascii(model: &C4Model, ctx: &RenderContext<'_>) -> Result<String> {
    draw(model, &layout(model, ctx), ctx)
}

/// `drawC4`: `model` where `layout` places it.
pub(super) fn draw(model: &C4Model, layout: &C4Layout, ctx: &RenderContext<'_>) -> Result<String> {
    let glyphs = ctx.ascii.glyphs();
    let mut pen = Pen {
        canvas: Canvas::new(),
        glyphs,
        grid: Grid::new(ctx.units.px_per_unit),
        ellipsis: if glyphs.unicode { "…" } else { "..." },
        label_blocks: CellSet::default(),
        frame_cells: CellSet::default(),
        budget: RouteBudget::new(ROUTE_BUDGET.min(ctx.limits.max_layout_work as i64)),
        wrap: layout.labels_wrap,
    };
    let frames = layout.boundaries.iter().map(|b| pen.grid.rect(&b.rect));
    let mut rects: Vec<CellRect> = frames.collect();
    let shapes: Vec<CellRect> = layout
        .elements
        .iter()
        .map(|e| pen.grid.rect(&e.rect))
        .collect();
    rects.extend(&shapes);
    let columns = rects.iter().map(|r| r.right() + 1).max().unwrap_or(0);
    let rows = rects.iter().map(|r| r.bottom() + 1).max().unwrap_or(0);
    check_cell_work(columns as f64 * rows as f64, MAX_CELLS)?;

    let mut field = RouteField::default();
    draw_frames(&mut pen, &mut field, model, layout);
    for r in &shapes {
        field.blocked.rect(r);
    }
    let mut headers = Vec::new();
    for b in &layout.boundaries {
        pen.header_text(b, &mut headers);
    }
    pen.title_text(layout.title.as_ref(), &mut headers);
    for t in &headers {
        for x in t.x..t.x + cell_width(&t.text) {
            field.blocked.add(x, t.y);
            pen.label_blocks.add(x, t.y);
        }
    }

    let requests = requests_of(&pen, model, layout);
    for (_, req) in &requests {
        field.ends.add(req.start.x, req.start.y);
        field.ends.add(req.end.x, req.end.y);
    }
    let bounds = route_bounds(&rects, &requests);
    let mut line_cells = CellSet::default();
    let mut lines = Vec::with_capacity(requests.len());
    for (rel, req) in &requests {
        let cells = route_line(req, &field, &bounds, &mut pen.budget);
        for pair in cells.windows(2) {
            let used = if pair[0].y == pair[1].y {
                &mut field.level
            } else {
                &mut field.upright
            };
            used.add(pair[0].x, pair[0].y);
            used.add(pair[1].x, pair[1].y);
        }
        for c in &cells {
            line_cells.add(c.x, c.y);
        }
        lines.push(Line {
            rel,
            cells,
            start_into: req.start_into,
            end_into: req.end_into,
        });
    }

    for line in &lines {
        pen.draw_line(line);
    }
    for r in &shapes {
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                pen.canvas.set(x, y, ' ');
            }
        }
        pen.label_blocks.rect(r);
    }
    for (e, r) in layout.elements.iter().zip(&shapes) {
        let form = match e.shape {
            Form::Person | Form::Rounded => BoxShape::Rounded,
            Form::Cyl => BoxShape::Caps,
            Form::FrRect => BoxShape::DoubleSide,
            _ => BoxShape::Square,
        };
        let options = BoxOptions {
            form,
            ..BoxOptions::default()
        };
        draw_box(&mut pen.canvas, glyphs, r, &options);
    }
    for line in &lines {
        pen.draw_ends(line);
    }
    for e in &layout.elements {
        pen.element_text(e, &mut headers);
    }
    pen.write(&headers);
    for line in &lines {
        relation_label(&mut pen, line, &line_cells);
    }
    finish(&pen.canvas, None, None)
}
