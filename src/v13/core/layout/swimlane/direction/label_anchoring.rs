//! `direction/labelAnchoring.ts`: each edge label moved onto a clear stretch of its route.

use crate::grid::hash::HashMap;

use super::super::config::CORNER_RADIUS;
use super::super::lanes::LaneModel;
use super::super::{hypot, jmax, jmin, js_sort, ord, sign, Edge, Node, Pt, Rect};
use super::geometry::{
    dedupe, inflate, rect_contains, rect_from_center, rect_of_node, rects_overlap,
    segment_overlaps_rect,
};

const EPS: f64 = 1e-3;
const MARKER_CLEARANCE_LENGTH: f64 = 10.0;
const MARKER_CLEARANCE_HALF_WIDTH: f64 = 7.0;
const LABEL_PLACEMENT_BUFFER: f64 = 3.0;
const LABEL_LANE_MARGIN: f64 = 1.0;
const LABEL_ENDPOINT_CLEARANCE: f64 = 12.0;
const ALONG_SEGMENT_TS: [f64; 9] = [0.5, 0.25, 0.75, 0.05, 0.95, 0.15, 0.85, 0.1, 0.9];

/// The nodes by id (`nodeByIdMap`): each id's last node, iterated in first-seen order.
pub(crate) struct NodeMap {
    pub by_id: HashMap<String, usize>,
    pub order: Vec<usize>,
}

impl NodeMap {
    pub fn new(nodes: &[Node]) -> NodeMap {
        let order = super::super::map_order(nodes);
        let mut by_id = HashMap::with_capacity_and_hasher(order.len(), Default::default());
        for &i in &order {
            by_id.insert(nodes[i].id.clone(), i);
        }
        NodeMap { by_id, order }
    }

    pub fn get<'a>(&self, nodes: &'a [Node], id: &str) -> Option<&'a Node> {
        self.by_id.get(id).map(|&i| &nodes[i])
    }

    /// `[...nodeByIdMap.values()]`.
    pub fn values(&self, nodes: &[Node]) -> Vec<Node> {
        self.order.iter().map(|&i| nodes[i].clone()).collect()
    }
}

fn marker_clearance_rect(pts: &[Pt], at_start: bool) -> Option<Rect> {
    if pts.len() < 2 {
        return None;
    }
    let (tip, inner) = if at_start {
        (pts[0], pts[1])
    } else {
        (pts[pts.len() - 1], pts[pts.len() - 2])
    };
    let (dx, dy) = (inner.x - tip.x, inner.y - tip.y);
    if dx.abs() + dy.abs() < EPS {
        return None;
    }
    if dy.abs() <= EPS {
        let x2 = tip.x + sign(dx) * MARKER_CLEARANCE_LENGTH;
        return Some(Rect {
            left: jmin(tip.x, x2),
            right: jmax(tip.x, x2),
            top: tip.y - MARKER_CLEARANCE_HALF_WIDTH,
            bottom: tip.y + MARKER_CLEARANCE_HALF_WIDTH,
        });
    }
    if dx.abs() <= EPS {
        let y2 = tip.y + sign(dy) * MARKER_CLEARANCE_LENGTH;
        return Some(Rect {
            left: tip.x - MARKER_CLEARANCE_HALF_WIDTH,
            right: tip.x + MARKER_CLEARANCE_HALF_WIDTH,
            top: jmin(tip.y, y2),
            bottom: jmax(tip.y, y2),
        });
    }
    Some(Rect {
        left: jmin(tip.x, inner.x),
        right: jmax(tip.x, inner.x),
        top: jmin(tip.y, inner.y),
        bottom: jmax(tip.y, inner.y),
    })
}

fn straight_join(a: Pt, b: Pt, c: Pt) -> bool {
    let (fx, fy) = (b.x - a.x, b.y - a.y);
    let (sx, sy) = (c.x - b.x, c.y - b.y);
    let chord = hypot(c.x - a.x, c.y - a.y);
    fx * sx + fy * sy > 0.0 && (fx * sy - fy * sx).abs() < EPS * chord
}

