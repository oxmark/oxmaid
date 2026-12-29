//! The repair router: `packages/core/src/ascii/repair.ts`. The layered engine lays text out on
//! the grid, so what is left after snapping is local: edges sharing cells, runs along group
//! frames, corner touches and the odd segment through a box or a label. Those stretches, and
//! only those, are routed again by an A* over cells with a turn penalty.
//!
//! Per cell an edge uses (its arms are the directions the line leaves the cell in):
//! - node boxes are walls, and so are other edges' labels and group titles;
//! - a group frame may only be crossed straight through, by an edge with exactly one end
//!   inside the group;
//! - another edge's cell may only be crossed at right angles, both lines running straight.
//!
//! Where TypeScript also lists the collisions it found no way around, for a warning, this port
//! keeps only the routes.

use std::collections::{HashMap, HashSet};

use super::canvas::check_cell_work;
use super::glyphs::{into_side, opposite, Dir4, DOWN, DX, DY, LEFT, RIGHT, UP};
use super::heap::{Heap, HeapTies};
use super::snap::{cell, snap_route, Cell};
use crate::v13::core::layout::types::{IdMap, LayoutGraph, LayoutModel};
use crate::Result;

const VERTICAL: u8 = (1 << UP) | (1 << DOWN);
const HORIZONTAL: u8 = (1 << LEFT) | (1 << RIGHT);
/// Reserves an edge end: anything else in that cell collides.
const END: u8 = 0xf;
/// Margins the search window grows by around a colliding stretch.
const WINDOWS: [i64; 3] = [4, 16, 64];
const TURN_PENALTY: f64 = 3.0;
/// The most cells one search, and all the searches of a repair, may expand.
const MAX_SEARCH: usize = 400_000;
const MAX_EXPANDED: usize = 1_000_000;
/// The most cells of a page, and of all the routes together: far past what the canvas takes.
const MAX_PAGE: usize = 16_000_000;

fn straight(arms: u8) -> bool {
    arms == VERTICAL || arms == HORIZONTAL
}

/// A box by its first and last cells.
#[derive(Debug, Clone, Copy)]
struct Span {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

/// The cells of a box from its centre and size.
fn span(x: f64, y: f64, width: f64, height: f64) -> Span {
    Span {
        left: cell(x - width / 2.0 + 0.5),
        top: cell(y - height / 2.0 + 0.5),
        right: cell(x + width / 2.0 - 0.5),
        bottom: cell(y + height / 2.0 - 0.5),
    }
}

/// What a cell holds besides a box.
#[derive(Debug, Default)]
struct Slot {
    /// The edges and groups with a label or a title over the cell.
    labels: Vec<Owner>,
    /// Each group with its frame here, and the arms that cross it (0 on a corner).
    frames: Vec<(u32, u8)>,
    /// Each edge here, and its arms.
    edges: Vec<(u32, u8)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Edge(u32),
    Group(u32),
}

struct EdgeInfo {
    /// The edge's place in the graph.
    index: u32,
    /// The groups its source and target lie in, and the group each is, when it is one.
    inside: [HashSet<u32>; 2],
    group: [Option<u32>; 2],
    src_arm: Dir4,
    tgt_arm: Dir4,
    is_loop: bool,
    /// The cells the edge ends in.
    ends: [i64; 2],
}

/// Where the walls, frames, labels and routed edges are.
struct Field {
    width: i64,
    height: i64,
    boxes: Vec<bool>,
    /// 1 + the slot of each cell, 0 for none.
    slot: Vec<u32>,
    slots: Vec<Slot>,
}

impl Field {
    fn new(graph: &LayoutGraph, model: &LayoutModel, groups: &HashMap<&str, u32>) -> Result<Field> {
        let width = cell(model.width).max(0);
        let height = cell(model.height).max(0);
        check_cell_work(width as f64 * height as f64, MAX_PAGE)?;
        let cells = (width * height) as usize;
        let mut field = Field {
            width,
            height,
            boxes: vec![false; cells],
            slot: vec![0; cells],
            slots: Vec::new(),
        };
        for (_, b) in model.nodes.iter() {
            let s = span(b.x, b.y, b.width, b.height);
            field.each(s, |f, i| f.boxes[i] = true);
        }
        for g in &graph.groups {
            let title = g.title.as_ref().map(|t| (t.width, t.height));
            field.add_group(model, &g.id, groups[g.id.as_str()], title);
        }
        for (k, e) in graph.edges.iter().enumerate() {
            let at = model.edges.get(&e.id).and_then(|p| p.label);
            if let (Some(size), Some(at)) = (e.label, at) {
                let s = span(at.x, at.y, size.width, size.height);
                field.each(s, |f, i| f.add_label(i, Owner::Edge(k as u32)));
            }
        }
        Ok(field)
    }

