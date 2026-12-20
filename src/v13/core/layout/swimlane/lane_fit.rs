//! `laneFit.ts`: lanes grown to hold their routes and titles, and room made across them.

use super::helpers::top_lane_horizontal_padding;
use super::lanes::LaneModel;
use super::{jmax, jmin, js_sort, max_of, min_of, ord, Axis, Data, Edge, Node, Pt, Rect};

const MARGIN: f64 = 10.0;

/// `{ lo, hi }`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    pub lo: f64,
    pub hi: f64,
}

/// `spanOf`.
pub(crate) fn span_of(n: &Node, axis: Axis) -> Span {
    let half = n.size(axis).unwrap_or(0.0) / 2.0;
    let c = n.at(axis).unwrap_or(0.0);
    Span {
        lo: c - half,
        hi: c + half,
    }
}

fn set_span(lane: &mut Node, axis: Axis, to: Span) {
    let from = span_of(lane, axis);
    lane.set_at(axis, Some((to.lo + to.hi) / 2.0));
    lane.set_size(axis, Some(to.hi - to.lo));
    let Some(r) = lane.group_title_rect else {
        return;
    };
    let spans = (r.lo(axis) - from.lo).abs() < 0.5 && (r.hi(axis) - from.hi).abs() < 0.5;
    let shift = to.lo - from.lo;
    let mut next = r;
    if spans {
        next.set_lo(axis, to.lo);
        next.set_hi(axis, to.hi);
    } else {
        next.set_lo(axis, r.lo(axis) + shift);
        next.set_hi(axis, r.hi(axis) + shift);
    }
    lane.group_title_rect = Some(next);
}

