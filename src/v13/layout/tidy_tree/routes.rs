//! Ports `packages/layout-tidy-tree/src/routes.ts` (Mermaid 13.0.0): tree edges (port to port,
//! or a stepped bus), the other edges (border to border, self-loops), and edge labels placed
//! clear of nodes, markers and each other.

use super::direction::{direction_spec, port_point_on_box, Rect};
use crate::fdlibm::hypot;
use crate::v13::core::layout::box_exit::box_exit;
use crate::v13::core::layout::types::{
    Dir, EdgeRouting, EndMarker, LayoutEdge, LayoutGraph, LayoutModelEdge, Point, RoutePoint, Side,
    Size,
};
use crate::v13::core::svg::escape::{js_max, js_min};

/// `RoutedEdge`.
pub(crate) struct RoutedEdge {
    pub route: LayoutModelEdge,
    pub tree_dir: Option<Dir>,
    pub is_self_loop: bool,
}

const LABEL_GAP: f64 = 4.0;
const CLEAR_SLACK: f64 = 0.25;
const OWN_EPS: f64 = 1e-6;

fn size_depth(size: Option<Size>, horizontal: bool) -> f64 {
    size.map_or(0.0, |s| if horizontal { s.width } else { s.height })
}

fn size_breadth(size: Option<Size>, horizontal: bool) -> f64 {
    size.map_or(0.0, |s| if horizontal { s.height } else { s.width })
}

/// `endReserves`: `(start, end)`.
fn end_reserves(edge: &LayoutEdge, head_room: f64) -> (f64, f64) {
    (
        edge.start_marker.map_or(0.0, |m| m.length),
        js_max(edge.end_marker.map_or(0.0, |m| m.length), head_room),
    )
}

/// `edgeLabelDepth`: the depth a tree edge reserves for its labels and end markers.
pub(crate) fn edge_label_depth(
    edge: &LayoutEdge,
    horizontal: bool,
    head_room: f64,
    stepped: bool,
) -> f64 {
    let dm = size_depth(edge.label, horizontal);
    let ds = size_depth(edge.start_label, horizontal);
    let de = size_depth(edge.end_label, horizontal);
    if dm == 0.0 && ds == 0.0 && de == 0.0 {
        return 0.0;
    }
    if ds == 0.0 && de == 0.0 {
        return dm;
    }
    let (start, end) = end_reserves(edge, head_room);
    if dm == 0.0 && !stepped {
        let start_span = if ds > 0.0 {
            start + ds + LABEL_GAP
        } else {
            start
        };
        let end_span = if de > 0.0 { end + de + LABEL_GAP } else { end };
        return start_span + end_span + LABEL_GAP;
    }
    let start_half = if ds > 0.0 {
        start + ds + 2.0 * LABEL_GAP + dm / 2.0
    } else {
        start + dm / 2.0
    };
    let end_half = if de > 0.0 {
        end + de + 2.0 * LABEL_GAP + dm / 2.0
    } else {
        end + dm / 2.0
    };
    2.0 * js_max(start_half, end_half)
}

/// `edgeLabelBreadth`.
pub(crate) fn edge_label_breadth(edge: &LayoutEdge, horizontal: bool) -> f64 {
    js_max(
        js_max(
            size_breadth(edge.label, horizontal),
            size_breadth(edge.start_label, horizontal),
        ),
        size_breadth(edge.end_label, horizontal),
    )
}

fn model_edge(points: Vec<RoutePoint>, ports: (Side, Side)) -> LayoutModelEdge {
    LayoutModelEdge {
        points,
        label: None,
        start_label: None,
        end_label: None,
        ports,
        curve: None,
        radius: None,
    }
}

