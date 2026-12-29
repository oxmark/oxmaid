//! Ports `packages/core/src/layout/layered/{grid,grid-layout,grid-model,grid-obstacles}.ts`
//! (Mermaid 13.0.0): what the layered engine does differently on a grid of character cells
//! (D78, D140), for the text output. The quantum is always 1 (`check` refuses another), so
//! `LayeredOptions::grid` is a flag and the divisions by the cell are left out.

use std::collections::{HashMap, HashSet};

use super::compound::{CEdge, CNode};
use super::end_markers::Rect;
use super::layered::{jmax, jmin, js_order, Graph, LNode, LABEL, NODE};
use crate::v13::core::layout::js_round;
use crate::v13::core::layout::types::{
    IdMap, LayoutGraph, LayoutModel, LayoutModelEdge, LayoutModelGroup, LayoutModelNode, Point,
    RoutePoint, Side, Size,
};
use crate::v13::core::layout::units::LayoutMetrics;

/// Drops float noise so that values that agree keep agreeing.
fn drop_noise(v: f64) -> f64 {
    js_round(v * 1e6) / 1e6
}

pub(crate) fn floor_to(v: f64) -> f64 {
    drop_noise(v).floor()
}

pub(crate) fn ceil_to(v: f64) -> f64 {
    drop_noise(v).ceil()
}

/// Puts a box edge on the grid (ties go up).
pub(crate) fn edge_on(v: f64) -> f64 {
    js_round(drop_noise(v))
}

/// Puts a line in the middle of a cell.
pub(crate) fn mid_cell(v: f64) -> f64 {
    js_round(drop_noise(v - 0.5)) + 0.5
}

/// A length scaled for a tight layout stays whole cells (`hooks.scale`).
pub(crate) fn scale(v: f64, by: f64) -> f64 {
    jmax(1.0, edge_on(v * by))
}

/// The room a line of an own edge keeps from the member's right corner (`ownLineInset`).
pub(crate) fn own_line_inset(w: f64) -> f64 {
    if w >= 3.0 {
        1.5
    } else {
        0.5
    }
}

/// The box width that keeps the content centred on whole cells (`centred`).
pub(crate) fn centred(box_w: f64, content_w: f64) -> f64 {
    if js_round(box_w - content_w) % 2.0 != 0.0 {
        box_w + 1.0
    } else {
        box_w
    }
}

/// The box width, at least `box_w`, that keeps the labels' right edge a cell inside the frame.
pub(crate) fn widen(box_w: f64, content_w: f64, right: f64) -> f64 {
    let mut w = box_w;
    while floor_to((w - content_w) / 2.0) + right > w - 1.0 + 1e-9 {
        w += 2.0;
    }
    w
}