/// `withoutStraightJoins`.
pub(crate) fn without_straight_joins(route: &[Pt]) -> Vec<Pt> {
    let p = dedupe(route, EPS);
    (0..p.len())
        .filter(|&i| i == 0 || i + 1 >= p.len() || !straight_join(p[i - 1], p[i], p[i + 1]))
        .map(|i| p[i])
        .collect()
}

fn normalize(r: Rect) -> Rect {
    Rect {
        left: jmin(r.left, r.right),
        right: jmax(r.left, r.right),
        top: jmin(r.top, r.bottom),
        bottom: jmax(r.top, r.bottom),
    }
}

fn overlaps_own_marker(rect: &Rect, pts: &[Pt]) -> bool {
    let v = dedupe(pts, EPS);
    [
        marker_clearance_rect(&v, true),
        marker_clearance_rect(&v, false),
    ]
    .iter()
    .any(|m| m.is_some_and(|m| rects_overlap(rect, &normalize(m))))
}

#[derive(Clone, Copy)]
struct VSeg {
    idx: usize,
    length: f64,
    horizontal: bool,
    mid: Pt,
}

#[derive(Clone, Copy)]
struct Anchor {
    x: f64,
    y: f64,
}

/// `anchorLabelsToPolyline`.
pub(crate) fn anchor_labels_to_polyline(edges: &[Edge], nodes: &mut [Node], map: &NodeMap) {
    let mut all_segments: Vec<(&str, Pt, Pt)> = Vec::new();
    for other in edges {
        if other.is_layout_only {
            continue;
        }
        let p = other.pts();
        if p.len() < 2 {
            continue;
        }
        for i in 0..p.len() - 1 {
            all_segments.push((other.id.as_str(), p[i], p[i + 1]));
        }
    }
    let mut foreign: Vec<(String, Rect)> = Vec::new();
    let mut lanes: Vec<(String, Rect)> = Vec::new();
    let values = map.values(nodes);
    let model = LaneModel::new(&values);
    for n in &values {
        if model.is_lane(&n.id) {
            if let Some(r) = rect_of_node(n) {
                lanes.push((n.id.clone(), r));
            }
            continue;
        }
        if n.is_group || n.is_edge_label {
            continue;
        }
        if let Some(r) = rect_of_node(n) {
            foreign.push((n.id.clone(), r));
        }
    }
    let bend_clearance = CORNER_RADIUS * std::f64::consts::SQRT_2;
    let overlaps_node = |label_id: &str, rect: &Rect| {
        let b = inflate(rect, LABEL_PLACEMENT_BUFFER);
        foreign
            .iter()
            .any(|(id, r)| id != label_id && rects_overlap(&b, r))
    };
    let overlaps_edge = |edge_id: &str, rect: &Rect| {
        let b = inflate(rect, LABEL_PLACEMENT_BUFFER);
        all_segments
            .iter()
            .any(|(id, p1, p2)| *id != edge_id && segment_overlaps_rect(*p1, *p2, &b, 0.0))
    };
    let mut placed: Vec<(String, Rect)> = Vec::new();
    let containing_lane = |rect: &Rect| {
        lanes
            .iter()
            .find(|(_, r)| rect_contains(r, rect))
            .map(|(id, _)| id.clone())
    };
    for edge in edges {
        if edge.is_layout_only {
            continue;
        }
        let Some(label_id) = edge.label_node_id.as_deref().filter(|l| !l.is_empty()) else {
            continue;
        };
        let Some(&li) = map.by_id.get(label_id) else {
            continue;
        };
        let Some(raw) = edge.points.as_deref() else {
            continue;
        };
        let pts = without_straight_joins(raw);
        if pts.len() < 2 {
            continue;
        }
        let lw = nodes[li].width.unwrap_or(0.0);
        let lh = nodes[li].height.unwrap_or(0.0);
        if lw <= 0.0 || lh <= 0.0 {
            // NaN sizes pass this test in TS.
            if !(lw.is_nan() || lh.is_nan()) {
                continue;
            }
        }
        let mut segs: Vec<VSeg> = Vec::new();
        for i in 0..pts.len() - 1 {
            let (a, b) = (pts[i], pts[i + 1]);
            let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
            if dx < EPS && dy < EPS {
                continue;
            }
            if dx >= EPS && dy >= EPS {
                continue;
            }
            segs.push(VSeg {
                idx: i,
                length: dx + dy,
                horizontal: dx >= EPS,
                mid: Pt {
                    x: (a.x + b.x) / 2.0,
                    y: (a.y + b.y) / 2.0,
                },
            });
        }
        if segs.is_empty() {
            continue;
        }
        let middle: Vec<VSeg> = if segs.len() >= 3 {
            segs[1..segs.len() - 1].to_vec()
        } else {
            segs.clone()
        };
        let pool_base = if middle.is_empty() {
            segs.clone()
        } else {
            middle
        };
        let long_horizontal = lw >= lh;
        let rank = |pool: &[VSeg]| -> Vec<VSeg> {
            let mut v = pool.to_vec();
            js_sort(&mut v, |a, b| {
                let (al, bl) = (
                    a.horizontal == long_horizontal,
                    b.horizontal == long_horizontal,
                );
                if al != bl {
                    return if al {
                        std::cmp::Ordering::Less
                    } else {
                        std::cmp::Ordering::Greater
                    };
                }
                let fits = |s: &VSeg| s.length >= (if s.horizontal { lw } else { lh }) + 2.0;
                let (af, bf) = (fits(a), fits(b));
                if af != bf {
                    return if af {
                        std::cmp::Ordering::Less
                    } else {
                        std::cmp::Ordering::Greater
                    };
                }
                ord(b.length - a.length)
            });
            v
        };
        let first_idx = segs[0].idx;
        let last_idx = segs[segs.len() - 1].idx;
        let anchor_at = |s: &VSeg, t: f64| {
            let (a, b) = (pts[s.idx], pts[s.idx + 1]);
            Anchor {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
            }
        };
        let clamp = |v: f64, lo: f64, hi: f64| jmin(hi, jmax(lo, v));
        let inside_inclusive = |p: Anchor, r: &Rect| {
            p.x >= r.left - EPS
                && p.x <= r.right + EPS
                && p.y >= r.top - EPS
                && p.y <= r.bottom + EPS
        };
        let placement = |anchor: Anchor| -> Option<(String, Anchor, Rect)> {
            let centered = rect_from_center(anchor.x, anchor.y, lw, lh);
            if let Some(l) = containing_lane(&centered) {
                return Some((l, anchor, centered));
            }
            let (lid, lr) = lanes.iter().find(|(_, r)| inside_inclusive(anchor, r))?;
            let min_x = lr.left + lw / 2.0 + LABEL_LANE_MARGIN;
            let max_x = lr.right - lw / 2.0 - LABEL_LANE_MARGIN;
            let min_y = lr.top + lh / 2.0 + LABEL_LANE_MARGIN;
            let max_y = lr.bottom - lh / 2.0 - LABEL_LANE_MARGIN;
            if min_x > max_x || min_y > max_y {
                return None;
            }
            let c = Anchor {
                x: clamp(anchor.x, min_x, max_x),
                y: clamp(anchor.y, min_y, max_y),
            };
            let cr = rect_from_center(c.x, c.y, lw, lh);
            inside_inclusive(anchor, &cr).then(|| (lid.clone(), c, cr))
        };
        let along = |s: &VSeg, a: Anchor, e: Pt| {
            if s.horizontal {
                (a.x - e.x).abs()
            } else {
                (a.y - e.y).abs()
            }
        };
        let half = |s: &VSeg| if s.horizontal { lw / 2.0 } else { lh / 2.0 };
        let clears_bends = |s: &VSeg, a: Anchor| {
            let bends = [
                (s.idx != first_idx).then(|| pts[s.idx]),
                (s.idx != last_idx).then(|| pts[s.idx + 1]),
            ];
            bends
                .iter()
                .all(|b| b.is_none_or(|b| along(s, a, b) + EPS >= half(s) + bend_clearance))
        };
        let clears_ends = |s: &VSeg, a: Anchor| {
            let need = half(s) + LABEL_ENDPOINT_CLEARANCE;
            if s.idx == first_idx && along(s, a, pts[s.idx]) + EPS < need {
                return false;
            }
            if s.idx == last_idx && along(s, a, pts[s.idx + 1]) + EPS < need {
                return false;
            }
            clears_bends(s, a)
        };
        let clear_range = |s: &VSeg, end_clearance: Option<f64>, fractions: &[f64]| -> Vec<f64> {
            if fractions.is_empty() {
                return Vec::new();
            }
            let end_c = end_clearance.unwrap_or(half(s) + LABEL_ENDPOINT_CLEARANCE);
            let bend_c = half(s) + bend_clearance;
            let low = (if s.idx == first_idx { end_c } else { bend_c }) / s.length;
            let high = 1.0 - (if s.idx == last_idx { end_c } else { bend_c }) / s.length;
            if low > high + EPS {
                return Vec::new();
            }
            if high - low <= EPS {
                return vec![(low + high) / 2.0];
            }
            fractions.iter().map(|f| low + (high - low) * f).collect()
        };
        let overlaps_placed = |placed: &[(String, Rect)], rect: &Rect| {
            placed
                .iter()
                .any(|(id, r)| id != label_id && rects_overlap(rect, r))
        };
        let try_ts =
            |placed: &[(String, Rect)], s: &VSeg, ts: &[f64]| -> Option<(String, Anchor)> {
                for &t in ts {
                    let Some((lane, a, rect)) = placement(anchor_at(s, t)) else {
                        continue;
                    };
                    if !clears_ends(s, a)
                        || overlaps_own_marker(&rect, &pts)
                        || overlaps_placed(placed, &rect)
                    {
                        continue;
                    }
                    if !(overlaps_node(label_id, &rect) || overlaps_edge(&edge.id, &rect)) {
                        return Some((lane, a));
                    }
                }
                None
            };
        let try_pool = |placed: &[(String, Rect)], pool: &[VSeg]| -> Option<(String, Anchor)> {
            for s in rank(pool) {
                let m = try_ts(placed, &s, &ALONG_SEGMENT_TS).or_else(|| {
                    try_ts(
                        placed,
                        &s,
                        &clear_range(&s, None, &[0.5, 0.25, 0.75, 0.1, 0.9]),
                    )
                });
                if m.is_some() {
                    return m;
                }
            }
            None
        };
        let fallback = |placed: &[(String, Rect)],
                        need_ends: bool,
                        allow_edge: bool,
                        off_middle: &[f64]|
         -> Option<(String, Anchor)> {
            for s in rank(&segs) {
                let ts = if off_middle.is_empty() {
                    Vec::new()
                } else {
                    clear_range(&s, Some(0.0), off_middle)
                };
                let anchors = std::iter::once(Anchor {
                    x: s.mid.x,
                    y: s.mid.y,
                })
                .chain(ts.iter().map(|&t| anchor_at(&s, t)));
                for anchor in anchors {
                    let Some((lane, a, rect)) = placement(anchor) else {
                        continue;
                    };
                    let clears = if need_ends {
                        clears_ends(&s, a)
                    } else {
                        clears_bends(&s, a)
                    };
                    if clears
                        && !overlaps_own_marker(&rect, &pts)
                        && !overlaps_placed(placed, &rect)
                        && !overlaps_node(label_id, &rect)
                        && (allow_edge || !overlaps_edge(&edge.id, &rect))
                    {
                        return Some((lane, a));
                    }
                }
            }
            None
        };
        let chosen = try_pool(&placed, &pool_base)
            .or_else(|| {
                (pool_base.len() < segs.len())
                    .then(|| try_pool(&placed, &segs))
                    .flatten()
            })
            .or_else(|| fallback(&placed, true, false, &[]))
            .or_else(|| fallback(&placed, false, false, &[]))
            .or_else(|| fallback(&placed, false, true, &[]))
            .or_else(|| fallback(&placed, false, false, &[0.5, 0.0, 1.0]));
        let label = &mut nodes[li];
        if let Some((lane, a)) = chosen {
            label.x = Some(a.x);
            label.y = Some(a.y);
            label.parent_id = Some(lane);
        }
        if let (Some(x), Some(y)) = (label.x, label.y) {
            let entry = (label_id.to_string(), rect_from_center(x, y, lw, lh));
            match placed.iter().position(|(id, _)| id == label_id) {
                Some(k) => placed[k] = entry,
                None => placed.push(entry),
            }
        }
    }
}
