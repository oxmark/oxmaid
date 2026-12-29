//! The architecture diagram's text output, `src/ascii.ts` and `src/ascii/*.ts`: the services on
//! the grid their edges' sides name, the edges numbered and listed under the drawing.

use std::collections::{BTreeMap, HashMap};

use super::layout::{lside, prepare, ArchitectureLayout};
use super::{read_label, AlignDirection, ArchitectureModel, Side};
use crate::v13::core::ascii::{
    cell_width, check_cell_work, draw_box, draw_text, into_side, opposite, repair_routes,
    BoxOptions, Canvas, Cell, CellRect, Dir4, GlyphSet, DOWN, DX, DY, LEFT, RIGHT, UP,
};
use crate::v13::core::layout::compass::grid::{self, place_on_grid, Grid, GridEdge, GridInput};
use crate::v13::core::layout::types::{
    LayoutGraph, LayoutModel, LayoutModelEdge, LayoutModelGroup, LayoutModelNode, RoutePoint,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::text::label::{layout_label, LabelOptions, MeasuredLabel};
use crate::v13::shared::ascii::{cells_of, draw_line_cells, text_of, widest};
use crate::Result;

/// `outward`.
fn outward(side: Side) -> Dir4 {
    match side {
        Side::L => LEFT,
        Side::R => RIGHT,
        Side::T => UP,
        Side::B => DOWN,
    }
}

fn label_lines(label: &MeasuredLabel) -> impl Iterator<Item = String> + '_ {
    (0..label.lines.len()).map(|i| text_of(label, i))
}

/// `identity`: an id, and its title when it says something else.
fn identity(id: &str, label: Option<&MeasuredLabel>) -> Vec<String> {
    let title: Vec<String> = label.into_iter().flat_map(label_lines).collect();
    let named = title.is_empty() || (title.len() == 1 && title[0] == id);
    let own = (!named || title.is_empty()).then(|| id.to_string());
    own.into_iter().chain(title).collect()
}

/// `Labels`: the lines of each service and group, and of each edge.
struct Labels<'a> {
    by_id: HashMap<&'a str, Vec<String>>,
    edges: Vec<Vec<String>>,
}

impl<'a> Labels<'a> {
    fn of(
        model: &'a ArchitectureModel,
        layout: &ArchitectureLayout,
        ctx: &RenderContext<'_>,
    ) -> Labels<'a> {
        let mut by_id = HashMap::new();
        for (service, view) in model.services.iter().zip(&layout.nodes) {
            let mut lines = Vec::new();
            if let Some((text, markdown)) = &service.icon_text {
                let source = read_label(text, *markdown, layout.always);
                let options = LabelOptions {
                    markup: source.markup,
                    inline: Some(&ctx.inline),
                    ..LabelOptions::default()
                };
                let max = f64::INFINITY;
                let icon = layout_label(&source.text, &layout.font, max, &ctx.measurer, options);
                lines.extend(label_lines(&icon));
            }
            lines.extend(identity(&service.id, view.label.as_ref()));
            by_id.insert(service.id.as_str(), lines);
        }
        for (group, view) in model.groups.iter().zip(&layout.groups) {
            by_id.insert(group.id.as_str(), identity(&group.id, view.label.as_ref()));
        }
        let edges = layout.edges.iter();
        Labels {
            by_id,
            edges: edges
                .map(|e| e.label.iter().flat_map(label_lines).collect())
                .collect(),
        }
    }

    fn get(&self, id: &str) -> &[String] {
        self.by_id.get(id).map_or(&[], Vec::as_slice)
    }
}

/// `Endpoint`: the `slot`-th edge end on a side of a box.
struct Endpoint<'a> {
    id: &'a str,
    side: Side,
    slot: i64,
    /// On the border of the service's group.
    border: bool,
}

impl Endpoint<'_> {
    fn into(&self) -> Dir4 {
        into_side(lside(self.side))
    }
}

/// `Scene`: the boxes in cells, and the ends of the edges.
struct Scene<'a> {
    boxes: HashMap<&'a str, CellRect>,
    ends: Vec<[Endpoint<'a>; 2]>,
    /// By box, the edge ends on its sides.
    counts: HashMap<&'a str, [i64; 4]>,
    width: i64,
    height: i64,
}