/// Puts the cross-flow positions on the grid (`onGrid`): box edges on it, bends and port nodes
/// on the middle of a cell, each edge end on a cell of its own along its node's side. Returns
/// the middle of each label's box.
pub(super) fn on_grid(
    g: &mut Graph,
    nodes: &[LNode],
    xs: &mut [f64],
    efh: &[u8],
    eth: &[u8],
) -> Vec<f64> {
    let was = xs.to_vec();
    let mut label_at = vec![0f64; g.n];
    for i in 0..g.n {
        let w = g.w[i];
        if g.kind[i] == LABEL {
            xs[i] = mid_cell(was[i]);
            label_at[i] = edge_on(xs[i] - w / 2.0) + w / 2.0;
        } else if w > 0.0 {
            xs[i] = edge_on(was[i] - w / 2.0) + w / 2.0;
        } else {
            xs[i] = mid_cell(was[i]);
        }
    }
    let pitch = jmax(1.0, edge_on(g.m.port_pitch));
    for v in 0..g.real {
        if g.w[v] <= 0.0 || nodes[v].kind != NODE {
            continue;
        }
        // The box itself, not the room laid out for it: a self-loop widens that.
        let half = jmin(g.w[v] / 2.0, nodes[v].span / 2.0 + g.m.corner);
        let lo = xs[v] - half + 1.5;
        let hi = jmax(lo, xs[v] + half - 1.5);
        for side in 0..2 {
            let (start, list, dx, held) = if side == 0 {
                (&g.pred_start, &g.pred_e, &mut g.etd, eth)
            } else {
                (&g.succ_start, &g.succ_e, &mut g.efd, efh)
            };
            let mut ends: Vec<usize> = (start[v]..start[v + 1])
                .map(|k| list[k as usize] as usize)
                .collect();
            if ends.is_empty() {
                continue;
            }
            let want = |dx: &[f64], e: usize| mid_cell(was[v] + dx[e]);
            ends.sort_by(|&a, &b| {
                js_order(want(dx, a) - want(dx, b))
                    .then(js_order(dx[a] - dx[b]))
                    .then(a.cmp(&b))
            });
            // A held end moves with its node: its offset leads to a cell the caller placed.
            let fixed: Vec<bool> = ends.iter().map(|&e| held[e] == 1).collect();
            let mut at: Vec<f64> = ends
                .iter()
                .zip(&fixed)
                .map(|(&e, &f)| {
                    if f {
                        xs[v] + dx[e]
                    } else {
                        jmin(jmax(want(dx, e), lo), hi)
                    }
                })
                .collect();
            spread_on_grid(&mut at, &fixed, lo, hi, pitch);
            for (i, &e) in ends.iter().enumerate() {
                dx[e] = at[i] - xs[v];
            }
        }
    }
    label_at
}

/// Spreads the ends along one side, in order, between the cells `lo` and `hi`: at `pitch` where
/// every free end fits between the held ones, else one cell apart.
fn spread_on_grid(at: &mut [f64], fixed: &[bool], lo: f64, hi: f64, pitch: f64) {
    let fits = |step: f64| -> (Vec<f64>, bool) {
        let mut fit = at.to_vec();
        for i in 1..fit.len() {
            if !fixed[i] && fit[i] < fit[i - 1] + step {
                fit[i] = fit[i - 1] + step;
            }
        }
        let mut ok = true;
        for i in (0..fit.len()).rev() {
            if fixed[i] {
                continue;
            }
            let cap = if i + 1 < fit.len() {
                jmin(hi, fit[i + 1] - step)
            } else {
                hi
            };
            fit[i] = jmin(fit[i], cap);
            if fit[i] < lo || (i > 0 && fit[i] < fit[i - 1] + step) {
                ok = false;
            }
        }
        (fit, ok)
    };
    let fit = match (pitch > 1.0).then(|| fits(pitch)) {
        Some((fit, true)) => fit,
        _ => fits(1.0).0,
    };
    for i in 0..at.len() {
        if !fixed[i] {
            at[i] = jmax(lo, jmin(hi, fit[i]));
        }
    }
}

/// The middle of a cell on the top side of `b`, off its corners, nearest the middle and at least
/// `pitch` (else one cell) from where other routes already end there (`freeTop`).
pub(crate) fn free_top(b: &CNode, edges: &[CEdge], port_pitch: f64) -> f64 {
    let pitch = edge_on(port_pitch);
    let top = b.y - b.h / 2.0;
    let lo = b.x - b.w / 2.0 + 1.5;
    let hi = b.x + b.w / 2.0 - 1.5;
    let mut used: Vec<f64> = Vec::new();
    for e in edges {
        let r = &e.route;
        if r.len() < 6 {
            continue;
        }
        for k in [0, r.len() - 3] {
            if (r[k + 1] - top).abs() < 1e-6 && r[k] >= lo && r[k] <= hi {
                used.push(r[k]);
            }
        }
    }
    let mid = mid_cell(b.x);
    let mut cells: Vec<f64> = Vec::new();
    let mut x = lo;
    while x <= hi + 1e-6 {
        cells.push(x);
        x += 1.0;
    }
    cells.sort_by(|p, q| js_order((p - mid).abs() - (q - mid).abs()).then(js_order(p - q)));
    for gap in [jmax(pitch, 1.0), 1.0] {
        for &x in &cells {
            if used.iter().all(|u| (u - x).abs() >= gap - 1e-6) {
                return x;
            }
        }
    }
    mid
}