/// `routeTreeEdge`: port to port, or a four-point bus when `stepped`.
pub(crate) fn route_tree_edge(
    direction: Dir,
    source: Rect,
    target: Rect,
    routing: Option<EdgeRouting>,
) -> LayoutModelEdge {
    let spec = direction_spec(direction);
    let start = port_point_on_box(source, direction, true);
    let end = port_point_on_box(target, direction, false);
    let ports = (spec.exit_port, spec.entry_port);
    if routing != Some(EdgeRouting::Stepped) {
        return model_edge(vec![start, end], ports);
    }
    if !start.h {
        let mid_y = (start.y + end.y) / 2.0;
        return model_edge(
            vec![
                start,
                RoutePoint {
                    x: start.x,
                    y: mid_y,
                    h: false,
                },
                RoutePoint {
                    x: end.x,
                    y: mid_y,
                    h: true,
                },
                end,
            ],
            ports,
        );
    }
    let mid_x = (start.x + end.x) / 2.0;
    model_edge(
        vec![
            start,
            RoutePoint {
                x: mid_x,
                y: start.y,
                h: true,
            },
            RoutePoint {
                x: mid_x,
                y: end.y,
                h: false,
            },
            end,
        ],
        ports,
    )
}

fn exit_point(b: Rect, dx: f64, dy: f64) -> (RoutePoint, Side) {
    let hw = (b.x1 - b.x0) / 2.0;
    let hh = (b.y1 - b.y0) / 2.0;
    let cx = b.x0 + hw;
    let cy = b.y0 + hh;
    let tx = if dx == 0.0 {
        f64::INFINITY
    } else {
        hw / dx.abs()
    };
    let ty = if dy == 0.0 {
        f64::INFINITY
    } else {
        hh / dy.abs()
    };
    let t = box_exit(hw, hh, dx, dy);
    let horizontal = tx <= ty;
    let side = if horizontal {
        if dx >= 0.0 {
            Side::Right
        } else {
            Side::Left
        }
    } else if dy >= 0.0 {
        Side::Bottom
    } else {
        Side::Top
    };
    (
        RoutePoint {
            x: cx + dx * t,
            y: cy + dy * t,
            h: horizontal,
        },
        side,
    )
}

/// `routeNonTreeEdge`: border to border, or a loop on the right when both ends are one box
/// (`same`).
pub(crate) fn route_non_tree_edge(
    source: Rect,
    target: Rect,
    same: bool,
    loop_reach: f64,
) -> LayoutModelEdge {
    if same {
        let q = (source.y1 - source.y0) / 4.0;
        let cy = (source.y0 + source.y1) / 2.0;
        let x = source.x1;
        let out = source.x1 + loop_reach;
        return model_edge(
            vec![
                RoutePoint {
                    x,
                    y: cy - q,
                    h: true,
                },
                RoutePoint {
                    x: out,
                    y: cy - q,
                    h: true,
                },
                RoutePoint {
                    x: out,
                    y: cy + q,
                    h: false,
                },
                RoutePoint {
                    x,
                    y: cy + q,
                    h: true,
                },
            ],
            (Side::Right, Side::Right),
        );
    }
    let mut dx = (target.x0 + target.x1 - source.x0 - source.x1) / 2.0;
    let dy = (target.y0 + target.y1 - source.y0 - source.y1) / 2.0;
    if dx == 0.0 && dy == 0.0 {
        dx = 1.0;
    }
    let (a, a_side) = exit_point(source, dx, dy);
    let (b, b_side) = exit_point(target, -dx, -dy);
    model_edge(vec![a, RoutePoint { h: a.h, ..b }], (a_side, b_side))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Label,
    Start,
    End,
}

fn label_rect_at(c: Point, size: Size) -> Rect {
    Rect {
        x0: c.x - size.width / 2.0,
        y0: c.y - size.height / 2.0,
        x1: c.x + size.width / 2.0,
        y1: c.y + size.height / 2.0,
    }
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 - CLEAR_SLACK
        && b.x0 < a.x1 - CLEAR_SLACK
        && a.y0 < b.y1 - CLEAR_SLACK
        && b.y0 < a.y1 - CLEAR_SLACK
}

fn outward_vector(side: Side) -> (f64, f64) {
    match side {
        Side::Left => (-1.0, 0.0),
        Side::Right => (1.0, 0.0),
        Side::Top => (0.0, -1.0),
        Side::Bottom => (0.0, 1.0),
    }
}