/// `gridOf`.
fn grid_of(model: &ArchitectureModel, layout: &ArchitectureLayout) -> Grid {
    let index = |ids: &mut dyn Iterator<Item = &'_ str>| -> HashMap<String, usize> {
        ids.enumerate().map(|(i, id)| (id.to_string(), i)).collect()
    };
    let nodes = index(&mut layout.nodes.iter().map(|n| n.id.as_str()));
    let groups = index(&mut model.groups.iter().map(|g| g.id.as_str()));
    let parent = |id: &Option<String>| {
        let at = id.as_ref().and_then(|p| groups.get(p));
        at.map_or(-1, |&i| i as i64)
    };
    let services = model.services.iter().map(|s| &s.parent);
    let junctions = model.junctions.iter().map(|j| &j.parent);
    let node_parent: Vec<i64> = services.chain(junctions).map(parent).collect();
    let group_parent: Vec<i64> = model.groups.iter().map(|g| parent(&g.parent)).collect();
    let side = |s: Side| match s {
        Side::L => grid::LEFT,
        Side::R => grid::RIGHT,
        Side::T => grid::TOP,
        Side::B => grid::BOTTOM,
    };
    let edges: Vec<GridEdge> = model
        .edges
        .iter()
        .filter_map(|e| {
            Some(GridEdge {
                a: *nodes.get(&e.lhs_id)?,
                b: *nodes.get(&e.rhs_id)?,
                sa: side(e.lhs_dir),
                sb: side(e.rhs_dir),
            })
        })
        .collect();
    let mut hints = Vec::new();
    for a in &model.alignments {
        for pair in a.members.windows(2) {
            if let (Some(&from), Some(&to)) = (nodes.get(&pair[0]), nodes.get(&pair[1])) {
                hints.push(grid::Hint {
                    row: a.direction == AlignDirection::Row,
                    a: from,
                    b: to,
                });
            }
        }
    }
    place_on_grid(&GridInput {
        nodes: layout.nodes.len(),
        node_parent: &node_parent,
        group_parent: &group_parent,
        edges: &edges,
        hints: &hints,
    })
}

/// `ranks`: the cell of each column or row used, `pitch` apart.
fn ranks(values: impl Iterator<Item = i64>, pitch: i64, margin: i64) -> BTreeMap<i64, i64> {
    let mut out: BTreeMap<i64, i64> = values.map(|v| (v, 0)).collect();
    for (i, at) in (0..).zip(out.values_mut()) {
        *at = margin + i * pitch;
    }
    out
}

fn half_up(n: i64) -> i64 {
    (n + 1) / 2
}

impl<'a> Scene<'a> {
    /// `geometry`.
    fn of(
        model: &'a ArchitectureModel,
        layout: &ArchitectureLayout,
        labels: &Labels<'_>,
        gap: i64,
    ) -> Scene<'a> {
        let services = model.services.iter().map(|s| (&s.id, &s.parent));
        let junctions = model.junctions.iter().map(|j| (&j.id, &j.parent));
        let nodes: Vec<(&'a str, &'a Option<String>)> = services
            .chain(junctions)
            .map(|(id, parent)| (id.as_str(), parent))
            .collect();