/// The rows of the `count` tracks of a gap whose free rows run from `lo` to `hi` (`trackRows`):
/// each track a row of its own, near `ideal`, the px profile's.
pub(crate) fn track_rows(lo: f64, hi: f64, count: i32, ideal: impl Fn(i32) -> f64) -> Vec<f64> {
    let mut list: Vec<f64> = Vec::with_capacity(count.max(0) as usize);
    for t in 0..count {
        let at = jmin(jmax(mid_cell(ideal(t)), lo), hi);
        list.push(match list.last() {
            Some(&l) if at < l + 1.0 => l + 1.0,
            _ => at,
        });
    }
    for t in (0..list.len()).rev() {
        if list[t] > hi {
            list[t] = hi - (list.len() - 1 - t) as f64;
        }
    }
    list
}

/// The room `k` edge ends take along one side: a cell each, `pitch` apart, off both corners.
fn side_room(k: f64, pitch: f64) -> f64 {
    (k - 1.0) * pitch + 3.0
}

/// Edge ends on each side: top, right, bottom, left.
type SideCount = [f64; 4];

fn side_index(s: Side) -> usize {
    match s {
        Side::Top => 0,
        Side::Right => 1,
        Side::Bottom => 2,
        Side::Left => 3,
    }
}

/// Grows the sides that have more ends than cells, and lays out again (`growOnGrid`). Returns
/// the graph as grown (`None`: as given), and its model.
pub(crate) fn grow_on_grid(
    graph: &LayoutGraph,
    first: LayoutModel,
    rerun: impl Fn(&LayoutGraph) -> LayoutModel,
) -> (Option<LayoutGraph>, LayoutModel) {
    let mut model = first;
    let pitch = jmax(1.0, edge_on(graph.metrics.unwrap_or_default().port_pitch));
    let mut grown: Option<LayoutGraph> = None;
    for _ in 0..3 {
        let current = grown.as_ref().unwrap_or(graph);
        let crowded = place_titles(current, &mut model);
        let mut count: HashMap<&str, SideCount> = HashMap::new();
        for e in &current.edges {
            let Some(placed) = model.edges.get(&e.id) else {
                continue;
            };
            count.entry(&e.source).or_default()[side_index(placed.ports.0)] += 1.0;
            count.entry(&e.target).or_default()[side_index(placed.ports.1)] += 1.0;
        }
        // Edges that cross a group's border take a cell of that side too.
        for g in &current.groups {
            let Some(b) = model.groups.get(&g.id) else {
                continue;
            };
            let n = crossings(b, &model);
            if n.iter().any(|&n| n > 0.0) {
                let c = count.entry(&g.id).or_default();
                for (c, n) in c.iter_mut().zip(n) {
                    *c += n;
                }
            }
        }
        let need = |id: &str, width: f64, height: f64| -> (f64, f64) {
            let Some(c) = count.get(id) else {
                return (width, height);
            };
            let across = jmax(c[0], c[2]);
            let along = jmax(c[3], c[1]);
            (
                if across > 0.0 {
                    jmax(width, side_room(across, pitch))
                } else {
                    width
                },
                if along > 0.0 {
                    jmax(height, side_room(along, pitch))
                } else {
                    height
                },
            )
        };
        let mut next: Option<LayoutGraph> = None;
        for (i, n) in current.nodes.iter().enumerate() {
            let (width, height) = need(&n.id, n.width, n.height);
            if width != n.width || height != n.height {
                let node = &mut next.get_or_insert_with(|| current.clone()).nodes[i];
                node.width = width;
                node.height = height;
            }
        }
        // A group grows by padding: sideways evenly, downwards at the bottom so the title stays
        // on the top border.
        for (i, g) in current.groups.iter().enumerate() {
            let Some(placed) = model.groups.get(&g.id) else {
                continue;
            };
            let (width, height) = need(&g.id, placed.width, placed.height);
            let dx = jmax(
                ((width - placed.width) / 2.0).ceil(),
                crowded.get(&g.id).copied().unwrap_or(0.0),
            );
            let dy = height - placed.height;
            if dx == 0.0 && dy == 0.0 {
                continue;
            }
            let p = &mut next.get_or_insert_with(|| current.clone()).groups[i].padding;
            p.right += dx;
            p.bottom += dy;
            p.left += dx;
        }
        let Some(next) = next else { break };
        model = rerun(&next);
        grown = Some(next);
    }
    place_titles(grown.as_ref().unwrap_or(graph), &mut model);
    (grown, model)
}