    fn in_page(&self, x: i64, y: i64) -> bool {
        x >= 0 && y >= 0 && x < self.width && y < self.height
    }

    fn index(&self, x: i64, y: i64) -> i64 {
        y * self.width + x
    }

    fn slot_mut(&mut self, i: usize) -> &mut Slot {
        if self.slot[i] == 0 {
            self.slots.push(Slot::default());
            self.slot[i] = self.slots.len() as u32;
        }
        &mut self.slots[self.slot[i] as usize - 1]
    }

    /// Marks a cell of an edge.
    fn occupy(&mut self, edge: &EdgeInfo, x: i64, y: i64, arms: u8) {
        if self.in_page(x, y) {
            let i = self.index(x, y) as usize;
            self.slot_mut(i).edges.push((edge.index, arms));
        }
    }

    /// Whether `edge` runs into anything when it uses cell (x, y) with `arms`.
    fn hits(&self, edge: &EdgeInfo, x: i64, y: i64, arms: u8) -> bool {
        if !self.in_page(x, y) {
            return true;
        }
        let cell = self.index(x, y);
        let i = cell as usize;
        if self.boxes[i] {
            return true;
        }
        if self.slot[i] == 0 {
            return false;
        }
        let slot = &self.slots[self.slot[i] as usize - 1];
        if slot.labels.iter().any(|&o| o != Owner::Edge(edge.index)) {
            return true;
        }
        for &(group, across) in &slot.frames {
            // An edge between a group and its own member ends on that group's border.
            if edge.group.contains(&Some(group)) && edge.ends.contains(&cell) {
                continue;
            }
            let crosses = edge.inside[0].contains(&group) != edge.inside[1].contains(&group);
            if !crosses || across == 0 || arms != across {
                return true;
            }
        }
        let used = slot
            .edges
            .iter()
            .filter(|o| o.0 != edge.index)
            .fold(0, |used, o| used | o.1);
        used != 0 && (used & arms != 0 || !straight(used) || !straight(arms))
    }

    fn add_label(&mut self, i: usize, owner: Owner) {
        let labels = &mut self.slot_mut(i).labels;
        if !labels.contains(&owner) {
            labels.push(owner);
        }
    }

    fn each(&mut self, s: Span, mut f: impl FnMut(&mut Field, usize)) {
        for y in s.top.max(0)..=s.bottom.min(self.height - 1) {
            for x in s.left.max(0)..=s.right.min(self.width - 1) {
                let i = self.index(x, y) as usize;
                f(self, i);
            }
        }
    }

