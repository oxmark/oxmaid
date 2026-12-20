//! Ports `packages/core/src/layout/compass/{index,compass}.ts` of Mermaid
//! 13.0.0: the `compass` engine (D326, D327, D501), used by architecture
//! diagrams. Grid placement from edge sides (`grid.rs`), a pixel pass that
//! sizes rows and columns from the boxes and labels (here), and an
//! orthogonal router (`route.rs`).

pub(crate) mod grid;
pub(crate) mod metrics;
pub(crate) mod route;

use super::check::{check_graph, check_node_span, finite, Extra};
use super::layered::layered::{jmax, jmin};
use super::title::{title_align, title_low};
use super::types::{
    IdMap, LayoutEdge, LayoutError, LayoutGraph, LayoutGroup, LayoutModel, LayoutModelEdge,
    LayoutModelGroup, LayoutModelNode, Point, Side, Size,
};
use grid::{place_on_grid, Grid, GridEdge, GridInput, Hint, BOTTOM, DX, DY, LEFT, RIGHT, TOP};
use metrics as m;
use route::{
    alongside, clear_spot, cleared, fold_jog, is_clear, js_cmp, rect_hits, route, simplify,
    to_route, Port, Rect, Space,
};
use std::collections::HashMap;

/// How many spots an end label tries before it takes the last.
const END_LABEL_TRIES: f64 = 64.0;

const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

fn side_index(s: Side) -> usize {
    match s {
        Side::Left => LEFT,
        Side::Right => RIGHT,
        Side::Top => TOP,
        Side::Bottom => BOTTOM,
    }
}

fn sized(s: Option<Size>, what: &dyn Fn() -> String) -> Result<(), LayoutError> {
    if let Some(s) = s {
        finite(s.width, || format!("{} width", what()))?;
        finite(s.height, || format!("{} height", what()))?;
    }
    Ok(())
}

fn check(graph: &LayoutGraph) -> Result<(), LayoutError> {
    let group = |g: &LayoutGroup| sized(g.title, &|| format!("title of group '{}'", g.id));
    let edge = |e: &LayoutEdge| {
        finite(e.min_len, || format!("minLen of edge '{}'", e.id))?;
        sized(e.label, &|| format!("label of edge '{}'", e.id))?;
        sized(e.start_label, &|| format!("start label of edge '{}'", e.id))?;
        sized(e.end_label, &|| format!("end label of edge '{}'", e.id))?;
        for (end, mk) in [("start", e.start_marker), ("end", e.end_marker)] {
            let Some(mk) = mk else { continue };
            finite(mk.length, || {
                format!("{end} marker length of edge '{}'", e.id)
            })?;
            finite(mk.width, || {
                format!("{end} marker width of edge '{}'", e.id)
            })?;
        }
        // Sides are typed here, so none is unknown.
        Ok(())
    };
    check_graph(
        graph,
        &Extra {
            routed: true,
            node: Some(&check_node_span),
            group: Some(&group),
            edge: Some(&edge),
        },
    )
}

/// Each group's parent group index, -1 for none (missing, itself, or on a
/// cycle of parents).
fn group_parents(graph: &LayoutGraph) -> Vec<i64> {
    let mut index: HashMap<&str, usize> = HashMap::with_capacity(graph.groups.len());
    for (i, g) in graph.groups.iter().enumerate() {
        index.insert(&g.id, i);
    }
    let mut up: Vec<i64> = graph
        .groups
        .iter()
        .map(|g| {
            index
                .get(g.parent.as_deref().unwrap_or(""))
                .map_or(-1, |&i| i as i64)
        })
        .collect();
    let mut state = vec![0u8; up.len()];
    let mut walk: Vec<usize> = Vec::new();
    for i in 0..up.len() {
        walk.clear();
        let mut v = i as i64;
        while v >= 0 && state[v as usize] == 0 {
            state[v as usize] = 1;
            walk.push(v as usize);
            v = up[v as usize];
        }
        if v >= 0 && state[v as usize] == 1 {
            let from = walk
                .iter()
                .position(|&u| u as i64 == v)
                .unwrap_or(walk.len());
            for &u in &walk[from..] {
                up[u] = -1;
            }
        }
        for &u in &walk {
            state[u] = 2;
        }
    }
    up
}

/// Groups with every parent before its children, with each group's parent
/// as an index into that order.
fn group_order(graph: &LayoutGraph) -> (Vec<usize>, Vec<i64>) {
    let up = group_parents(graph);
    let mut order = Vec::with_capacity(up.len());
    let mut done = vec![false; up.len()];
    let mut chain: Vec<usize> = Vec::new();
    for i in 0..up.len() {
        chain.clear();
        let mut v = i as i64;
        while v >= 0 && !done[v as usize] {
            done[v as usize] = true;
            chain.push(v as usize);
            v = up[v as usize];
        }
        order.extend(chain.iter().rev());
    }
    let mut at = vec![0usize; up.len()];
    for (k, &g) in order.iter().enumerate() {
        at[g] = k;
    }
    let parent_of = order
        .iter()
        .map(|&g| {
            if up[g] < 0 {
                -1
            } else {
                at[up[g] as usize] as i64
            }
        })
        .collect();
    (order, parent_of)
}