/// A column of the grid as a map key: route points sit on whole or half cells.
fn col(x: f64) -> i64 {
    (x * 2.0) as i64
}

/// Moves each group's title along its top border to the nearest run of cells no route touches
/// (`placeTitles`). Returns the groups whose titles found none, with the cells to grow by.
fn place_titles(graph: &LayoutGraph, model: &mut LayoutModel) -> HashMap<String, f64> {
    let mut crowded = HashMap::new();
    for g in &graph.groups {
        let width = g.title.map_or(0.0, |t| t.width);
        let Some(placed) = model.groups.get(&g.id).copied() else {
            continue;
        };
        if width <= 0.0 {
            continue;
        }
        let left = placed.x - placed.width / 2.0 + 0.5;
        let right = left + placed.width - 1.0;
        let row = placed.y - placed.height / 2.0 + 0.5;
        // Cells of the border row routes run through.
        let mut crossed: HashSet<i64> = HashSet::new();
        for e in model.edges.values() {
            let p = &e.points;
            for i in 0..p.len() {
                let a = p[i.saturating_sub(1)];
                let b = p[i];
                if jmin(a.y, b.y) > row || jmax(a.y, b.y) < row {
                    continue;
                }
                let mut x = jmin(a.x, b.x);
                while x <= jmax(a.x, b.x) {
                    crossed.insert(col(x));
                    x += 1.0;
                }
            }
        }
        // The group's own edges off its top side end on the row above.
        let ends = top_ends(graph, model, &g.id, row - 1.0);
        let mut used = crossed.clone();
        used.extend(ends.iter().map(|e| col(e.x)));
        let middle = js_round(placed.title.x - width / 2.0 + 0.5);
        let clear = |lo: f64, cells: &HashSet<i64>| -> bool {
            let mut x = lo - 1.0;
            while x <= lo + width {
                if cells.contains(&col(x)) {
                    return false;
                }
                x += 1.0;
            }
            true
        };
        let mut runs: Vec<f64> = Vec::new();
        let mut lo = left + 1.0;
        while lo + width - 1.0 <= right - 1.0 {
            runs.push(lo);
            lo += 1.0;
        }
        runs.sort_by(|a, b| {
            js_order((a - middle).abs() - (b - middle).abs()).then(js_order(a - b))
        });
        let mut best = runs.iter().copied().find(|&lo| clear(lo, &used));
        if best.is_none() {
            // Ends under the title move to the nearest cell of the row above outside its band.
            for &lo in &runs {
                if !clear(lo, &crossed) {
                    continue;
                }
                let in_band = |x: f64| x >= lo - 1.0 && x <= lo + width;
                let Some(moves) = step_aside(&ends, &crossed, &in_band, left + 1.0, right - 1.0)
                else {
                    continue;
                };
                for (end, x) in moves {
                    move_end(model, &ends[end], x);
                }
                best = Some(lo);
                break;
            }
        }
        let Some(best) = best else {
            if !clear(middle, &used) {
                let inner: Vec<f64> = crossed
                    .iter()
                    .map(|&x| x as f64 / 2.0)
                    .filter(|&x| x > left && x < right)
                    .collect();
                let more = if inner.is_empty() {
                    // Only the group's own ends: room for the title, its blanks and each end.
                    let room = right - left - 1.0;
                    let need = width + 2.0 + ends.len() as f64;
                    ((need - room) / 2.0).ceil()
                } else {
                    let first = inner.iter().copied().fold(f64::INFINITY, jmin);
                    let last = inner.iter().copied().fold(f64::NEG_INFINITY, jmax);
                    let room = jmax(jmax(first - (left + 1.0), right - 1.0 - last), 0.0) - 1.0;
                    (width - room).ceil()
                };
                crowded.insert(g.id.clone(), jmax(1.0, more));
            }
            continue;
        };
        if let Some(p) = model.groups.get_mut(&g.id) {
            p.title.x = best + width / 2.0 - 0.5;
        }
    }
    crowded
}

