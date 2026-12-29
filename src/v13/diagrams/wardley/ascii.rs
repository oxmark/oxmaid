//! The Wardley map's text output, `src/ascii.ts` and `src/ascii/{legend,positions}.ts`: the map
//! in cells, a number for each cell that holds marks, everything else listed under it.

use std::collections::HashMap;

use super::layout::{layout, WardleyLayout};
use super::{Flow, Label, WardleyModel};
use crate::v13::core::ascii::{
    cell_width, draw_text, Canvas, Cell, CellBudget, Dir4, GlyphSet, DOWN, LEFT, RIGHT, UP,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{js_number, js_round};
use crate::v13::core::text::{label_source, MeasuredLabel};
use crate::v13::shared::ascii::chart::{chart_label, draw_label};
use crate::v13::shared::ascii::{cell_label, label_cells, markdown_always};
use crate::Result;

/// The rows between the map's top and its axis.
const ROWS: i64 = 12;

/// `Mark`: something at a point of the map.
struct Mark<'a> {
    x: f64,
    y: f64,
    id: &'a str,
    label: MeasuredLabel,
    kind: String,
}

/// `Reference`: a mark's key, and the cell and the key of the marks it shares it with.
struct Reference {
    mark: usize,
    key: String,
    at: Cell,
    group: String,
}

/// `marksOf`: the components, then the trends' ends, the annotations, notes and accelerators.
fn marks_of<'a>(
    model: &'a WardleyModel,
    layout: &WardleyLayout,
    measure: impl Fn(&Label) -> MeasuredLabel,
) -> Vec<Mark<'a>> {
    let mut marks: Vec<Mark<'_>> = Vec::new();
    for (n, laid) in model.nodes.iter().zip(&layout.nodes) {
        let strategy = n.strategy.map_or("", |s| s.name());
        let inertia = if n.inertia { "inertia" } else { "" };
        let mut kind = vec![n.class.name(), strategy, inertia];
        kind.retain(|k| !k.is_empty());
        marks.push(Mark {
            x: n.x,
            y: n.y,
            id: &n.ast,
            label: laid.label.label.clone(),
            kind: kind.join(", "),
        });
    }
    for t in &model.trends {
        marks.push(Mark {
            x: t.target_x,
            y: t.target_y,
            id: &t.ast,
            label: measure(&Label::plain(t.node.as_str())),
            kind: "evolution destination".to_string(),
        });
    }
    for (kind, list) in [
        ("annotation", &model.annotations),
        ("note", &model.notes),
        ("accelerator", &model.accelerators),
        ("deaccelerator", &model.deaccelerators),
    ] {
        for p in list {
            marks.push(Mark {
                x: p.x,
                y: p.y,
                id: &p.ast,
                label: measure(&p.drawn),
                kind: if kind == "annotation" {
                    format!("annotation {}", js_number(p.number))
                } else {
                    kind.to_string()
                },
            });
        }
    }
    marks
}

/// `groupMarks`: the marks by cell, in the order the cells were first marked, each mark with
/// its key.
fn references(marks: &[Mark<'_>], width: i64, top: i64) -> Vec<Reference> {
    let mut groups: Vec<(Cell, Vec<usize>)> = Vec::new();
    let mut by_cell: HashMap<(i64, i64), usize> = HashMap::new();
    let stride = 1 + marks.len().to_string().len() as i64;
    let slots = (width - stride - 2).div_euclid(stride).max(1);
    for (i, mark) in marks.iter().enumerate() {
        let x = stride.saturating_mul(js_round(slots as f64 * mark.x / 100.0) as i64);
        let y = js_round(ROWS as f64 * (1.0 - mark.y / 100.0)) as i64;
        let (x, y) = (x.saturating_add(2), y.saturating_add(top));
        let group = *by_cell.entry((x, y)).or_insert_with(|| {
            groups.push((Cell::new(x, y), Vec::new()));
            groups.len() - 1
        });
        groups[group].1.push(i);
    }
    let mut refs = Vec::with_capacity(marks.len());
    for (g, (at, members)) in groups.iter().enumerate() {
        let group = (g + 1).to_string();
        for (i, &mark) in members.iter().enumerate() {
            refs.push(Reference {
                mark,
                key: if members.len() == 1 {
                    group.clone()
                } else {
                    format!("{group}.{}", i + 1)
                },
                at: *at,
                group: group.clone(),
            });
        }
    }
    refs
}

/// `Drawing`: the map's canvas and the rows under it, each its own canvas so that a long line
/// does not widen the others.
struct Drawing<'a> {
    canvas: Canvas,
    glyphs: &'a GlyphSet,
    budget: &'a CellBudget,
    /// The first row under the map.
    start: i64,
    legend: Vec<Option<Canvas>>,
    row: i64,
    crossings: Vec<Cell>,
}