/// Maps the grid lines in use to consecutive indexes.
fn rank(mut values: Vec<i64>) -> HashMap<i64, usize> {
    values.sort_unstable();
    let mut out = HashMap::with_capacity(values.len());
    for v in values {
        let n = out.len();
        out.entry(v).or_insert(n);
    }
    out
}

fn pick(d: f64, lo: f64, mid: f64, hi: f64) -> f64 {
    if d < 0.0 {
        return lo;
    }
    if d > 0.0 {
        hi
    } else {
        mid
    }
}

fn wider(r: &Rect) -> Rect {
    Rect {
        x0: r.x0 - 0.5,
        y0: r.y0 - 0.5,
        x1: r.x1 + 0.5,
        y1: r.y1 + 0.5,
    }
}

fn in_line(end: &mut Port, other: &Port) {
    if end.dx != 0.0 {
        end.y = jmin(end.y1, jmax(end.y0, other.y));
    } else {
        end.x = jmin(end.x1, jmax(end.x0, other.x));
    }
}

/// An edge as placed: route points and ports, and its labels.
struct Placed {
    points: Vec<super::types::RoutePoint>,
    ports: (Side, Side),
    label: Option<Point>,
    start_label: Option<Point>,
    end_label: Option<Point>,
}

struct Pixels<'a> {
    graph: &'a LayoutGraph,
    groups: Vec<&'a LayoutGroup>,
    group_parent: Vec<i64>,
    node_parent: Vec<i64>,
    n: usize,
    g: usize,
    e: usize,
    end_a: Vec<usize>,
    end_b: Vec<usize>,
    side_a: Vec<usize>,
    side_b: Vec<usize>,
    grid: Grid,
    anchor: Vec<f64>,
    col_of: HashMap<i64, usize>,
    row_of: HashMap<i64, usize>,
    col_w: Vec<f64>,
    row_a: Vec<f64>,
    row_d: Vec<f64>,
    row_h: Vec<f64>,
    gap_x: Vec<f64>,
    gap_y: Vec<f64>,
    node_col: Vec<usize>,
    node_row: Vec<usize>,
    c0: Vec<usize>,
    c1: Vec<usize>,
    r0: Vec<usize>,
    r1: Vec<usize>,
    ins_l: Vec<f64>,
    ins_r: Vec<f64>,
    ins_t: Vec<f64>,
    ins_b: Vec<f64>,
    head_w: Vec<f64>,
    head_h: Vec<f64>,
    col_l: Vec<f64>,
    col_r: Vec<f64>,
    row_t: Vec<f64>,
    row_b: Vec<f64>,
    xs: Vec<f64>,
    ys: Vec<f64>,
    node_rects: Vec<Rect>,
    bounds: Rect,
    node_space: Space,
    clutter: Space,
    lines: Space,
    paths: Vec<Vec<f64>>,
    runs: Vec<f64>,
}