fn marker_envelope(
    anchor: RoutePoint,
    next: RoutePoint,
    side: Side,
    marker: EndMarker,
    follow: bool,
) -> Rect {
    let seg_len = if follow {
        hypot(next.x - anchor.x, next.y - anchor.y)
    } else {
        0.0
    };
    let (ux, uy) = if seg_len > 0.0 {
        ((next.x - anchor.x) / seg_len, (next.y - anchor.y) / seg_len)
    } else {
        outward_vector(side)
    };
    let tip_x = anchor.x + ux * marker.length;
    let tip_y = anchor.y + uy * marker.length;
    let half_w = marker.width / 2.0;
    let spread_x = uy.abs() * half_w;
    let spread_y = ux.abs() * half_w;
    Rect {
        x0: js_min(anchor.x, tip_x) - spread_x,
        y0: js_min(anchor.y, tip_y) - spread_y,
        x1: js_max(anchor.x, tip_x) + spread_x,
        y1: js_max(anchor.y, tip_y) + spread_y,
    }
}

fn collect_marker_rects(graph: &LayoutGraph, routed: &[RoutedEdge]) -> Vec<Rect> {
    let mut rects = Vec::new();
    for (edge, r) in graph.edges.iter().zip(routed) {
        let pts = &r.route.points;
        let n = pts.len();
        if n < 2 {
            continue;
        }
        let follow = graph.routing == Some(EdgeRouting::Straight)
            || (r.tree_dir.is_none() && !r.is_self_loop);
        if let Some(m) = edge.start_marker {
            rects.push(marker_envelope(pts[0], pts[1], r.route.ports.0, m, follow));
        }
        if let Some(m) = edge.end_marker {
            rects.push(marker_envelope(
                pts[n - 1],
                pts[n - 2],
                r.route.ports.1,
                m,
                follow,
            ));
        }
    }
    rects
}

/// `LabelPlacementContext`, without the route (passed beside it).
struct Placing<'a> {
    stepped: bool,
    head_room: f64,
    node_rects: &'a [Rect],
    marker_rects: &'a [Rect],
    placed: Vec<Rect>,
}

impl Placing<'_> {
    fn is_clear(&self, rect: Rect, is_end: bool) -> bool {
        if self.node_rects.iter().any(|b| rects_overlap(rect, *b)) {
            return false;
        }
        if self.placed.iter().any(|b| rects_overlap(rect, *b)) {
            return false;
        }
        !(is_end && self.marker_rects.iter().any(|b| rects_overlap(rect, *b)))
    }

    /// `isClearOf`.
    fn is_clear_of(&self, at: Point, s: &Search) -> bool {
        let rect = label_rect_at(at, s.size);
        self.is_clear(rect, s.is_end)
            && !s.own.is_some_and(|(a, b)| segment_crosses_rect(a, b, rect))
    }
}