        // `endsOf`.
        let parents: HashMap<&str, &'a Option<String>> = nodes.iter().copied().collect();
        let mut counts: HashMap<&'a str, [i64; 4]> = HashMap::new();
        let mut end = |node: &'a str, side: Side, border: bool| {
            let parent = parents.get(node).and_then(|p| p.as_deref());
            let id = parent.filter(|_| border).unwrap_or(node);
            let count = &mut counts.entry(id).or_default()[usize::from(outward(side))];
            *count += 1;
            Endpoint {
                id,
                side,
                slot: *count - 1,
                border,
            }
        };
        let ends = model
            .edges
            .iter()
            .map(|e| {
                [
                    end(&e.lhs_id, e.lhs_dir, e.lhs_group),
                    end(&e.rhs_id, e.rhs_dir, e.rhs_group),
                ]
            })
            .collect();

        let grid = grid_of(model, layout);
        let mut depths: HashMap<&str, i64> = HashMap::new();
        let (mut max_depth, mut title_height) = (0, 0);
        for g in &model.groups {
            let above = g.parent.as_deref().and_then(|p| depths.get(p));
            let depth = above.copied().unwrap_or(0) + 1;
            depths.insert(&g.id, depth);
            max_depth = max_depth.max(depth);
            title_height = title_height.max(labels.get(&g.id).len() as i64);
        }
        // `ports`: the cells of a side pair's edge ends, across then down.
        let ports = |id: &str| {
            let c = counts.get(id).copied().unwrap_or_default();
            let of = |a: Dir4, b: Dir4| 2 * c[usize::from(a)].max(c[usize::from(b)]) + 1;
            (of(UP, DOWN), of(LEFT, RIGHT))
        };
        let size = |id: &str| {
            let text = labels.get(id);
            let (across, down) = ports(id);
            (
                (widest(text) + 2).max(across),
                (text.len() as i64 + 2).max(down),
            )
        };
        let (mut width, mut height) = (1, 1);
        let groups = model.groups.iter().map(|g| g.id.as_str());
        for id in nodes.iter().map(|n| n.0).chain(groups) {
            let (w, h) = size(id);
            width = width.max(w);
            height = height.max(h);
        }
        let gx = width + 4 * max_depth + gap;
        let gy = height + 2 * (title_height + 2) * max_depth + gap;
        let rank = |nodes: &[i64], from: &[i64], span: &[i64], pitch: i64| {
            let groups = from.iter().zip(span).flat_map(|(&c, n)| [c, c + n - 1]);
            let values = nodes.iter().copied().chain(groups);
            ranks(values, pitch, half_up(pitch) + 2)
        };
        let x = rank(&grid.col, &grid.group_col, &grid.group_cols, gx);
        let y = rank(&grid.row, &grid.group_row, &grid.group_rows, gy);

        let mut boxes = HashMap::new();
        for (i, &(id, _)) in nodes.iter().enumerate() {
            let junction = i >= model.services.len();
            let (w, h) = if junction { (1, 1) } else { size(id) };
            let (cx, cy) = (x[&grid.col[i]], y[&grid.row[i]]);
            boxes.insert(id, CellRect::new(cx - w / 2, cy - h / 2, w, h));
        }
        for (i, g) in model.groups.iter().enumerate() {
            let outer = max_depth - depths[g.id.as_str()] + 1;
            let (col, row) = (grid.group_col[i], grid.group_row[i]);
            let xa = x[&col] - half_up(width) - 2 * outer;
            let xb = x[&(col + grid.group_cols[i] - 1)] + half_up(width) + 2 * outer;
            let ya = y[&row] - half_up(height) - (title_height + 2) * outer;
            let yb = y[&(row + grid.group_rows[i] - 1)] + half_up(height) + outer;
            let r = CellRect::new(xa, ya, xb - xa + 1, yb - ya + 1);
            boxes.insert(g.id.as_str(), r);
        }
        let most = |of: fn(&CellRect) -> i64| boxes.values().map(|r| of(r) + gap).max();
        let (width, height) = (most(|r| r.x + r.width), most(|r| r.y + r.height));
        Scene {
            boxes,
            ends,
            counts,
            width: width.unwrap_or(0).max(0),
            height: height.unwrap_or(0).max(0),
        }
    }

    /// `position`: the cell just outside a box where an edge ends.
    fn position(&self, end: &Endpoint<'_>) -> Cell {
        let r = &self.boxes[end.id];
        let dir = outward(end.side);
        let across = end.side.horizontal();
        let count = self.counts[end.id][usize::from(dir)];
        let span = if across { r.height } else { r.width };
        let middle = span / 2 + if end.border && across { 2 } else { 0 };
        let offset = if span == 1 {
            0
        } else {
            (middle + 2 * end.slot - count + 1).max(1).min(span - 2)
        };
        let (x, y) = match dir {
            LEFT => (r.x, r.y + offset),
            RIGHT => (r.right(), r.y + offset),
            UP => (r.x + offset, r.y),
            _ => (r.x + offset, r.bottom()),
        };
        Cell::new(x + DX[usize::from(dir)], y + DY[usize::from(dir)])
    }

    /// `seedRoutes` and `routesOf`: a first route for each edge, then repaired.
    fn routes(&self, mut graph: LayoutGraph) -> Result<Vec<Vec<Cell>>> {
        for g in &mut graph.groups {
            g.title = None;
        }
        for (e, [source, target]) in graph.edges.iter_mut().zip(&self.ends) {
            e.source = source.id.to_string();
            e.target = target.id.to_string();
        }
        graph.grid = Some(1.0);
        let mut placement = LayoutModel {
            width: self.width as f64,
            height: self.height as f64,
            ..LayoutModel::default()
        };
        let centre = |r: &CellRect| {
            (
                r.x as f64 + (r.width - 1) as f64 / 2.0,
                r.y as f64 + (r.height - 1) as f64 / 2.0,
                r.width as f64,
                r.height as f64,
            )
        };
        for n in &graph.nodes {
            let (x, y, width, height) = centre(&self.boxes[n.id.as_str()]);
            let node = LayoutModelNode {
                x,
                y,
                width,
                height,
            };
            placement.nodes.set(&n.id, node);
        }
        for g in &graph.groups {
            let (x, y, width, height) = centre(&self.boxes[g.id.as_str()]);
            let group = LayoutModelGroup {
                x,
                y,
                width,
                height,
                ..LayoutModelGroup::default()
            };
            placement.groups.set(&g.id, group);
        }
        for (e, [source, target]) in graph.edges.iter().zip(&self.ends) {
            let edge = LayoutModelEdge {
                points: seed(self, source, target),
                ports: (lside(source.side), lside(target.side)),
                label: None,
                start_label: None,
                end_label: None,
                curve: None,
                radius: None,
            };
            placement.edges.set(&e.id, edge);
        }
        let routes = repair_routes(&graph, &placement)?;
        let edges = graph.edges.iter();
        Ok(edges
            .map(|e| routes.get(&e.id).cloned().unwrap_or_default())
            .collect())
    }
}