    fn add_group(&mut self, model: &LayoutModel, id: &str, group: u32, title: Option<(f64, f64)>) {
        let Some(g) = model.groups.get(id) else {
            return;
        };
        let r = span(g.x, g.y, g.width, g.height);
        let mut frame = |x: i64, y: i64, across: u8| {
            if self.in_page(x, y) {
                let i = self.index(x, y) as usize;
                self.slot_mut(i).frames.push((group, across));
            }
        };
        for x in r.left..=r.right {
            let corner = x == r.left || x == r.right;
            let across = if corner { 0 } else { VERTICAL };
            frame(x, r.top, across);
            if r.bottom != r.top {
                frame(x, r.bottom, across);
            }
        }
        for y in r.top + 1..r.bottom {
            frame(r.left, y, HORIZONTAL);
            if r.right != r.left {
                frame(r.right, y, HORIZONTAL);
            }
        }
        if let Some((w, h)) = title.filter(|t| t.0 > 0.0) {
            let s = span(g.title.x, g.title.y, w, h.max(1.0));
            self.each(s, |f, i| f.add_label(i, Owner::Group(group)));
        }
    }
}

/// A route as the cells it passes.
type Path = Vec<Cell>;

fn expand(bends: &[Cell], left: &mut usize) -> Result<Path> {
    let mut path = Path::new();
    for (k, &p) in bends.iter().enumerate() {
        let Some(q) = k.checked_sub(1).map(|k| bends[k]) else {
            path.push(p);
            continue;
        };
        let (dx, dy) = ((p.x - q.x).signum(), (p.y - q.y).signum());
        let n = (p.x - q.x).abs().max((p.y - q.y).abs());
        if n as usize > *left {
            check_cell_work(f64::INFINITY, MAX_PAGE)?;
        }
        *left -= n as usize;
        path.extend((1..=n).map(|i| Cell::new(q.x + dx * i, q.y + dy * i)));
    }
    Ok(path)
}

/// The direction of the step after cell `i`.
fn step(path: &[Cell], i: usize) -> Dir4 {
    let (a, b) = (path[i], path[i + 1]);
    if b.x > a.x {
        RIGHT
    } else if b.x < a.x {
        LEFT
    } else if b.y > a.y {
        DOWN
    } else {
        UP
    }
}

/// The arms of cell `i` of a path.
fn arms_at(path: &[Cell], i: usize, edge: &EdgeInfo) -> u8 {
    let enter = if i == 0 {
        edge.src_arm
    } else {
        opposite(step(path, i - 1))
    };
    let leave = if i + 1 == path.len() {
        edge.tgt_arm
    } else {
        step(path, i)
    };
    (1 << enter) | (1 << leave)
}

/// The corners of a path.
fn corners(path: &[Cell]) -> Vec<Cell> {
    let n = path.len();
    (0..n)
        .filter(|&i| i == 0 || i + 1 == n || step(path, i - 1) != step(path, i))
        .map(|i| path[i])
        .collect()
}

/// The per-state tables of the searches of one repair. A state belongs to the current search
/// when its stamp is that search's number.
#[derive(Default)]
struct Scratch {
    cost: Vec<f64>,
    from: Vec<u32>,
    stamp: Vec<u32>,
    searches: u32,
    /// Cells expanded by every search so far.
    expanded: usize,
}

/// Where a search goes: cell `t`, left in direction `t_out`, inside `window`, off `own` cells.
struct Goal<'a> {
    t: Cell,
    t_out: Dir4,
    window: Span,
    own: &'a HashSet<i64>,
}