/// `segmentCrossesRect` (Liang–Barsky).
fn segment_crosses_rect(a: Point, b: Point, rect: Rect) -> bool {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let mut t0: f64 = 0.0;
    let mut t1: f64 = 1.0;
    for (p, q) in [
        (-dx, a.x - rect.x0),
        (dx, rect.x1 - a.x),
        (-dy, a.y - rect.y0),
        (dy, rect.y1 - a.y),
    ] {
        if p.abs() < OWN_EPS {
            if q <= OWN_EPS {
                return false;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            t0 = js_max(t0, t);
        } else {
            t1 = js_min(t1, t);
        }
    }
    t1 - t0 > OWN_EPS
}

/// `LabelSearch`.
struct Search {
    size: Size,
    is_end: bool,
    own: Option<(Point, Point)>,
}

fn pt(p: RoutePoint) -> Point {
    Point { x: p.x, y: p.y }
}

fn beside_segment_point(anchor: Point, ux: f64, uy: f64, size: Size, side_sign: f64) -> Point {
    let nx = -uy * side_sign;
    let ny = ux * side_sign;
    let half_perp = (nx.abs() * size.width + ny.abs() * size.height) / 2.0;
    let off = half_perp + LABEL_GAP;
    Point {
        x: anchor.x + nx * off,
        y: anchor.y + ny * off,
    }
}

fn tree_end_label_candidates(
    edge: &LayoutEdge,
    route: &LayoutModelEdge,
    p: &Placing<'_>,
    dir: Dir,
    is_start: bool,
    size: Size,
) -> Vec<Point> {
    let first = route.points[0];
    let last = route.points[route.points.len() - 1];
    let spec = direction_spec(dir);
    let (fx, fy) = (spec.fx, spec.fy);
    let gap = (last.x - first.x) * fx + (last.y - first.y) * fy;
    let depth = if spec.horizontal {
        size.width
    } else {
        size.height
    };
    let (start, end) = end_reserves(edge, p.head_room);
    let offset = if is_start {
        start + LABEL_GAP + depth / 2.0
    } else {
        gap - (end + LABEL_GAP + depth / 2.0)
    };

    if p.stepped {
        let base = if is_start {
            Point {
                x: first.x + fx * offset,
                y: first.y + fy * offset,
            }
        } else {
            Point {
                x: last.x - fx * (gap - offset),
                y: last.y - fy * (gap - offset),
            }
        };
        let cross = (last.x - first.x) * -fy + (last.y - first.y) * fx;
        // `preferredSteppedSide`.
        let preferred = if is_start {
            if cross > 1e-6 {
                -1.0
            } else {
                1.0
            }
        } else if cross < -1e-6 {
            -1.0
        } else {
            1.0
        };
        return vec![
            beside_segment_point(base, fx, fy, size, preferred),
            beside_segment_point(base, fx, fy, size, -preferred),
        ];
    }

    let dx = last.x - first.x;
    let dy = last.y - first.y;
    let len = hypot(dx, dy);
    let ux = if len > 0.0 { dx / len } else { fx };
    let uy = if len > 0.0 { dy / len } else { fy };
    let fraction = if gap > 0.0 { offset / gap } else { 0.5 };
    let base = Point {
        x: first.x + dx * fraction,
        y: first.y + dy * fraction,
    };
    // `preferredChordSide`: the side leaning away from the end's box along the flow.
    let dot_plus = -uy * fx + ux * fy;
    let preferred = if is_start {
        if dot_plus >= 0.0 {
            1.0
        } else {
            -1.0
        }
    } else if dot_plus <= 0.0 {
        1.0
    } else {
        -1.0
    };
    vec![
        beside_segment_point(base, ux, uy, size, preferred),
        beside_segment_point(base, ux, uy, size, -preferred),
    ]
}

fn tree_label_candidates(
    edge: &LayoutEdge,
    route: &LayoutModelEdge,
    p: &Placing<'_>,
    dir: Dir,
    slot: Slot,
    size: Size,
) -> Vec<Point> {
    if slot != Slot::Label {
        return tree_end_label_candidates(edge, route, p, dir, slot == Slot::Start, size);
    }
    let first = route.points[0];
    let last = route.points[route.points.len() - 1];
    let spec = direction_spec(dir);
    let half_gap = ((last.x - first.x) * spec.fx + (last.y - first.y) * spec.fy) / 2.0;
    let on_child_column = Point {
        x: last.x - spec.fx * half_gap,
        y: last.y - spec.fy * half_gap,
    };
    let on_chord = Point {
        x: (first.x + last.x) / 2.0,
        y: (first.y + last.y) / 2.0,
    };
    if p.stepped {
        vec![on_child_column, on_chord]
    } else {
        vec![on_chord, on_child_column]
    }
}

fn self_loop_candidates(
    edge: &LayoutEdge,
    route: &LayoutModelEdge,
    slot: Slot,
    size: Size,
) -> Vec<Point> {
    let outer = route.points[1];
    let outer_end = route.points[2];
    let cy = (outer.y + outer_end.y) / 2.0;
    let x = outer.x + size.width / 2.0 + LABEL_GAP;
    if slot == Slot::Label {
        return vec![Point { x, y: cy }];
    }
    let mid_half = edge.label.map_or(LABEL_GAP, |l| l.height / 2.0 + LABEL_GAP);
    let dy = mid_half + size.height / 2.0;
    vec![Point {
        x,
        y: if slot == Slot::Start {
            cy - dy
        } else {
            cy + dy
        },
    }]
}

fn straight_edge_candidates(
    edge: &LayoutEdge,
    route: &LayoutModelEdge,
    slot: Slot,
    size: Size,
    head_room: f64,
) -> Vec<Point> {
    let first = route.points[0];
    let last = route.points[route.points.len() - 1];
    if slot == Slot::Label {
        return vec![Point {
            x: (first.x + last.x) / 2.0,
            y: (first.y + last.y) / 2.0,
        }];
    }
    let dx = last.x - first.x;
    let dy = last.y - first.y;
    let len = hypot(dx, dy);
    let ux = if len > 0.0 { dx / len } else { 1.0 };
    let uy = if len > 0.0 { dy / len } else { 0.0 };
    let half_along = (ux.abs() * size.width + uy.abs() * size.height) / 2.0;
    let (start, end) = end_reserves(edge, head_room);
    let is_start = slot == Slot::Start;
    let reserve = if is_start { start } else { end };
    let raw_along = reserve + LABEL_GAP + half_along;
    // Past the marker where the label fits on the segment; else no further than the middle.
    let fits = reserve > 0.0 && raw_along + half_along <= len;
    let along = if fits {
        raw_along
    } else {
        js_min(len / 2.0, raw_along)
    };
    let base = if is_start {
        Point {
            x: first.x + ux * along,
            y: first.y + uy * along,
        }
    } else {
        Point {
            x: last.x - ux * along,
            y: last.y - uy * along,
        }
    };
    vec![
        beside_segment_point(base, ux, uy, size, 1.0),
        beside_segment_point(base, ux, uy, size, -1.0),
    ]
}

fn union_rects<'a>(lists: impl IntoIterator<Item = &'a [Rect]>) -> Option<Rect> {
    let mut u = Rect {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };
    for list in lists {
        for r in list {
            u.x0 = js_min(u.x0, r.x0);
            u.y0 = js_min(u.y0, r.y0);
            u.x1 = js_max(u.x1, r.x1);
            u.y1 = js_max(u.y1, r.y1);
        }
    }
    (u.x0 <= u.x1).then_some(u)
}