struct TopEnd {
    edge: String,
    target: bool,
    x: f64,
    /// Whether the route runs straight for two cells or more from the end: room for a jog.
    jog: bool,
}

/// The ends of a group's own edges that sit on `row`, above its top border.
fn top_ends(graph: &LayoutGraph, model: &LayoutModel, id: &str, row: f64) -> Vec<TopEnd> {
    let mut out = Vec::new();
    let jog = |a: &RoutePoint, b: Option<&RoutePoint>| {
        b.is_some_and(|b| a.x == b.x && (b.y - a.y).abs() >= 2.0)
    };
    for e in &graph.edges {
        let Some(placed) = model.edges.get(&e.id) else {
            continue;
        };
        let p = &placed.points;
        let (Some(first), Some(last)) = (p.first(), p.last()) else {
            continue;
        };
        if e.source == id && placed.ports.0 == Side::Top && first.y == row {
            out.push(TopEnd {
                edge: e.id.clone(),
                target: false,
                x: first.x,
                jog: jog(first, p.get(1)),
            });
        }
        if e.target == id && placed.ports.1 == Side::Top && last.y == row {
            out.push(TopEnd {
                edge: e.id.clone(),
                target: true,
                x: last.x,
                jog: jog(last, p.len().checked_sub(2).map(|i| &p[i])),
            });
        }
    }
    out
}

/// New cells for the ends under a title band: the nearest free cell of the row each, off the
/// corners and the band; only ends whose last stretch has room can jog.
fn step_aside(
    ends: &[TopEnd],
    crossed: &HashSet<i64>,
    in_band: &dyn Fn(f64) -> bool,
    min: f64,
    max: f64,
) -> Option<Vec<(usize, f64)>> {
    let mut taken = crossed.clone();
    taken.extend(ends.iter().filter(|e| !in_band(e.x)).map(|e| col(e.x)));
    let mut moves = Vec::new();
    for (i, end) in ends.iter().enumerate() {
        if !in_band(end.x) {
            continue;
        }
        if !end.jog {
            return None;
        }
        let mut to = None;
        let mut d = 1.0;
        while to.is_none() && (end.x - d >= min || end.x + d <= max) {
            to = [end.x - d, end.x + d]
                .into_iter()
                .find(|&x| x >= min && x <= max && !in_band(x) && !taken.contains(&col(x)));
            d += 1.0;
        }
        let to = to?;
        taken.insert(col(to));
        moves.push((i, to));
    }
    Some(moves)
}

