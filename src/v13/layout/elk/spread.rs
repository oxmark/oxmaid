//! Ports `packages/layout-elk/src/spread.ts` (Mermaid 13.0.0): arrowheads kept apart (#683).
//! The engine reads the first layout and finds the sides where three or more arrowheads end
//! closer together than an arrowhead is wide (`crowdedEnds`); it lays the graph out again with
//! every end on such a node a `FIXED_POS` port.

use std::collections::{HashMap, HashSet};

use super::geometry::{side_of, Rect};
use crate::v13::core::layout::types::{LayoutEdge, Point, Side};
use crate::v13::core::svg::escape::{js_max, js_min};

/// `ARROWHEAD_WIDTH`: the width of the default point arrowhead (redux, 12.78).
pub(crate) const ARROWHEAD_WIDTH: f64 = 12.78;

/// `LAST_LEG`: how long the last leg of a route has to be for the arrowhead at its end.
pub(crate) const LAST_LEG: f64 = 13.5 + 6.0 + 5.0;

/// `FEWEST_TO_SPREAD`.
const FEWEST_TO_SPREAD: usize = 3;

/// `END_CLEAR`.
const END_CLEAR: f64 = 0.5;

/// Which end of an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    Source,
    Target,
}

/// `PinnedPort`: one end of an edge pinned to its node, where on the box (from its top left).
#[derive(Clone, Debug)]
pub(crate) struct PinnedPort {
    pub edge: String,
    pub end: End,
    pub side: Side,
    pub x: f64,
    pub y: f64,
}

/// `Pinned`: node id → a port for every edge end on the node, in first-pinned order.
pub(crate) type Pinned = Vec<(String, Vec<PinnedPort>)>;

/// `EndAt`.
struct EndAt {
    port: PinnedPort,
    along: f64,
    head: f64,
}

fn across(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

/// `onSide`.
fn on_side(side: Side, along: f64, r: &Rect) -> (f64, f64) {
    if across(side) {
        (if side == Side::Left { 0.0 } else { r.width }, along)
    } else {
        (along, if side == Side::Top { 0.0 } else { r.height })
    }
}

/// `headAt`.
fn head_at(e: &LayoutEdge, end: End) -> f64 {
    let marker = match end {
        End::Source => e.start_marker,
        End::Target => e.end_marker,
    };
    let has = match end {
        End::Source => e.heads.is_some_and(|h| h.source),
        End::Target => e.heads.map_or(true, |h| h.target),
    };
    if !has && marker.is_none() {
        return 0.0;
    }
    js_max(ARROWHEAD_WIDTH, marker.map_or(0.0, |m| m.width))
}

/// `Math.max(...xs)` (`-Infinity` for none).
fn max_of(xs: impl Iterator<Item = f64>) -> f64 {
    xs.fold(f64::NEG_INFINITY, js_max)
}

/// `crowded`.
fn crowded(ends: &[EndAt]) -> bool {
    let heads: Vec<&EndAt> = ends.iter().filter(|e| e.head > 0.0).collect();
    if heads.len() < FEWEST_TO_SPREAD {
        return false;
    }
    let width = max_of(heads.iter().map(|e| e.head));
    heads
        .windows(2)
        .any(|w| w[1].along - w[0].along < width - 1e-6)
}

/// `spread`.
fn spread(ends: &[EndAt], r: &Rect) -> Vec<PinnedPort> {
    let side = ends[0].port.side;
    let length = if across(side) { r.height } else { r.width };
    let width = max_of(ends.iter().map(|e| e.head));
    let gap = js_min(
        width,
        (length - 2.0 * END_CLEAR) / (ends.len() as f64 - 1.0),
    );
    let run = gap * (ends.len() as f64 - 1.0);
    let mid = ends.iter().fold(0.0, |s, e| s + e.along) / ends.len() as f64;
    let first = js_min(js_max(mid - run / 2.0, END_CLEAR), length - END_CLEAR - run);
    ends.iter()
        .enumerate()
        .map(|(i, e)| {
            let (x, y) = on_side(side, first + gap * i as f64, r);
            PinnedPort {
                edge: e.port.edge.clone(),
                end: e.port.end,
                side,
                x,
                y,
            }
        })
        .collect()
}

/// `endAt`.
fn end_at(e: &LayoutEdge, end: End, route: &[Point], r: &Rect) -> EndAt {
    let p = match end {
        End::Source => route[0],
        End::Target => route[route.len() - 1],
    };
    let side = side_of(r, p);
    let along = if across(side) { p.y - r.y } else { p.x - r.x };
    let (x, y) = on_side(side, along, r);
    EndAt {
        port: PinnedPort {
            edge: e.id.clone(),
            end,
            side,
            x,
            y,
        },
        along,
        head: head_at(e, end),
    }
}

/// `pinsOf`: the ports of a node whose ends are `ends`, or `None` when no side is crowded.
fn pins_of(ends: Vec<EndAt>, r: &Rect) -> Option<Vec<PinnedPort>> {
    let mut sides: Vec<(Side, Vec<EndAt>)> = Vec::new();
    for e in ends {
        match sides.iter_mut().find(|(s, _)| *s == e.port.side) {
            Some((_, list)) => list.push(e),
            None => sides.push((e.port.side, vec![e])),
        }
    }
    // Sorted along the side; a stable sort keeps the edge order of ends on one spot.
    for (_, list) in &mut sides {
        list.sort_by(|a, b| {
            let d = a.along - b.along;
            if d < 0.0 {
                std::cmp::Ordering::Less
            } else if d > 0.0 {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
    }
    if !sides.iter().any(|(_, l)| crowded(l)) {
        return None;
    }
    Some(
        sides
            .iter()
            .flat_map(|(_, list)| {
                if crowded(list) {
                    spread(list, r)
                } else {
                    list.iter().map(|e| e.port.clone()).collect()
                }
            })
            .collect(),
    )
}

/// `crowdedEnds`: the nodes to lay out again with their ends pinned. `routes` holds the route
/// of each edge that has one, source to target; groups and nodes with ports are in `skip`.
pub(crate) fn crowded_ends(
    edges: &[LayoutEdge],
    boxes: &HashMap<&str, Rect>,
    routes: &HashMap<&str, Vec<Point>>,
    skip: &HashSet<&str>,
) -> Pinned {
    let looped: HashSet<&str> = edges
        .iter()
        .filter(|e| e.source == e.target)
        .map(|e| e.source.as_str())
        .collect();
    // `endsByNode`, nodes in first-added order.
    let mut by_node: Vec<(&str, Vec<EndAt>)> = Vec::new();
    let mut at: HashMap<&str, usize> = HashMap::new();
    for e in edges {
        let Some(route) = routes.get(e.id.as_str()) else {
            continue;
        };
        if route.len() < 2 || e.source == e.target {
            continue;
        }
        for (end, id) in [
            (End::Source, e.source.as_str()),
            (End::Target, e.target.as_str()),
        ] {
            let Some(r) = boxes.get(id) else {
                continue;
            };
            if skip.contains(id) || looped.contains(id) {
                continue;
            }
            let ea = end_at(e, end, route, r);
            match at.get(id) {
                Some(&k) => by_node[k].1.push(ea),
                None => {
                    at.insert(id, by_node.len());
                    by_node.push((id, vec![ea]));
                }
            }
        }
    }
    let mut pinned = Pinned::new();
    for (id, ends) in by_node {
        if let Some(pins) = pins_of(ends, &boxes[id]) {
            pinned.push((id.to_string(), pins));
        }
    }
    pinned
}