/// `seed`: a route of at most two bends, one cell straight out of each box.
fn seed(scene: &Scene<'_>, a: &Endpoint<'_>, b: &Endpoint<'_>) -> Vec<RoutePoint> {
    let (s, t) = (scene.position(a), scene.position(b));
    let (u, v) = (usize::from(outward(a.side)), usize::from(outward(b.side)));
    let p = Cell::new(s.x + DX[u], s.y + DY[u]);
    let q = Cell::new(t.x + DX[v], t.y + DY[v]);
    let bends = match (a.side.horizontal(), b.side.horizontal()) {
        (true, true) => {
            let x = (p.x + q.x).div_euclid(2);
            [Some(Cell::new(x, p.y)), Some(Cell::new(x, q.y))]
        }
        (false, false) => {
            let y = (p.y + q.y).div_euclid(2);
            [Some(Cell::new(p.x, y)), Some(Cell::new(q.x, y))]
        }
        (true, false) => [Some(Cell::new(q.x, p.y)), None],
        (false, true) => [Some(Cell::new(p.x, q.y)), None],
    };
    let points = [s, p].into_iter().chain(bends.into_iter().flatten());
    points
        .chain([q, t])
        .map(|c| RoutePoint {
            x: c.x as f64,
            y: c.y as f64,
            h: true,
        })
        .collect()
}

/// `trimMargin`: moves the scene to the corner.
fn trim_margin(scene: &mut Scene<'_>, routes: &mut [Vec<Cell>]) {
    let corners = scene.boxes.values().map(|r| (r.x, r.y));
    let points = routes.iter().flatten().map(|p| (p.x, p.y));
    let least = corners
        .chain(points)
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)));
    let Some((left, top)) = least else {
        return;
    };
    for r in scene.boxes.values_mut() {
        r.x -= left;
        r.y -= top;
    }
    for p in routes.iter_mut().flatten() {
        p.x -= left;
        p.y -= top;
    }
}

/// `groupTitles`: each group's title where it has room, else under the drawing.
fn group_titles(
    canvas: &mut Canvas,
    model: &ArchitectureModel,
    scene: &Scene<'_>,
    labels: &Labels<'_>,
    legend: &mut Vec<String>,
) {
    for g in &model.groups {
        let r = &scene.boxes[g.id.as_str()];
        let lines = labels.get(&g.id);
        let width = widest(lines);
        let rows = r.y + 1..r.y + 1 + lines.len() as i64;
        let clear = |at: i64| {
            rows.clone()
                .all(|y| (at..at + width).all(|x| canvas.get(x, y) == ' '))
        };
        match (r.x + 1..r.x + r.width - width).find(|&at| clear(at)) {
            Some(at) => {
                for (y, line) in rows.zip(lines) {
                    draw_text(canvas, at, y, line);
                }
            }
            None => {
                legend.push(format!("group {} ({},{})", g.id, r.x, r.y));
                legend.extend_from_slice(lines);
            }
        }
    }
}

/// `edgeKey`: an edge's lines under the drawing.
fn edge_key(
    model: &ArchitectureModel,
    scene: &Scene<'_>,
    i: usize,
    label: &[String],
) -> Vec<String> {
    let e = &model.edges[i];
    let name = |end: &Endpoint<'_>| {
        let frame = if end.border { "group " } else { "" };
        format!("{frame}{}.{:?}", end.id, end.side)
    };
    let [a, b] = &scene.ends[i];
    let mut first = format!(
        "[{}] {} {}--{} {}",
        i + 1,
        name(a),
        if e.lhs_into { "<" } else { "" },
        if e.rhs_into { ">" } else { "" },
        name(b)
    );
    if let Some(line) = label.first() {
        first.push_str("  ");
        first.push_str(line);
    }
    let rest = label.iter().skip(1).map(|line| format!("    {line}"));
    std::iter::once(first).chain(rest).collect()
}