/// Moves one end along its row to `x`, with a jog in the cell before it.
fn move_end(model: &mut LayoutModel, end: &TopEnd, x: f64) {
    let Some(placed) = model.edges.get_mut(&end.edge) else {
        return;
    };
    let p = &mut placed.points;
    if p.len() < 2 {
        return;
    }
    if end.target {
        p.reverse();
    }
    let (a, b) = (p[0], p[1]);
    let y = a.y
        + if b.y > a.y {
            1.0
        } else if b.y < a.y {
            -1.0
        } else {
            0.0
        };
    p.splice(
        0..1,
        [
            RoutePoint { x, ..a },
            RoutePoint { x, y, h: false },
            RoutePoint { x: a.x, y, h: true },
        ],
    );
    if end.target {
        p.reverse();
    }
}

/// How many route segments cross each side of a group's border (`crossings`).
fn crossings(g: &LayoutModelGroup, model: &LayoutModel) -> SideCount {
    let left = g.x - g.width / 2.0 + 0.5;
    let top = g.y - g.height / 2.0 + 0.5;
    let right = left + g.width - 1.0;
    let bottom = top + g.height - 1.0;
    let mut out = SideCount::default();
    let across = |v: f64, lo: f64, hi: f64| (lo < v && v < hi) || (hi < v && v < lo);
    for e in model.edges.values() {
        for w in e.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            if a.x == b.x && a.x > left && a.x < right {
                if across(top, a.y, b.y) {
                    out[0] += 1.0;
                }
                if across(bottom, a.y, b.y) {
                    out[2] += 1.0;
                }
            } else if a.y == b.y && a.y > top && a.y < bottom {
                if across(left, a.x, b.x) {
                    out[3] += 1.0;
                }
                if across(right, a.x, b.x) {
                    out[1] += 1.0;
                }
            }
        }
    }
    out
}

/// Whether `inner` sits somewhere inside the group `outer`.
fn nested_in(cnodes: &[CNode], inner: usize, outer: usize) -> bool {
    let mut p = cnodes[inner].parent;
    // At most one step per node: a cycle of parents ends the search as a repeat would.
    for _ in 0..cnodes.len() {
        if p < 0 {
            return false;
        }
        if p as usize == outer {
            return true;
        }
        p = cnodes[p as usize].parent;
    }
    false
}

/// A group with an edge to one of its own members gets a row more at the top (`roomForMembers`).
pub(crate) fn room_for_members(cnodes: &mut [CNode], ends: &[(usize, usize)]) {
    let mut done = HashSet::new();
    for &(a, b) in ends {
        for (g, m) in [(a, b), (b, a)] {
            if !cnodes[g].is_group || done.contains(&g) || !nested_in(cnodes, m, g) {
                continue;
            }
            cnodes[g].pad_top += 1.0;
            done.insert(g);
        }
    }
}

/// Whether one of the two sits somewhere inside the other.
pub(crate) fn is_own_edge(cnodes: &[CNode], a: usize, b: usize) -> bool {
    nested_in(cnodes, a, b) || nested_in(cnodes, b, a)
}

/// A route in cells: each end moves half a cell out of its box, and points that repeat or sit
/// midway along a straight run are dropped (`ontoCells`).
pub(crate) fn onto_cells(mut pts: Vec<RoutePoint>, from: Side, to: Side) -> Vec<RoutePoint> {
    let out = |p: &mut RoutePoint, side: Side| match side {
        Side::Top => p.y -= 0.5,
        Side::Bottom => p.y += 0.5,
        Side::Left => p.x -= 0.5,
        Side::Right => p.x += 0.5,
    };
    let Some(first) = pts.first_mut() else {
        return pts;
    };
    out(first, from);
    if let Some(last) = pts.last_mut() {
        out(last, to);
    }
    let mut kept: Vec<RoutePoint> = Vec::with_capacity(pts.len());
    for p in pts {
        let n = kept.len();
        if n > 0 {
            let last = kept[n - 1];
            if last.x == p.x && last.y == p.y {
                continue;
            }
            if n > 1 {
                let before = kept[n - 2];
                if (before.x == last.x && last.x == p.x) || (before.y == last.y && last.y == p.y) {
                    kept.pop();
                }
            }
        }
        kept.push(p);
    }
    if kept.len() == 1 {
        kept.push(kept[0]);
    }
    kept
}