impl Drawing<'_> {
    fn cross(&self) -> char {
        if self.glyphs.unicode {
            '╪'
        } else {
            'x'
        }
    }

    /// The canvas of a row under the map.
    fn under(&mut self, y: i64) -> &mut Canvas {
        let index = (y - self.start) as usize;
        if index >= self.legend.len() {
            self.legend.resize_with(index + 1, || None);
        }
        let budget = self.budget;
        self.legend[index].get_or_insert_with(|| Canvas::with_budget(budget))
    }

    fn put(&mut self, x: i64, y: i64, text: &str) {
        if y >= self.start {
            draw_text(self.under(y), x, 0, text);
        } else {
            draw_text(&mut self.canvas, x, y, text);
        }
    }

    /// Writes a label; gives the rows it takes.
    fn label(&mut self, x: i64, y: i64, label: &MeasuredLabel) -> i64 {
        if y < self.start {
            return draw_label(&mut self.canvas, x, y, label) - y;
        }
        for i in 0..label.lines.len() {
            let line = MeasuredLabel {
                lines: vec![label.lines[i].clone()],
                indents: label.indents.get(i).copied().into_iter().collect(),
                ..MeasuredLabel::default()
            };
            draw_label(self.under(y + i as i64), x, 0, &line);
        }
        label.lines.len().max(1) as i64
    }

    /// `routeCell`: a cell of a link; one that crosses another link is marked.
    fn route_cell(&mut self, x: i64, y: i64, glyph: char, across: bool) {
        let cross = self.cross();
        let g = self.glyphs;
        let other = if across {
            [g.solid.v, g.dotted.v]
        } else {
            [g.solid.h, g.dotted.h]
        };
        let previous = self.canvas.get(x, y);
        if previous == cross {
            return;
        }
        if other.contains(&previous) {
            self.canvas.set(x, y, cross);
            self.crossings.push(Cell::new(x, y));
        } else {
            self.canvas.draw(x, y, glyph);
        }
    }

    /// `path`: across from `a`, then down or up to `b`.
    fn path(&mut self, a: Cell, b: Cell, dashed: bool) {
        let g = if dashed {
            &self.glyphs.dotted
        } else {
            &self.glyphs.solid
        };
        for x in a.x.min(b.x) + 1..a.x.max(b.x) {
            self.route_cell(x, a.y, g.h, true);
        }
        for y in a.y.min(b.y) + 1..a.y.max(b.y) {
            self.route_cell(b.x, y, g.v, false);
        }
        if a.x != b.x && a.y != b.y {
            let turn = match (a.x < b.x, a.y < b.y) {
                (true, true) => g.tr,
                (true, false) => g.br,
                (false, true) => g.tl,
                (false, false) => g.bl,
            };
            self.canvas.draw(b.x, a.y, turn);
        }
    }

    /// `arrow`: the head of a line into `to`, whose key is `cells` wide.
    fn arrow(&mut self, from: Cell, to: Cell, cells: i64, horizontal: bool) {
        let (dx, dy) = ((to.x - from.x).signum(), (to.y - from.y).signum());
        let (x, y, dir): (i64, i64, Dir4) = if horizontal && dx != 0 {
            if dx > 0 {
                (to.x - 1, to.y, RIGHT)
            } else {
                (to.x + cells, to.y, LEFT)
            }
        } else if dy != 0 {
            (to.x, to.y - dy, if dy > 0 { DOWN } else { UP })
        } else {
            return;
        };
        let head = self.glyphs.head[usize::from(dir)];
        self.put(x, y, head.encode_utf8(&mut [0; 4]));
    }
}

/// `axes`: the axes from row `top` to `bottom`, their names, and the stages listed under them.
fn axes(d: &mut Drawing<'_>, layout: &WardleyLayout, width: i64, top: i64, bottom: i64) {
    let g = d.glyphs;
    d.label(0, top - 1, &layout.y_label.label);
    for y in top..=bottom {
        d.canvas.set(0, y, g.solid.v);
    }
    let line = g.solid.h.to_string().repeat((width - 2) as usize);
    let line = format!("{}{line}{}", g.solid.bl, g.head[usize::from(RIGHT)]);
    d.put(0, bottom + 1, &line);
    d.row = bottom + 2;
    d.row += d.label(0, d.row, &layout.x_label.label);
    let (left, chart_width) = layout.chart;
    let pct = |n: f64| js_number(js_round((n - left) / chart_width * 10000.0) / 100.0);
    for stage in &layout.stages {
        let span = format!("{}%-{}%  ", pct(stage.start), pct(stage.end));
        d.put(0, d.row, &span);
        d.row += d.label(cell_width(&span), d.row, &stage.label.label);
    }
}

/// A coordinate without the noise of its conversion: `Number(n.toPrecision(15))`.
fn coordinate(n: f64) -> String {
    js_number(format!("{n:.14e}").parse().unwrap_or(n))
}