fn same(a: Pt, b: Pt) -> bool {
    (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6
}

fn route_points(data: &Data, groups: &crate::grid::hash::HashSet<&str>) -> Vec<Pt> {
    let mut out = Vec::new();
    for e in &data.edges {
        let pts = e.pts();
        if e.is_layout_only || pts.len() < 2 {
            continue;
        }
        let (mut from, mut to) = (0, pts.len());
        if groups.contains(e.start.as_str()) {
            while from < to && same(pts[from], pts[0]) {
                from += 1;
            }
        }
        if groups.contains(e.end.as_str()) {
            let last = pts[pts.len() - 1];
            while to > from && same(pts[to - 1], last) {
                to -= 1;
            }
        }
        out.extend_from_slice(&pts[from..to]);
    }
    for n in &data.nodes {
        let (true, Some(x), Some(y)) = (n.is_edge_label, n.x, n.y) else {
            continue;
        };
        let (w, h) = (n.width.unwrap_or(0.0) / 2.0, n.height.unwrap_or(0.0) / 2.0);
        out.push(Pt { x: x - w, y: y - h });
        out.push(Pt { x: x + w, y: y + h });
    }
    out
}

fn move_end(pts: &mut Vec<Pt>, at_start: bool, axis: Axis, at: f64, to: f64) {
    if !at_start {
        pts.reverse();
    }
    let end = pts[0];
    if (end.get(axis) - at).abs() > 0.5 {
        if !at_start {
            pts.reverse();
        }
        return;
    }
    let mut copies = 1;
    while copies < pts.len() && same(pts[copies], end) {
        copies += 1;
    }
    let other = axis.other();
    let along = pts
        .get(copies)
        .is_some_and(|next| (next.get(other) - end.get(other)).abs() < 0.5);
    let moved = end.with(axis, to);
    if along {
        pts.splice(0..copies, [moved]);
    } else {
        pts.insert(0, moved);
    }
    if !at_start {
        pts.reverse();
    }
}

/// `followBorder`: routes ending on `lane`'s border at `at` follow it to `to`.
pub(crate) fn follow_border(edges: &mut [Edge], lane: &str, axis: Axis, at: f64, to: f64) {
    for e in edges.iter_mut() {
        let (start, end) = (e.start == lane, e.end == lane);
        let Some(pts) = e.points.as_mut() else {
            continue;
        };
        if pts.len() < 2 {
            continue;
        }
        if start {
            move_end(pts, true, axis, at, to);
        }
        if end {
            move_end(pts, false, axis, at, to);
        }
    }
}

/// `fitLanesToRoutes`.
pub(crate) fn fit_lanes_to_routes(data: &mut Data) {
    let model = LaneModel::new(&data.nodes);
    let lanes: Vec<usize> = (0..data.nodes.len())
        .filter(|&i| {
            let n = &data.nodes[i];
            model.is_lane(&n.id) && n.width.unwrap_or(0.0) > 0.0 && n.height.unwrap_or(0.0) > 0.0
        })
        .collect();
    if lanes.is_empty() {
        return;
    }
    let groups: crate::grid::hash::HashSet<&str> = data
        .nodes
        .iter()
        .filter(|n| n.is_group)
        .map(|n| n.id.as_str())
        .collect();
    let points = route_points(data, &groups);
    if points.is_empty() {
        return;
    }
    let sideways = data.direction.runs_across();
    let flow = if sideways { Axis::X } else { Axis::Y };
    let cross = flow.other();
    let lo = min_of(lanes.iter().map(|&l| span_of(&data.nodes[l], flow).lo));
    let hi = max_of(lanes.iter().map(|&l| span_of(&data.nodes[l], flow).hi));
    let band = lanes.iter().fold(0.0, |m, &l| {
        let v = match data.nodes[l].group_title_rect {
            None => 0.0,
            Some(r) if sideways => r.right - r.left,
            Some(r) => r.bottom - r.top,
        };
        jmax(m, v)
    });
    let first = min_of(points.iter().map(|p| p.get(flow)));
    let last = max_of(points.iter().map(|p| p.get(flow)));
    let grown = Span {
        lo: jmin(lo, first - MARGIN - band),
        hi: jmax(hi, last + MARGIN),
    };
    if grown.lo < lo || grown.hi > hi {
        for &l in &lanes {
            let old = span_of(&data.nodes[l], flow);
            set_span(&mut data.nodes[l], flow, grown);
            let id = data.nodes[l].id.clone();
            follow_border(&mut data.edges, &id, flow, old.lo, grown.lo);
            follow_border(&mut data.edges, &id, flow, old.hi, grown.hi);
        }
    }
    let mut ordered = lanes.clone();
    js_sort(&mut ordered, |&a, &b| {
        ord(data.nodes[a].at(cross).unwrap_or(0.0) - data.nodes[b].at(cross).unwrap_or(0.0))
    });
    let near = ordered[0];
    let far = ordered[ordered.len() - 1];
    let near_span = span_of(&data.nodes[near], cross);
    let low = min_of(points.iter().map(|p| p.get(cross))) - MARGIN;
    if low < near_span.lo {
        set_span(
            &mut data.nodes[near],
            cross,
            Span {
                lo: low,
                hi: near_span.hi,
            },
        );
        let id = data.nodes[near].id.clone();
        follow_border(&mut data.edges, &id, cross, near_span.lo, low);
    }
    let far_span = span_of(&data.nodes[far], cross);
    let high = max_of(points.iter().map(|p| p.get(cross))) + MARGIN;
    if high > far_span.hi {
        set_span(
            &mut data.nodes[far],
            cross,
            Span {
                lo: far_span.lo,
                hi: high,
            },
        );
        let id = data.nodes[far].id.clone();
        follow_border(&mut data.edges, &id, cross, far_span.hi, high);
    }
}

/// `isPlaced`.
pub(crate) fn is_placed(n: &Node) -> bool {
    n.width.unwrap_or(0.0) > 0.0 && n.height.unwrap_or(0.0) > 0.0
}

/// `shiftBeyond`: everything at or past `at` on `axis` moves on by `by`.
pub(crate) fn shift_beyond(data: &mut Data, axis: Axis, at: f64, by: f64) {
    for n in data.nodes.iter_mut() {
        let Some(v) = n.at(axis) else { continue };
        if v < at || (n.is_group && !is_placed(n)) {
            continue;
        }
        n.set_at(axis, Some(v + by));
        if let Some(r) = n.group_title_rect.as_mut() {
            r.set_lo(axis, r.lo(axis) + by);
            r.set_hi(axis, r.hi(axis) + by);
        }
    }
    for e in data.edges.iter_mut() {
        for p in e.points.iter_mut().flatten() {
            if p.get(axis) >= at {
                p.set(axis, p.get(axis) + by);
            }
        }
    }
}

/// `fitLanesToTitles`: lanes widened across the flow to fit their titles.
pub(crate) fn fit_lanes_to_titles(data: &mut Data) {
    let model = LaneModel::new(&data.nodes);
    let sideways = data.direction.runs_across();
    let cross = if sideways { Axis::Y } else { Axis::X };
    let mut lanes: Vec<usize> = (0..data.nodes.len())
        .filter(|&i| {
            let n = &data.nodes[i];
            model.is_lane(&n.id) && n.title_size.is_some() && is_placed(n)
        })
        .collect();
    js_sort(&mut lanes, |&a, &b| {
        ord(data.nodes[a].at(cross).unwrap_or(0.0) - data.nodes[b].at(cross).unwrap_or(0.0))
    });
    for l in lanes {
        let span = span_of(&data.nodes[l], cross);
        let side = top_lane_horizontal_padding(&data.nodes[l]);
        let title_w = data.nodes[l].title_size.map_or(0.0, |t| t.width);
        let grow = title_w + 2.0 * side - (span.hi - span.lo);
        if grow <= 0.0 {
            continue;
        }
        let (centre, rect) = (data.nodes[l].at(cross), data.nodes[l].group_title_rect);
        shift_beyond(data, cross, span.lo + 0.5, grow / 2.0);
        shift_beyond(data, cross, span.hi + grow / 2.0 - 0.5, grow / 2.0);
        let lane = &mut data.nodes[l];
        lane.set_at(cross, centre);
        if rect.is_some() {
            lane.group_title_rect = rect;
        }
        set_span(
            lane,
            cross,
            Span {
                lo: span.lo,
                hi: span.hi + grow,
            },
        );
    }
}

/// `widenLaneSide`.
pub(crate) fn widen_lane_side(data: &mut Data, lane: usize, axis: Axis, lo_side: bool, grow: f64) {
    if grow <= 0.0 {
        return;
    }
    let span = span_of(&data.nodes[lane], axis);
    let (centre, rect) = (data.nodes[lane].at(axis), data.nodes[lane].group_title_rect);
    shift_beyond(
        data,
        axis,
        if lo_side {
            span.lo + 0.5
        } else {
            span.hi - 0.5
        },
        grow,
    );
    let n = &mut data.nodes[lane];
    n.set_at(axis, centre);
    if rect.is_some() {
        n.group_title_rect = rect;
    }
    set_span(
        n,
        axis,
        Span {
            lo: span.lo,
            hi: span.hi + grow,
        },
    );
}

/// `growGroupToBox`.
pub(crate) fn grow_group_to_box(data: &mut Data, group: usize, b: Rect, margin: f64) {
    if !is_placed(&data.nodes[group]) {
        return;
    }
    let pad_top = jmax(
        margin,
        data.nodes[group].padding_box.map_or(margin, |p| p.top),
    );
    let id = data.nodes[group].id.clone();
    let old_x = span_of(&data.nodes[group], Axis::X);
    let new_x = Span {
        lo: jmin(old_x.lo, b.left - margin),
        hi: jmax(old_x.hi, b.right + margin),
    };
    if new_x.lo < old_x.lo || new_x.hi > old_x.hi {
        set_span(&mut data.nodes[group], Axis::X, new_x);
        if new_x.lo < old_x.lo {
            follow_border(&mut data.edges, &id, Axis::X, old_x.lo, new_x.lo);
        }
        if new_x.hi > old_x.hi {
            follow_border(&mut data.edges, &id, Axis::X, old_x.hi, new_x.hi);
        }
    }
    let old_y = span_of(&data.nodes[group], Axis::Y);
    let new_y = Span {
        lo: jmin(old_y.lo, b.top - pad_top),
        hi: jmax(old_y.hi, b.bottom + margin),
    };
    if new_y.lo < old_y.lo || new_y.hi > old_y.hi {
        set_span(&mut data.nodes[group], Axis::Y, new_y);
        if new_y.lo < old_y.lo {
            follow_border(&mut data.edges, &id, Axis::Y, old_y.lo, new_y.lo);
        }
        if new_y.hi > old_y.hi {
            follow_border(&mut data.edges, &id, Axis::Y, old_y.hi, new_y.hi);
        }
    }
}

pub(crate) const LANE_FIT_MARGIN: f64 = MARGIN;