/// A* over cells from `s` (reached travelling `in_dir`) to the goal. Returns the cells after
/// `s` up to and including `t`.
fn search(
    field: &Field,
    edge: &EdgeInfo,
    scratch: &mut Scratch,
    s: Cell,
    in_dir: Dir4,
    goal: &Goal<'_>,
) -> Option<Vec<Cell>> {
    let (w, t) = (goal.window, goal.t);
    let ww = w.right - w.left + 1;
    let wh = w.bottom - w.top + 1;
    if ww <= 0 || wh <= 0 {
        return None;
    }
    let end = (ww * wh * 4) as usize;
    if scratch.stamp.len() <= end {
        scratch.cost = vec![0.0; end + 1];
        scratch.from = vec![0; end + 1];
        scratch.stamp = vec![0; end + 1];
        scratch.searches = 0;
    }
    scratch.searches += 1;
    let run = scratch.searches;
    let state =
        |x: i64, y: i64, d: Dir4| (((y - w.top) * ww + (x - w.left)) * 4 + i64::from(d)) as usize;
    let at = |state: usize| {
        let local = (state / 4) as i64;
        Cell::new(local % ww + w.left, local / ww + w.top)
    };
    let h = |x: i64, y: i64| ((x - t.x).abs() + (y - t.y).abs()) as f64;
    let mut heap = Heap::new(HeapTies::Pushed);
    if s.x < w.left || s.x > w.right || s.y < w.top || s.y > w.bottom {
        return None;
    }
    let start = state(s.x, s.y, in_dir);
    scratch.stamp[start] = run;
    scratch.cost[start] = 0.0;
    heap.push(h(s.x, s.y), start);
    let mut expanded = 0;
    while let Some(cur) = heap.pop() {
        if cur == end {
            break;
        }
        expanded += 1;
        if expanded > MAX_SEARCH || scratch.expanded >= MAX_EXPANDED {
            return None;
        }
        scratch.expanded += 1;
        let d = (cur % 4) as Dir4;
        let Cell { x, y } = at(cur);
        let g = scratch.cost[cur];
        for d2 in 0..4 {
            if d2 == opposite(d) || field.hits(edge, x, y, (1 << opposite(d)) | (1 << d2)) {
                continue;
            }
            let (nx, ny) = (x + DX[usize::from(d2)], y + DY[usize::from(d2)]);
            if nx < w.left || nx > w.right || ny < w.top || ny > w.bottom {
                continue;
            }
            let turn = |a: Dir4, b: Dir4| if a == b { 0.0 } else { TURN_PENALTY };
            let g2 = g + 1.0 + turn(d2, d);
            let (next, cost, ahead) = if nx == t.x && ny == t.y {
                // No U-turn into `t`: the route goes on in direction `t_out` from there.
                if d2 == opposite(goal.t_out)
                    || field.hits(edge, nx, ny, (1 << opposite(d2)) | (1 << goal.t_out))
                {
                    continue;
                }
                (end, g2 + turn(d2, goal.t_out), 0.0)
            } else {
                // The edge's own route before `s` and after `t` is not crossed.
                if goal.own.contains(&field.index(nx, ny)) {
                    continue;
                }
                (state(nx, ny, d2), g2, h(nx, ny))
            };
            if scratch.stamp[next] != run || cost < scratch.cost[next] {
                scratch.stamp[next] = run;
                scratch.cost[next] = cost;
                scratch.from[next] = cur as u32;
                heap.push(cost + ahead, next);
            }
        }
    }
    if scratch.stamp[end] != run {
        return None;
    }
    let mut out = vec![t];
    let mut cur = scratch.from[end] as usize;
    while cur != start {
        out.push(at(cur));
        cur = scratch.from[cur] as usize;
    }
    out.reverse();
    Some(out)
}

fn edge_infos(
    graph: &LayoutGraph,
    model: &LayoutModel,
    groups: &HashMap<&str, u32>,
) -> Vec<EdgeInfo> {
    let mut parent: HashMap<&str, &str> = HashMap::new();
    for n in &graph.nodes {
        if let Some(p) = n.parent.as_deref().filter(|p| !p.is_empty()) {
            parent.insert(&n.id, p);
        }
    }
    for g in &graph.groups {
        if let Some(p) = g.parent.as_deref().filter(|p| !p.is_empty()) {
            parent.insert(&g.id, p);
        }
    }
    let above = |id: &str| {
        let mut out = HashSet::new();
        let mut at = parent.get(id);
        while let Some(p) = at {
            if groups.get(p).is_none_or(|&g| !out.insert(g)) {
                break;
            }
            at = parent.get(p);
        }
        out
    };
    let mut out = Vec::new();
    for (index, e) in graph.edges.iter().enumerate() {
        let Some(placed) = model.edges.get(&e.id) else {
            continue;
        };
        out.push(EdgeInfo {
            index: index as u32,
            inside: [above(&e.source), above(&e.target)],
            group: [&e.source, &e.target].map(|id| groups.get(id.as_str()).copied()),
            src_arm: into_side(placed.ports.0),
            tgt_arm: into_side(placed.ports.1),
            is_loop: e.source == e.target,
            ends: [-1; 2],
        });
    }
    out
}