fn clear_beyond_blockers(anchor: Point, nx: f64, ny: f64, p: &Placing<'_>, s: &Search) -> Point {
    let bounds = if s.is_end {
        union_rects([p.node_rects, &p.placed[..], p.marker_rects])
    } else {
        union_rects([p.node_rects, &p.placed[..]])
    };
    let Some(b) = bounds else { return anchor };
    let hw = s.size.width / 2.0;
    let hh = s.size.height / 2.0;
    let mut candidates = vec![
        Point {
            x: b.x1 + hw + LABEL_GAP,
            y: anchor.y,
        },
        Point {
            x: b.x0 - hw - LABEL_GAP,
            y: anchor.y,
        },
        Point {
            x: anchor.x,
            y: b.y1 + hh + LABEL_GAP,
        },
        Point {
            x: anchor.x,
            y: b.y0 - hh - LABEL_GAP,
        },
    ];
    let corners = [(b.x0, b.y0), (b.x1, b.y0), (b.x0, b.y1), (b.x1, b.y1)];
    let half_proj = nx.abs() * hw + ny.abs() * hh;
    for sign in [1.0, -1.0] {
        let vx = nx * sign;
        let vy = ny * sign;
        let mut max_proj = 0.0;
        for (cx, cy) in corners {
            let proj = (cx - anchor.x) * vx + (cy - anchor.y) * vy;
            if proj > max_proj {
                max_proj = proj;
            }
        }
        let dist = max_proj + half_proj + LABEL_GAP;
        candidates.push(Point {
            x: anchor.x + vx * dist,
            y: anchor.y + vy * dist,
        });
    }
    let dist = |c: &Point| hypot(c.x - anchor.x, c.y - anchor.y);
    candidates.sort_by(|a, b| {
        let d = dist(a) - dist(b);
        if d < 0.0 {
            std::cmp::Ordering::Less
        } else if d > 0.0 {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    candidates
        .iter()
        .copied()
        .find(|c| p.is_clear_of(*c, s))
        .unwrap_or(candidates[0])
}

fn search_outward(anchor: Point, nx: f64, ny: f64, p: &Placing<'_>, s: &Search) -> Point {
    let step = js_max(js_min(s.size.width, s.size.height), 8.0) + LABEL_GAP;
    for ring in 1..=200 {
        let dist = f64::from(ring) * step;
        for sign in [1.0, -1.0] {
            let candidate = Point {
                x: anchor.x + nx * dist * sign,
                y: anchor.y + ny * dist * sign,
            };
            if p.is_clear_of(candidate, s) {
                return candidate;
            }
        }
    }
    clear_beyond_blockers(anchor, nx, ny, p, s)
}

fn normal_for_slot(route: &LayoutModelEdge, slot: Slot, is_self_loop: bool) -> (f64, f64) {
    if is_self_loop {
        return (1.0, 0.0);
    }
    let pts = &route.points;
    let n = pts.len();
    let mut a = pts[0];
    let mut b = pts[n - 1];
    if n >= 2 && slot == Slot::Start {
        b = pts[1];
    } else if n >= 2 && slot == Slot::End {
        a = pts[n - 2];
    }
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = hypot(dx, dy);
    if len == 0.0 {
        return (1.0, 0.0);
    }
    (-dy / len, dx / len)
}

/// `attachAllEdgeLabels`: places every edge's `label`, `startLabel` and `endLabel` clear of
/// nodes, markers and the labels placed before.
pub(crate) fn attach_all_edge_labels(
    graph: &LayoutGraph,
    routed: Vec<RoutedEdge>,
    node_rects: &[Rect],
) -> Vec<LayoutModelEdge> {
    let marker_rects = collect_marker_rects(graph, &routed);
    let mut p = Placing {
        stepped: graph.routing == Some(EdgeRouting::Stepped),
        head_room: graph.head_room.unwrap_or(0.0),
        node_rects,
        marker_rects: &marker_rects,
        placed: Vec::new(),
    };
    let mut out = Vec::with_capacity(routed.len());
    for (edge, r) in graph.edges.iter().zip(routed) {
        let mut route = r.route;
        for (slot, size) in [
            (Slot::Label, edge.label),
            (Slot::Start, edge.start_label),
            (Slot::End, edge.end_label),
        ] {
            let Some(size) = size else { continue };
            if route.points.is_empty() {
                continue;
            }
            let candidates = if let Some(dir) = r.tree_dir {
                tree_label_candidates(edge, &route, &p, dir, slot, size)
            } else if r.is_self_loop {
                self_loop_candidates(edge, &route, slot, size)
            } else {
                straight_edge_candidates(edge, &route, slot, size, p.head_room)
            };
            // `placeSingleLabel`.
            let is_end = slot != Slot::Label;
            let at = match candidates
                .iter()
                .copied()
                .find(|c| p.is_clear(label_rect_at(*c, size), is_end))
            {
                Some(c) => c,
                None => {
                    let (nx, ny) = normal_for_slot(&route, slot, r.is_self_loop);
                    let pts = &route.points;
                    // `ownSegment`: none for the middle label or a self-loop.
                    let own = if slot == Slot::Label || r.is_self_loop || pts.len() < 2 {
                        None
                    } else if slot == Slot::Start {
                        Some((pt(pts[0]), pt(pts[1])))
                    } else {
                        Some((pt(pts[pts.len() - 2]), pt(pts[pts.len() - 1])))
                    };
                    let s = Search { size, is_end, own };
                    search_outward(candidates[0], nx, ny, &p, &s)
                }
            };
            p.placed.push(label_rect_at(at, size));
            match slot {
                Slot::Label => route.label = Some(at),
                Slot::Start => route.start_label = Some(at),
                Slot::End => route.end_label = Some(at),
            }
        }
        out.push(route);
    }
    out
}