/// A self-loop on the grid, in cells (`gridLoop`): the `nth` of `count` out of one side and back
/// into it.
pub(crate) fn grid_loop(
    b: &LayoutModelNode,
    below: bool,
    label: Option<Size>,
    m: &LayoutMetrics,
    nth: f64,
    count: f64,
) -> LayoutModelEdge {
    let pitch = jmax(1.0, edge_on(m.port_pitch));
    let left = b.x - b.width / 2.0 + 0.5;
    let top = b.y - b.height / 2.0 + 0.5;
    let right = left + b.width - 1.0;
    let bottom = top + b.height - 1.0;
    let pair = |lo: f64, hi: f64| -> (f64, f64) {
        let first = jmax(
            lo + 1.0,
            floor_to((lo + hi - (2.0 * count - 1.0) * pitch) / 2.0),
        );
        let a = jmin(hi - 1.0, first + 2.0 * nth * pitch);
        (a, jmin(hi - 1.0, a + pitch))
    };
    let reach = jmax(1.0, edge_on(m.r#loop)) - 1.0;
    let gap = edge_on(m.loop_gap);
    let at = |x: f64, y: f64, h: bool| RoutePoint { x, y, h };
    let (points, label, side) = if below {
        let (x0, x1) = pair(left, right);
        let y = bottom + 1.0;
        let out = y + reach;
        (
            vec![
                at(x0, y, false),
                at(x0, out, false),
                at(x1, out, true),
                at(x1, y, false),
            ],
            label.map(|l| Point {
                x: left + floor_to((b.width - l.width) / 2.0) + l.width / 2.0 - 0.5,
                y: out + 1.0 + gap + l.height / 2.0 - 0.5,
            }),
            Side::Bottom,
        )
    } else {
        let (y0, y1) = pair(top, bottom);
        let x = right + 1.0;
        let out = x + reach;
        (
            vec![
                at(x, y0, true),
                at(out, y0, true),
                at(out, y1, false),
                at(x, y1, true),
            ],
            label.map(|l| Point {
                x: out + 1.0 + gap + l.width / 2.0 - 0.5,
                y: floor_to((y0 + y1 + 1.0 - l.height) / 2.0) + l.height / 2.0 - 0.5,
            }),
            Side::Right,
        )
    };
    LayoutModelEdge {
        points,
        label,
        start_label: None,
        end_label: None,
        ports: (side, side),
        curve: None,
        radius: None,
    }
}

/// What a grid drawing puts in cells an edge-end label must move past (`gridObstacles`): each
/// route's end cell, and each group's border rows and columns.
#[derive(Default)]
pub(crate) struct GridObstacles {
    pub ends: Vec<Rect>,
    pub rows: Vec<Rect>,
    pub columns: Vec<Rect>,
}

pub(crate) fn grid_obstacles(
    edges: &IdMap<LayoutModelEdge>,
    groups: &IdMap<LayoutModelGroup>,
) -> GridObstacles {
    let mut out = GridObstacles::default();
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| Rect { x0, y0, x1, y1 };
    for e in edges.values() {
        for p in [e.points.first(), e.points.last()].into_iter().flatten() {
            out.ends
                .push(rect(p.x - 0.5, p.y - 0.5, p.x + 0.5, p.y + 0.5));
        }
    }
    for g in groups.values() {
        let x0 = g.x - g.width / 2.0;
        let y0 = g.y - g.height / 2.0;
        let x1 = x0 + g.width;
        let y1 = y0 + g.height;
        out.rows.push(rect(x0, y0, x1, y0 + 1.0));
        out.rows.push(rect(x0, y1 - 1.0, x1, y1));
        out.columns.push(rect(x0, y0, x0 + 1.0, y1));
        out.columns.push(rect(x1 - 1.0, y0, x1, y1));
    }
    out
}