/// `repairRoutes`: every edge's route as the corners of a cell polyline, the stretches that
/// collide routed again.
pub(crate) fn repair_routes(graph: &LayoutGraph, model: &LayoutModel) -> Result<IdMap<Vec<Cell>>> {
    let groups: HashMap<&str, u32> = graph
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id.as_str(), i as u32))
        .collect();
    let mut field = Field::new(graph, model, &groups)?;
    let mut edges = edge_infos(graph, model, &groups);
    let mut left = MAX_PAGE;
    let mut paths = Vec::with_capacity(edges.len());
    for edge in &mut edges {
        let id = &graph.edges[edge.index as usize].id;
        let points = model.edges.get(id).map_or(&[][..], |e| &e.points);
        let path = expand(&snap_route(points), &mut left)?;
        // An end reserves its cell whole.
        for (k, c) in [path.first(), path.last()].into_iter().enumerate() {
            let Some(&c) = c else { continue };
            if field.in_page(c.x, c.y) {
                edge.ends[k] = field.index(c.x, c.y);
                if k == 0 || path.len() > 1 {
                    field.occupy(edge, c.x, c.y, END);
                }
            }
        }
        paths.push(path);
    }
    let mut scratch = Scratch::default();
    let mut routes = IdMap::with_capacity(edges.len());
    for (edge, path) in edges.iter().zip(paths) {
        let fixed = if edge.is_loop {
            path
        } else {
            repair(&field, edge, &mut scratch, path)
        };
        for i in 1..fixed.len().saturating_sub(1) {
            field.occupy(edge, fixed[i].x, fixed[i].y, arms_at(&fixed, i, edge));
        }
        routes.set(&graph.edges[edge.index as usize].id, corners(&fixed));
    }
    Ok(routes)
}

/// Searches around the stretch of `path` between its clean cells `s` and `t`: to `t`, then to
/// the end, in growing windows. `out` is the route so far, ending at `s`.
fn detour(
    field: &Field,
    edge: &EdgeInfo,
    scratch: &mut Scratch,
    path: &[Cell],
    out: &[Cell],
    (s, t): (usize, usize),
) -> Option<(Vec<Cell>, usize)> {
    let n = path.len() - 1;
    let in_dir = if out.len() == 1 {
        opposite(edge.src_arm)
    } else {
        step(out, out.len() - 2)
    };
    for end in [t, n].into_iter().skip(usize::from(t == n)) {
        let t_out = if end == n {
            edge.tgt_arm
        } else {
            step(path, end)
        };
        let xs = path[s..=end].iter().map(|c| c.x);
        let ys = path[s..=end].iter().map(|c| c.y);
        let (left, right) = (xs.clone().min()?, xs.max()?);
        let (top, bottom) = (ys.clone().min()?, ys.max()?);
        let own: HashSet<i64> = out
            .iter()
            .chain(&path[end + 1..])
            .map(|c| field.index(c.x, c.y))
            .collect();
        for margin in WINDOWS {
            let window = Span {
                left: (left - margin).max(0),
                top: (top - margin).max(0),
                right: (right + margin).min(field.width - 1),
                bottom: (bottom + margin).min(field.height - 1),
            };
            let goal = Goal {
                t: path[end],
                t_out,
                window,
                own: &own,
            };
            if let Some(cells) = search(field, edge, scratch, path[s], in_dir, &goal) {
                return Some((cells, end));
            }
        }
    }
    None
}

/// Routes the colliding stretches of one path again.
fn repair(field: &Field, edge: &EdgeInfo, scratch: &mut Scratch, path: Path) -> Path {
    let Some(n) = path.len().checked_sub(1) else {
        return path;
    };
    // A cell the same route already passed draws a loop.
    let mut seen = HashSet::new();
    let bad: Vec<bool> = (0..=n)
        .map(|i| {
            let c = path[i];
            !seen.insert(field.index(c.x, c.y))
                || field.hits(edge, c.x, c.y, arms_at(&path, i, edge))
        })
        .collect();
    if n < 2 || !bad[1..n].contains(&true) {
        return path;
    }
    let mut out = vec![path[0]];
    let mut k = 0;
    while k < n {
        let Some(b) = (k + 1..n).find(|&i| bad[i]) else {
            out.extend_from_slice(&path[k + 1..]);
            break;
        };
        out.extend_from_slice(&path[k + 1..b]);
        let mut t = (b + 1..n).find(|&i| !bad[i]).unwrap_or(n);
        match detour(field, edge, scratch, &path, &out, (b - 1, t)) {
            Some((cells, end)) => {
                out.extend(cells);
                t = end;
            }
            None => out.extend_from_slice(&path[b..=t]),
        }
        k = t;
    }
    out
}