impl<'a> Pixels<'a> {
    fn new(graph: &'a LayoutGraph) -> Pixels<'a> {
        let (order, parent_of) = group_order(graph);
        let groups: Vec<&LayoutGroup> = order.iter().map(|&g| &graph.groups[g]).collect();
        let n = graph.nodes.len();
        let mut node_index: HashMap<&str, usize> = HashMap::with_capacity(n);
        for (i, v) in graph.nodes.iter().enumerate() {
            node_index.insert(&v.id, i);
        }
        let mut group_index: HashMap<&str, usize> = HashMap::with_capacity(groups.len());
        for (i, g) in groups.iter().enumerate() {
            group_index.insert(&g.id, i);
        }
        let node_parent: Vec<i64> = graph
            .nodes
            .iter()
            .map(|v| {
                group_index
                    .get(v.parent.as_deref().unwrap_or(""))
                    .map_or(-1, |&i| i as i64)
            })
            .collect();
        let item = |id: &str| -> usize {
            node_index
                .get(id)
                .copied()
                .unwrap_or_else(|| n + group_index[id])
        };
        let derived = match graph.direction {
            super::types::Dir::LR => (RIGHT, LEFT),
            super::types::Dir::RL => (LEFT, RIGHT),
            super::types::Dir::TB => (BOTTOM, TOP),
            super::types::Dir::BT => (TOP, BOTTOM),
        };
        let end_a: Vec<usize> = graph.edges.iter().map(|e| item(&e.source)).collect();
        let end_b: Vec<usize> = graph.edges.iter().map(|e| item(&e.target)).collect();
        let side_a: Vec<usize> = graph
            .edges
            .iter()
            .map(|e| e.sides.and_then(|s| s.source).map_or(derived.0, side_index))
            .collect();
        let side_b: Vec<usize> = graph
            .edges
            .iter()
            .map(|e| e.sides.and_then(|s| s.target).map_or(derived.1, side_index))
            .collect();
        let mut hints = Vec::new();
        for hint in &graph.align {
            for i in 1..hint.members.len() {
                let a = node_index.get(hint.members[i - 1].as_str());
                let b = node_index.get(hint.members[i].as_str());
                if let (Some(&a), Some(&b)) = (a, b) {
                    hints.push(Hint {
                        row: hint.row,
                        a,
                        b,
                    });
                }
            }
        }
        let edges: Vec<GridEdge> = (0..graph.edges.len())
            .map(|k| GridEdge {
                a: end_a[k],
                b: end_b[k],
                sa: side_a[k],
                sb: side_b[k],
            })
            .collect();
        let grid = place_on_grid(&GridInput {
            nodes: n,
            node_parent: &node_parent,
            group_parent: &parent_of,
            edges: &edges,
            hints: &hints,
        });
        let anchor = graph
            .nodes
            .iter()
            .map(|v| jmin(v.height, v.anchor_y.unwrap_or(v.height / 2.0)))
            .collect();
        let g = groups.len();
        Pixels {
            graph,
            groups,
            group_parent: parent_of,
            node_parent,
            n,
            g,
            e: graph.edges.len(),
            end_a,
            end_b,
            side_a,
            side_b,
            grid,
            anchor,
            col_of: HashMap::new(),
            row_of: HashMap::new(),
            col_w: Vec::new(),
            row_a: Vec::new(),
            row_d: Vec::new(),
            row_h: Vec::new(),
            gap_x: Vec::new(),
            gap_y: Vec::new(),
            node_col: Vec::new(),
            node_row: Vec::new(),
            c0: Vec::new(),
            c1: Vec::new(),
            r0: Vec::new(),
            r1: Vec::new(),
            ins_l: Vec::new(),
            ins_r: Vec::new(),
            ins_t: Vec::new(),
            ins_b: Vec::new(),
            head_w: Vec::new(),
            head_h: Vec::new(),
            col_l: Vec::new(),
            col_r: Vec::new(),
            row_t: Vec::new(),
            row_b: Vec::new(),
            xs: Vec::new(),
            ys: Vec::new(),
            node_rects: Vec::new(),
            bounds: Rect::default(),
            node_space: Space::new(1.0),
            clutter: Space::new(1.0),
            lines: Space::new(1.0),
            paths: vec![Vec::new(); graph.edges.len()],
            runs: Vec::new(),
        }
    }

    fn size_cells(&mut self) {
        let grid = &self.grid;
        let mut col_values = grid.col.clone();
        let mut row_values = grid.row.clone();
        for k in 0..self.g {
            if !grid.group_empty[k] {
                continue;
            }
            col_values.push(grid.group_col[k]);
            row_values.push(grid.group_row[k]);
        }
        self.col_of = rank(col_values);
        self.row_of = rank(row_values);
        let c = self.col_of.len();
        let r = self.row_of.len();
        self.col_w = vec![0.0; c];
        self.row_a = vec![0.0; r];
        self.row_d = vec![0.0; r];
        self.row_h = vec![0.0; r];
        self.gap_x = vec![m::GAP; c];
        self.gap_y = vec![m::GAP; r];
        self.node_col = vec![0; self.n];
        self.node_row = vec![0; self.n];
        for i in 0..self.n {
            let c = self.col_of[&self.grid.col[i]];
            let r = self.row_of[&self.grid.row[i]];
            self.node_col[i] = c;
            self.node_row[i] = r;
            let v = &self.graph.nodes[i];
            self.col_w[c] = jmax(self.col_w[c], v.width);
            self.row_a[r] = jmax(self.row_a[r], self.anchor[i]);
            self.row_d[r] = jmax(self.row_d[r], v.height - self.anchor[i]);
        }
        for r in 0..self.row_h.len() {
            self.row_h[r] = self.row_a[r] + self.row_d[r];
        }
        for k in 0..self.g {
            if !self.grid.group_empty[k] {
                continue;
            }
            let c = self.col_of[&self.grid.group_col[k]];
            let r = self.row_of[&self.grid.group_row[k]];
            self.col_w[c] = jmax(self.col_w[c], m::ICON);
            self.row_h[r] = jmax(self.row_h[r], m::EMPTY_HEIGHT);
        }
    }

    fn cells(&self, end: usize) -> (usize, usize, usize, usize) {
        if end < self.n {
            let c = self.node_col[end];
            let r = self.node_row[end];
            return (c, c, r, r);
        }
        let g = end - self.n;
        (self.c0[g], self.c1[g], self.r0[g], self.r1[g])
    }

    fn label_gaps(&mut self) {
        for k in 0..self.e {
            let Some(label) = self.graph.edges[k].label else {
                continue;
            };
            let a = self.end_a[k];
            let b = self.end_b[k];
            if label.width == 0.0 {
                continue;
            }
            if a >= self.n || b >= self.n {
                self.group_label_gap(a, b, label);
                continue;
            }
            if self.node_col[a] != self.node_col[b] {
                let c = self.node_col[a].min(self.node_col[b]);
                self.gap_x[c] = jmax(self.gap_x[c], label.width.ceil() + m::LABEL_GAP_X);
                continue;
            }
            let c = self.node_col[a];
            self.col_w[c] = jmax(
                self.col_w[c],
                2.0 * (label.width / 2.0).ceil() + m::LABEL_PAD,
            );
            if self.node_row[a] != self.node_row[b] {
                let r = self.node_row[a].min(self.node_row[b]);
                self.gap_y[r] = jmax(self.gap_y[r], label.height.ceil() + m::LABEL_GAP_Y);
            }
        }
    }

    fn group_label_gap(&mut self, a: usize, b: usize, label: Size) {
        let (ac0, ac1, ar0, ar1) = self.cells(a);
        let (bc0, bc1, br0, br1) = self.cells(b);
        let wide = label.width.ceil() + m::LABEL_GAP_X;
        let tall = label.height.ceil() + m::LABEL_GAP_Y;
        if ac1 < bc0 {
            self.gap_x[ac1] = jmax(self.gap_x[ac1], wide);
        } else if bc1 < ac0 {
            self.gap_x[bc1] = jmax(self.gap_x[bc1], wide);
        } else if ar1 < br0 {
            self.gap_y[ar1] = jmax(self.gap_y[ar1], tall);
        } else if br1 < ar0 {
            self.gap_y[br1] = jmax(self.gap_y[br1], tall);
        }
    }

    fn group_cells(&mut self) {
        let g = self.g;
        let grid = &self.grid;
        self.c0 = (0..g).map(|k| self.col_of[&grid.group_col[k]]).collect();
        self.c1 = (0..g)
            .map(|k| self.col_of[&(grid.group_col[k] + grid.group_cols[k] - 1)])
            .collect();
        self.r0 = (0..g).map(|k| self.row_of[&grid.group_row[k]]).collect();
        self.r1 = (0..g)
            .map(|k| self.row_of[&(grid.group_row[k] + grid.group_rows[k] - 1)])
            .collect();
    }

    fn inset_groups(&mut self) {
        let g = self.g;
        self.ins_l = vec![0.0; g];
        self.ins_r = vec![0.0; g];
        self.ins_t = vec![0.0; g];
        self.ins_b = vec![0.0; g];
        self.col_l = vec![0.0; self.col_of.len()];
        self.col_r = vec![0.0; self.col_of.len()];
        self.row_t = vec![0.0; self.row_of.len()];
        self.row_b = vec![0.0; self.row_of.len()];
        self.head_w = self
            .groups
            .iter()
            .map(|x| x.title.map_or(0.0, |t| t.width))
            .collect();
        self.head_h = self
            .groups
            .iter()
            .map(|x| x.title.map_or(0.0, |t| t.height))
            .collect();
        for k in (0..g).rev() {
            self.inset(k);
        }
    }

    fn inset(&mut self, g: usize) {
        let group = self.groups[g];
        let pad = group.padding;
        let left = pad.left + self.ins_l[g];
        let mut right = pad.right + self.ins_r[g];
        let low = title_low(group);
        let head_h = self.head_h[g];
        let band = |own: f64| {
            if head_h > 0.0 {
                jmax(own, head_h + m::TITLE_GAP)
            } else {
                own
            }
        };
        let top = (if low { pad.top } else { band(pad.top) }) + self.ins_t[g];
        let bottom = (if low { band(pad.bottom) } else { pad.bottom }) + self.ins_b[g];
        if self.head_w[g] > 0.0 {
            let mut inner = left + right;
            let (c0, c1) = (self.c0[g], self.c1[g]);
            for c in c0..=c1 {
                inner += self.col_w[c]
                    + if c < c1 {
                        self.col_r[c] + self.gap_x[c] + self.col_l[c + 1]
                    } else {
                        0.0
                    };
            }
            if self.head_w[g] + m::TITLE_ROOM > inner {
                right += (self.head_w[g] + m::TITLE_ROOM - inner).ceil();
            }
        }
        self.ins_l[g] = left;
        self.ins_r[g] = right;
        self.ins_t[g] = top;
        self.ins_b[g] = bottom;
        let (c0, c1, r0, r1) = (self.c0[g], self.c1[g], self.r0[g], self.r1[g]);
        self.col_l[c0] = jmax(self.col_l[c0], left);
        self.col_r[c1] = jmax(self.col_r[c1], right);
        self.row_t[r0] = jmax(self.row_t[r0], top);
        self.row_b[r1] = jmax(self.row_b[r1], bottom);
        let p = self.group_parent[g];
        if p < 0 {
            return;
        }
        let p = p as usize;
        if self.c0[p] == c0 {
            self.ins_l[p] = jmax(self.ins_l[p], left);
        }
        if self.c1[p] == c1 {
            self.ins_r[p] = jmax(self.ins_r[p], right);
        }
        if self.r0[p] == r0 {
            self.ins_t[p] = jmax(self.ins_t[p], top);
        }
        if self.r1[p] == r1 {
            self.ins_b[p] = jmax(self.ins_b[p], bottom);
        }
    }

    fn position(&mut self) {
        let cn = self.col_w.len();
        let rn = self.row_h.len();
        self.xs = vec![0.0; cn];
        self.ys = vec![0.0; rn];
        let mut inner_w = 0.0;
        for c in 0..cn {
            self.xs[c] = inner_w + self.col_l[c];
            inner_w = self.xs[c]
                + self.col_w[c]
                + self.col_r[c]
                + if c < cn - 1 { self.gap_x[c] } else { 0.0 };
        }
        let mut inner_h = 0.0;
        for r in 0..rn {
            self.ys[r] = inner_h + self.row_t[r];
            inner_h = self.ys[r]
                + self.row_h[r]
                + self.row_b[r]
                + if r < rn - 1 { self.gap_y[r] } else { 0.0 };
        }
        self.bounds = Rect {
            x0: 0.0,
            y0: 0.0,
            x1: inner_w,
            y1: inner_h,
        };
        self.node_rects = self
            .graph
            .nodes
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let c = self.node_col[i];
                let r = self.node_row[i];
                let cx = self.xs[c] + self.col_w[c] / 2.0;
                let top = self.ys[r] + self.row_a[r] - self.anchor[i];
                Rect {
                    x0: cx - v.width / 2.0,
                    y0: top,
                    x1: cx + v.width / 2.0,
                    y1: top + v.height,
                }
            })
            .collect();
        let mut mean = 0.0;
        for &w in &self.col_w {
            mean += w / cn as f64;
        }
        self.node_space = Space::new(m::GAP + mean);
        self.clutter = Space::new(m::GAP + mean);
        self.lines = Space::new(m::GAP + mean);
        for (i, r) in self.node_rects.iter().enumerate() {
            self.node_space.add(*r, i as i64);
        }
    }

    fn grow(&mut self, r: &Rect) {
        let b = &mut self.bounds;
        b.x0 = jmin(b.x0, r.x0);
        b.y0 = jmin(b.y0, r.y0);
        b.x1 = jmax(b.x1, r.x1);
        b.y1 = jmax(b.y1, r.y1);
    }

    fn group_rect(&self, g: usize) -> Rect {
        Rect {
            x0: self.xs[self.c0[g]] - self.ins_l[g],
            y0: self.ys[self.r0[g]] - self.ins_t[g],
            x1: self.xs[self.c1[g]] + self.col_w[self.c1[g]] + self.ins_r[g],
            y1: self.ys[self.r1[g]] + self.row_h[self.r1[g]] + self.ins_b[g],
        }
    }

    fn port(&self, end: usize, side: usize, border: Option<bool>) -> Port {
        let dx = DX[side] as f64;
        let dy = DY[side] as f64;
        // A group end reads past `nodeParent` in TypeScript; the next line
        // sets its group anyway.
        let mut g = if border == Some(true) && end < self.n {
            self.node_parent[end]
        } else {
            -1
        };
        if end >= self.n {
            g = (end - self.n) as i64;
        }
        let r = if g >= 0 {
            self.group_rect(g as usize)
        } else {
            self.node_rects[end]
        };
        let mid_y = if end >= self.n {
            (r.y0 + r.y1) / 2.0
        } else {
            self.node_rects[end].y0 + self.anchor[end]
        };
        let node = if end < self.n {
            self.node_rects[end]
        } else {
            r
        };
        let mid_x = (node.x0 + node.x1) / 2.0;
        Port {
            x: pick(dx, r.x0, mid_x, r.x1),
            y: pick(dy, r.y0, mid_y, r.y1),
            dx,
            dy,
            x0: r.x0,
            y0: r.y0,
            x1: r.x1,
            y1: r.y1,
        }
    }

    fn route_points(&self, k: usize, s: &Port, e: &Port) -> Vec<f64> {
        let a = self.end_a[k];
        let b = self.end_b[k];
        let at = |i: usize, p: &Port| -> bool {
            let q = &self.paths[i];
            let n = q.len();
            (q[0] == p.x && q[1] == p.y) || (q[n - 2] == p.x && q[n - 1] == p.y)
        };
        let on_node = |r: &Rect| {
            self.node_space
                .hit_by(r, &|i, _| i as usize == a || i as usize == b)
        };
        let on_edge = |r: &Rect| {
            self.lines.hit_by(&wider(r), &|i, run| {
                at(i as usize, s) != at(i as usize, e) || !alongside(run, r)
            })
        };
        let either = |r: &Rect| on_node(r).or_else(|| on_edge(r));
        let routed = simplify(&route(s, e));
        let kept = if routed.len() >= 8 {
            cleared(&routed, &on_node, true).unwrap_or_else(|| routed.clone())
        } else {
            routed.clone()
        };
        if is_clear(&kept, &either) {
            return kept;
        }
        let Some(apart) = cleared(&kept, &either, false) else {
            return kept;
        };
        let out = self.folded(k, apart, s, e, &either);
        if routed.len() > 4 || out.len() == 4 {
            out
        } else {
            kept
        }
    }

    fn folded(
        &self,
        k: usize,
        p: Vec<f64>,
        s: &Port,
        e: &Port,
        blocked: route::Blocked,
    ) -> Vec<f64> {
        if s.dx == e.dx && s.dy == e.dy {
            return p;
        }
        let mut q = p.clone();
        let border = self.graph.edges[k].border;
        fold_jog(
            &mut q,
            &self.face(self.end_a[k], s, border.and_then(|b| b.source)),
            false,
        );
        fold_jog(
            &mut q,
            &self.face(self.end_b[k], e, border.and_then(|b| b.target)),
            true,
        );
        let out = simplify(&q);
        if is_clear(&out, blocked) {
            out
        } else {
            p
        }
    }

    fn face(&self, end: usize, p: &Port, border: Option<bool>) -> Port {
        if end >= self.n || border == Some(true) {
            return *p;
        }
        let a = self.anchor[end];
        let mid = (p.x0 + p.x1) / 2.0;
        Port {
            x0: jmax(p.x0, mid - a),
            x1: jmin(p.x1, mid + a),
            y1: jmin(p.y1, p.y0 + 2.0 * a),
            ..*p
        }
    }

    fn route_edge(&mut self, k: usize) -> Placed {
        let edge = &self.graph.edges[k];
        let border = edge.border;
        let mut s = self.port(self.end_a[k], self.side_a[k], border.and_then(|b| b.source));
        let mut e = self.port(self.end_b[k], self.side_b[k], border.and_then(|b| b.target));
        if s.dx == -e.dx && s.dy == -e.dy {
            if self.end_a[k] >= self.n && self.end_b[k] < self.n {
                in_line(&mut s, &e);
            } else if self.end_b[k] >= self.n && self.end_a[k] < self.n {
                in_line(&mut e, &s);
            }
        }
        if s.x == e.x && s.y == e.y && s.dx == e.dx {
            if s.dx != 0.0 {
                s.y = jmax(s.y0, s.y - m::LOOP_PART);
                e.y = jmin(e.y1, e.y + m::LOOP_PART);
            } else {
                s.x = jmax(s.x0, s.x - m::LOOP_PART);
                e.x = jmin(e.x1, e.x + m::LOOP_PART);
            }
        }
        let mut points = self.route_points(k, &s, &e);
        if points.len() < 4 {
            points.push(e.x);
            points.push(e.y);
        }
        let mg = m::ROUTE_MARGIN;
        let mut i = 0;
        while i < points.len() {
            let (x, y) = (points[i], points[i + 1]);
            self.grow(&Rect {
                x0: x - mg,
                y0: y - mg,
                x1: x + mg,
                y1: y + mg,
            });
            i += 2;
        }
        let route_points = to_route(&points);
        self.add_lines(k, edge, points.clone());
        let label = self.place_label(edge, &points, [&s, &e]);
        Placed {
            points: route_points,
            ports: (SIDES[self.side_a[k]], SIDES[self.side_b[k]]),
            label,
            start_label: None,
            end_label: None,
        }
    }

    fn add_lines(&mut self, k: usize, edge: &LayoutEdge, points: Vec<f64>) {
        let mut i = 0;
        while i + 3 < points.len() {
            let sort2 = |a: f64, b: f64| if a - b > 0.0 { (b, a) } else { (a, b) };
            let (x0, x1) = sort2(points[i], points[i + 2]);
            let (y0, y1) = sort2(points[i + 1], points[i + 3]);
            self.lines.add(Rect { x0, y0, x1, y1 }, k as i64);
            i += 2;
        }
        let n = points.len();
        for (marker, at, to) in [(edge.start_marker, 0, 2), (edge.end_marker, n - 2, n - 4)] {
            let Some(marker) = marker else { continue };
            let px = points[at];
            let py = points[at + 1];
            let len = crate::fdlibm::hypot(points[to] - px, points[to + 1] - py);
            let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
            let ux = (points[to] - px) / len;
            let uy = (points[to + 1] - py) / len;
            let cx = px + (ux * marker.length) / 2.0;
            let cy = py + (uy * marker.length) / 2.0;
            let w = ux.abs() * marker.length + uy.abs() * marker.width;
            let h = uy.abs() * marker.length + ux.abs() * marker.width;
            self.clutter.add(
                Rect {
                    x0: cx - w / 2.0,
                    y0: cy - h / 2.0,
                    x1: cx + w / 2.0,
                    y1: cy + h / 2.0,
                },
                -1,
            );
        }
        self.paths[k] = points;
    }

    /// The longest run and the longest flat one; records the upright runs.
    fn longest_runs(&mut self, points: &[f64]) -> (i64, i64, f64) {
        let (mut best, mut best_length, mut flat, mut flat_length) = (-1i64, -1.0, -1i64, -1.0);
        let mut i = 0;
        while i + 3 < points.len() {
            let horizontal = (points[i + 1] - points[i + 3]).abs() < 0.01;
            let length = (points[i] - points[i + 2]).abs() + (points[i + 1] - points[i + 3]).abs();
            if !horizontal {
                let lo = jmin(points[i + 1], points[i + 3]);
                self.runs.push(points[i]);
                self.runs.push(lo);
                self.runs.push(jmax(points[i + 1], points[i + 3]));
            }
            if length > best_length {
                best = i as i64;
                best_length = length;
            }
            if horizontal && length > flat_length {
                flat = i as i64;
                flat_length = length;
            }
            i += 2;
        }
        (best, flat, flat_length)
    }

    fn place_label(
        &mut self,
        edge: &LayoutEdge,
        points: &[f64],
        ends: [&Port; 2],
    ) -> Option<Point> {
        let (best, flat, flat_length) = self.longest_runs(points);
        let label = edge.label?;
        let at = if flat_length >= label.width + m::LABEL_PAD {
            flat
        } else {
            best
        };
        // `points[-1]` is undefined in TypeScript: a route always has a run.
        let at = at.max(0) as usize;
        let mut x = (points[at] + points[at + 2]) / 2.0;
        let mut y = (points[at + 1] + points[at + 3]) / 2.0;
        let w = label.width + m::LABEL_PAD;
        let h = label.height;
        let upright = (points[at] - points[at + 2]).abs() < 0.01;
        for p in ends {
            let r = Rect {
                x0: x - w / 2.0,
                y0: y - h / 2.0,
                x1: x + w / 2.0,
                y1: y + h / 2.0,
            };
            if !rect_hits(&p.rect(), &r) {
                continue;
            }
            if upright {
                x = if x >= (p.x0 + p.x1) / 2.0 {
                    p.x1 + w / 2.0 + m::LABEL_CLEAR
                } else {
                    p.x0 - w / 2.0 - m::LABEL_CLEAR
                };
            } else {
                y = if y >= (p.y0 + p.y1) / 2.0 {
                    p.y1 + h / 2.0 + m::LABEL_CLEAR
                } else {
                    p.y0 - h / 2.0 - m::LABEL_CLEAR
                };
            }
        }
        let spot = clear_spot(points, Point { x, y }, w, h, upright, &self.node_space);
        let r = Rect {
            x0: spot.x - w / 2.0,
            y0: spot.y - h / 2.0,
            x1: spot.x + w / 2.0,
            y1: spot.y + h / 2.0,
        };
        self.grow(&r);
        self.clutter.add(r, -1);
        Some(spot)
    }

    fn end_label(&mut self, k: usize, placed: &Placed, at_start: bool) -> Option<Point> {
        let edge = &self.graph.edges[k];
        let size = if at_start {
            edge.start_label
        } else {
            edge.end_label
        }?;
        let pts = &placed.points;
        let p = if at_start { pts[0] } else { pts[pts.len() - 1] };
        let q = if at_start { pts[1] } else { pts[pts.len() - 2] };
        let len = crate::fdlibm::hypot(q.x - p.x, q.y - p.y);
        let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
        let ux = (q.x - p.x) / len;
        let uy = (q.y - p.y) / len;
        let marker = if at_start {
            edge.start_marker
        } else {
            edge.end_marker
        };
        let along = (ux.abs() * size.width + uy.abs() * size.height) / 2.0 + m::END_LABEL_GAP;
        let across = (uy.abs() * size.width + ux.abs() * size.height) / 2.0 + m::END_LABEL_GAP;
        let base = along + marker.map_or(0.0, |mk| mk.length);
        let tries = jmin(END_LABEL_TRIES, 2.0 * (self.n + self.e + 1) as f64) as i64;
        let spot = |step: i64| -> Rect {
            let sign = if step % 2 == 0 { 1.0 } else { -1.0 };
            let off = across
                + marker.map_or(0.0, |mk| mk.width) / 2.0
                + (step / 2) as f64 * (2.0 * across);
            let cx = p.x + ux * base - uy * off * sign;
            let cy = p.y + uy * base + ux * off * sign;
            let (w, h) = (size.width, size.height);
            Rect {
                x0: cx - w / 2.0,
                y0: cy - h / 2.0,
                x1: cx + w / 2.0,
                y1: cy + h / 2.0,
            }
        };
        let free =
            |r: &Rect| self.node_space.hit(r, -2).is_none() && self.clutter.hit(r, -2).is_none();
        let mut r: Option<Rect> = None;
        for step in 0..tries {
            let at = spot(step);
            if free(&at) && self.lines.hit(&at, k as i64).is_none() {
                r = Some(at);
                break;
            }
        }
        if r.is_none() {
            for step in 0..tries {
                let at = spot(step);
                if free(&at) {
                    r = Some(at);
                    break;
                }
            }
        }
        let r = r.unwrap_or_else(|| spot(tries - 1));
        self.grow(&r);
        self.clutter.add(r, -1);
        Some(Point {
            x: (r.x0 + r.x1) / 2.0,
            y: (r.y0 + r.y1) / 2.0,
        })
    }

    fn group_box(&mut self, g: usize) -> (Rect, Point) {
        let r = self.group_rect(g);
        let (x, y) = (r.x0, r.y0);
        let w = r.x1 - r.x0;
        let head_w = self.head_w[g];
        let group = self.groups[g];
        let low = title_low(group);
        let side = if group.title_position.is_some() {
            title_align(group)
        } else {
            -1
        };
        let depth = self.head_h[g] + m::TITLE_GAP;
        let (lo, hi) = if low {
            (r.y1 - depth, r.y1)
        } else {
            (y, y + depth)
        };
        let mut crossings: Vec<f64> = Vec::new();
        let mut i = 0;
        while i < self.runs.len() {
            let (rx, from, to) = (self.runs[i], self.runs[i + 1], self.runs[i + 2]);
            if from < hi && to > lo && rx > x && rx < x + w {
                crossings.push(rx);
            }
            i += 3;
        }
        crossings.sort_by(|a, b| js_cmp(a - b));
        crossings.push(x + w - m::TITLE_RIGHT);
        let mut start = x + m::TITLE_LEFT;
        for &crossing in &crossings {
            if crossing - m::TITLE_CLEAR - start >= head_w {
                break;
            }
            start = jmax(start, crossing + m::TITLE_CLEAR);
        }
        if start + head_w > x + w - m::TITLE_RIGHT {
            start = x + m::TITLE_LEFT;
        }
        if side == 0 {
            start = x + (w - head_w) / 2.0;
        }
        if side > 0 {
            start = x + w - m::TITLE_LEFT - head_w;
        }
        self.grow(&r);
        let drop = m::TITLE_TOP + self.head_h[g] / 2.0;
        (
            r,
            Point {
                x: start + head_w / 2.0,
                y: if low { r.y1 - drop } else { y + drop },
            },
        )
    }

    fn model(mut self) -> LayoutModel {
        let mut placed: Vec<Placed> = (0..self.e).map(|k| self.route_edge(k)).collect();
        for (k, item) in placed.iter_mut().enumerate() {
            let start = self.end_label(k, item, true);
            let end = self.end_label(k, item, false);
            item.start_label = start;
            item.end_label = end;
        }
        let mut boxes: HashMap<&str, (Rect, Point)> = HashMap::with_capacity(self.g);
        for g in 0..self.g {
            let b = self.group_box(g);
            boxes.insert(&self.groups[g].id, b);
        }
        let pad = self.graph.diagram_padding.unwrap_or(0.0);
        let ox = pad - self.bounds.x0;
        let oy = pad - self.bounds.y0;
        let mut groups = IdMap::with_capacity(self.g);
        for group in &self.graph.groups {
            let (r, title) = boxes[group.id.as_str()];
            groups.set(
                &group.id,
                LayoutModelGroup {
                    x: (r.x0 + r.x1) / 2.0 + ox,
                    y: (r.y0 + r.y1) / 2.0 + oy,
                    width: r.x1 - r.x0,
                    height: r.y1 - r.y0,
                    title: Point {
                        x: title.x + ox,
                        y: title.y + oy,
                    },
                },
            );
        }
        let mv = |p: Point| Point {
            x: p.x + ox,
            y: p.y + oy,
        };
        let mut edges = IdMap::with_capacity(self.e);
        for (k, p) in placed.into_iter().enumerate() {
            edges.set(
                &self.graph.edges[k].id,
                LayoutModelEdge {
                    points: p
                        .points
                        .iter()
                        .map(|q| super::types::RoutePoint {
                            x: q.x + ox,
                            y: q.y + oy,
                            h: q.h,
                        })
                        .collect(),
                    label: p.label.map(mv),
                    start_label: p.start_label.map(mv),
                    end_label: p.end_label.map(mv),
                    ports: p.ports,
                    curve: None,
                    radius: None,
                },
            );
        }
        let mut nodes = IdMap::with_capacity(self.n);
        for (i, v) in self.graph.nodes.iter().enumerate() {
            let r = self.node_rects[i];
            nodes.set(
                &v.id,
                LayoutModelNode {
                    x: (r.x0 + r.x1) / 2.0 + ox,
                    y: (r.y0 + r.y1) / 2.0 + oy,
                    width: v.width,
                    height: v.height,
                },
            );
        }
        LayoutModel {
            width: self.bounds.x1 - self.bounds.x0 + 2.0 * pad,
            height: self.bounds.y1 - self.bounds.y0 + 2.0 * pad,
            nodes,
            edges,
            groups,
            direction: self.graph.direction,
        }
    }
}

/// The `compass` engine.
pub(crate) fn compass(graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    check(graph)?;
    let mut pixels = Pixels::new(graph);
    pixels.size_cells();
    pixels.group_cells();
    pixels.label_gaps();
    pixels.inset_groups();
    pixels.position();
    Ok(pixels.model())
}