pub(crate) fn ascii(model: &WardleyModel, ctx: &RenderContext<'_>) -> Result<String> {
    let layout = layout(model, ctx);
    let always = markdown_always(ctx.config);
    let measure = |l: &Label| {
        let source = label_source(&l.text, l.markdown, always);
        cell_label(&source, f64::INFINITY, Some(&ctx.inline))
    };
    let width = ctx.ascii.max_width.unwrap_or(52).clamp(8, 52);
    let title = layout.title.as_ref().map(|t| &t.label);
    let top = title.map_or(0, |t| t.lines.len() as i64) + 1;
    let marks = marks_of(model, &layout, measure);
    let refs = references(&marks, width, top);
    let by_id: HashMap<&str, &Reference> = refs.iter().map(|r| (marks[r.mark].id, r)).collect();
    let nodes: HashMap<&str, &Reference> = model
        .nodes
        .iter()
        .filter_map(|n| Some((n.id.as_str(), *by_id.get(n.ast.as_str())?)))
        .collect();
    let budget = CellBudget::new(ctx.limits.max_layout_work);
    let mut d = Drawing {
        canvas: Canvas::with_budget(&budget),
        glyphs: ctx.ascii.glyphs(),
        budget: &budget,
        start: top + ROWS + 2,
        legend: Vec::new(),
        row: 0,
        crossings: Vec::new(),
    };
    if let Some(title) = title {
        d.label(0, 0, title);
    }
    axes(&mut d, &layout, width, top, top + ROWS);

    // `key`
    for r in &refs {
        let m = &marks[r.mark];
        let at = format!("{}  [{}, {}]  ", r.key, coordinate(m.y), coordinate(m.x));
        d.put(0, d.row, &at);
        let x = cell_width(&at);
        let rows = d.label(x, d.row, &m.label);
        let after = x + label_cells(&m.label).0 + 2;
        d.put(after, d.row, &format!("({})", m.kind));
        d.row += rows;
    }

    // `links`: a link the map leaves out is only drawn between a component and its pipeline.
    let drawn: HashMap<&str, Option<&MeasuredLabel>> = layout
        .links
        .iter()
        .map(|l| (l.ast.as_str(), l.label.as_ref().map(|t| &t.label)))
        .collect();
    let parents: HashMap<&str, &str> = model
        .pipelines
        .iter()
        .flat_map(|p| p.components.iter().map(|c| (c.as_str(), p.node.as_str())))
        .collect();
    for l in &model.links {
        let label = drawn.get(l.ast.as_str());
        if label.is_none() && parents.get(l.source.as_str()) != Some(&l.target.as_str()) {
            continue;
        }
        let (Some(a), Some(b)) = (nodes.get(l.source.as_str()), nodes.get(l.target.as_str()))
        else {
            continue;
        };
        d.path(a.at, b.at, l.dashed);
        if l.flow != Some(Flow::Backward) {
            d.arrow(a.at, b.at, b.group.len() as i64, a.at.y == b.at.y);
        }
        if matches!(l.flow, Some(Flow::Backward | Flow::Bidirectional)) {
            d.arrow(b.at, a.at, a.group.len() as i64, a.at.x != b.at.x);
        }
        let mark = match l.flow {
            Some(Flow::Forward) => "+>",
            Some(Flow::Backward) => "+<",
            Some(Flow::Bidirectional) => "+<>",
            None if l.dashed => "-.->",
            None => "->",
        };
        let text = format!("{} {mark} {}", a.key, b.key);
        d.put(0, d.row, &text);
        let measured = match label.copied().flatten() {
            Some(label) => Some(label.clone()),
            None => l.drawn.as_ref().map(measure),
        };
        d.row += match measured {
            Some(label) => d.label(cell_width(&text) + 2, d.row, &label),
            None => 1,
        };
    }

    // `evolutions`
    for t in &model.trends {
        let (Some(a), Some(b)) = (nodes.get(t.node.as_str()), by_id.get(t.ast.as_str())) else {
            continue;
        };
        d.path(a.at, b.at, true);
        d.arrow(a.at, b.at, b.group.len() as i64, true);
        d.put(0, d.row, &format!("Evolve {} -> {}", a.key, b.key));
        d.row += 1;
    }

    // `pipelineRows`
    for p in &model.pipelines {
        let Some(parent) = nodes.get(p.node.as_str()) else {
            continue;
        };
        let names: Vec<String> = p
            .components
            .iter()
            .filter_map(|id| nodes.get(id.as_str()))
            .map(|n| format!("{} {}", n.key, chart_label(&marks[n.mark].label)))
            .collect();
        d.put(
            0,
            d.row,
            &format!("Pipeline {}  {}", parent.key, names.join(", ")),
        );
        d.row += 1;
    }

    for r in &refs {
        d.put(r.at.x, r.at.y, &r.group);
    }
    let cross = d.cross();
    if (d.crossings.iter()).any(|c| d.canvas.get(c.x, c.y) == cross) {
        d.put(0, d.row, &format!("{cross}  Crossing (separate links)"));
    }
    let mut out = d.canvas.text()?;
    for row in &d.legend {
        out.push('\n');
        if let Some(canvas) = row {
            out.push_str(&canvas.text()?);
        }
    }
    Ok(out)
}