/// `markerLeft`: where a number of `length` cells goes on the route from `at`.
fn marker_left(
    canvas: &Canvas,
    glyphs: &GlyphSet,
    path: &[Cell],
    at: usize,
    length: usize,
) -> Option<i64> {
    let Cell { x, y } = path[at];
    if length == 1 && canvas.get(x, y) == glyphs.solid.v {
        return Some(x);
    }
    let dx = if path[at + 1].x < x { -1 } else { 1 };
    let fits = (0..)
        .zip(&path[at..at + length])
        .all(|(k, c)| c.x == x + k * dx && c.y == y && canvas.get(c.x, y) == glyphs.solid.h);
    fits.then_some(if dx > 0 { x } else { x - length as i64 + 1 })
}

/// `markRoute`: an edge's number on its route, near the middle.
fn mark_route(canvas: &mut Canvas, glyphs: &GlyphSet, path: &[Cell], i: usize) {
    let marker = (i + 1).to_string();
    let n = path.len();
    for offset in 0..n {
        let at = (n / 2 + offset) % n;
        if at == 0 || at + marker.len() > n - 1 {
            continue;
        }
        if let Some(left) = marker_left(canvas, glyphs, path, at, marker.len()) {
            draw_text(canvas, left, path[at].y, &marker);
            return;
        }
    }
}

pub(crate) fn ascii(model: &ArchitectureModel, ctx: &RenderContext<'_>) -> Result<String> {
    let (layout, graph) = prepare(model, ctx);
    let labels = Labels::of(model, &layout, ctx);
    let gap = match (ctx.ascii.max_width, ctx.ascii.roomy) {
        (Some(_), _) => 3,
        (None, true) => 9,
        (None, false) => 5,
    };
    let mut scene = Scene::of(model, &layout, &labels, gap);
    let area = scene.width as f64 * scene.height as f64;
    check_cell_work(area, ctx.limits.max_layout_work)?;
    let mut routes = scene.routes(graph)?;
    trim_margin(&mut scene, &mut routes);

    // `drawArchitecture`.
    let glyphs = ctx.ascii.glyphs();
    let mut canvas = Canvas::with_max(ctx.limits.max_layout_work);
    let groups = model.groups.iter().map(|g| &g.id);
    for id in groups.chain(model.services.iter().map(|s| &s.id)) {
        let r = &scene.boxes[id.as_str()];
        draw_box(&mut canvas, glyphs, r, &BoxOptions::default());
    }
    let mut legend = Vec::new();
    let paths: Vec<Vec<Cell>> = routes.iter().map(|r| cells_of(r)).collect();
    for (i, (e, path)) in model.edges.iter().zip(&paths).enumerate() {
        let [a, b] = &scene.ends[i];
        draw_line_cells(&mut canvas, glyphs, path, a.into(), b.into(), None, 1);
        let ends = [(path.first(), a, e.lhs_into), (path.last(), b, e.rhs_into)];
        for (p, end, arrow) in ends {
            let Some(p) = p else {
                continue;
            };
            let into = usize::from(end.into());
            let (x, y) = (p.x + DX[into], p.y + DY[into]);
            if canvas.get(x, y) != ' ' {
                canvas.set(x, y, glyphs.tee[usize::from(opposite(end.into()))]);
            }
            if arrow {
                canvas.set(p.x, p.y, glyphs.head[into]);
            }
        }
        legend.extend(edge_key(model, &scene, i, &labels.edges[i]));
    }
    group_titles(&mut canvas, model, &scene, &labels, &mut legend);
    for (i, path) in paths.iter().enumerate() {
        mark_route(&mut canvas, glyphs, path, i);
    }
    for j in &model.junctions {
        let r = &scene.boxes[j.id.as_str()];
        let mark = if glyphs.unicode { '●' } else { '*' };
        canvas.set(r.x, r.y, mark);
        legend.push(format!("{mark} {} ({},{})", j.id, r.x, r.y));
    }
    for s in &model.services {
        let r = &scene.boxes[s.id.as_str()];
        let lines = labels.get(&s.id);
        let top = r.y + (r.height - lines.len() as i64).div_euclid(2);
        for (y, line) in (top..).zip(lines) {
            let x = r.x + (r.width - cell_width(line)).div_euclid(2);
            draw_text(&mut canvas, x, y, line);
        }
    }
    let first = canvas.rows() + 1;
    for (y, line) in (first..).zip(&legend) {
        draw_text(&mut canvas, 0, y, line);
    }
    canvas.text()
}
