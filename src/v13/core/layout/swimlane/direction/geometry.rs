//! `direction/geometry.ts`: points, segments and boxes for the post-processing passes.

use crate::grid::hash::HashMap;

use super::super::{hypot, jmax, jmin, pt, Edge, Node, Pt, RSide, Rect};

/// The passes' default tolerance.
pub(crate) const EPS: f64 = 1e-3;

pub(crate) fn same_point(a: Pt, b: Pt, eps: f64) -> bool {
    (a.x - b.x).abs() < eps && (a.y - b.y).abs() < eps
}

pub(crate) fn same_x(a: Pt, b: Pt, eps: f64) -> bool {
    (a.x - b.x).abs() < eps
}

pub(crate) fn same_y(a: Pt, b: Pt, eps: f64) -> bool {
    (a.y - b.y).abs() < eps
}

pub(crate) fn is_horizontal(a: Pt, b: Pt, eps: f64) -> bool {
    same_y(a, b, eps) && (a.x - b.x).abs() > eps
}

pub(crate) fn is_vertical(a: Pt, b: Pt, eps: f64) -> bool {
    same_x(a, b, eps) && (a.y - b.y).abs() > eps
}

/// `overlapLength`.
pub(crate) fn overlap_length(a1: f64, a2: f64, b1: f64, b2: f64) -> f64 {
    jmax(
        0.0,
        jmin(jmax(a1, a2), jmax(b1, b2)) - jmax(jmin(a1, a2), jmin(b1, b2)),
    )
}

/// An orthogonal segment of a route (`OrthogonalSegment`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seg {
    pub index: usize,
    pub a: Pt,
    pub b: Pt,
    pub horizontal: bool,
    pub vertical: bool,
}

/// `sameAxisSegmentOverlapLength`.
pub(crate) fn same_axis_overlap(a: &Seg, b: &Seg, eps: f64) -> f64 {
    if a.horizontal && b.horizontal && same_y(a.a, b.a, eps) {
        return overlap_length(a.a.x, a.b.x, b.a.x, b.b.x);
    }
    if a.vertical && b.vertical && same_x(a.a, b.a, eps) {
        return overlap_length(a.a.y, a.b.y, b.a.y, b.b.y);
    }
    0.0
}

/// `orthogonalSegmentsForPoints`.
pub(crate) fn segments_of(points: &[Pt], eps: f64) -> Vec<Seg> {
    let mut out = Vec::with_capacity(points.len().saturating_sub(1));
    for i in 0..points.len().saturating_sub(1) {
        let (a, b) = (points[i], points[i + 1]);
        let horizontal = is_horizontal(a, b, eps);
        let vertical = is_vertical(a, b, eps);
        if horizontal || vertical {
            out.push(Seg {
                index: i,
                a,
                b,
                horizontal,
                vertical,
            });
        }
    }
    out
}

/// `segments_of(points, eps).len()`, without building the segments.
pub(crate) fn segment_count(points: &[Pt], eps: f64) -> usize {
    points
        .windows(2)
        .filter(|w| is_horizontal(w[0], w[1], eps) || is_vertical(w[0], w[1], eps))
        .count()
}

/// `countOrthogonalBends`.
pub(crate) fn count_bends(points: &[Pt], eps: f64) -> usize {
    let s = segments_of(points, eps);
    (1..s.len())
        .filter(|&i| s[i - 1].horizontal != s[i].horizontal)
        .count()
}

/// `bendPoints`.
pub(crate) fn bend_points(points: &[Pt]) -> Vec<Pt> {
    let s = segments_of(&dedupe(points, EPS), EPS);
    (1..s.len())
        .filter(|&i| s[i - 1].horizontal != s[i].horizontal)
        .map(|i| s[i].a)
        .collect()
}

/// `distanceToSegment`.
pub(crate) fn distance_to_segment(p: Pt, a: Pt, b: Pt) -> f64 {
    let dx = jmax(jmax(jmin(a.x, b.x) - p.x, 0.0), p.x - jmax(a.x, b.x));
    let dy = jmax(jmax(jmin(a.y, b.y) - p.y, 0.0), p.y - jmax(a.y, b.y));
    hypot(dx, dy)
}

/// `routesTouchAtBend`.
pub(crate) fn routes_touch_at_bend(first: &[Pt], second: &[Pt], tolerance: f64) -> bool {
    let touches = |bends_of: &[Pt], path: &[Pt]| {
        let segs = segments_of(&dedupe(path, EPS), EPS);
        bend_points(bends_of).iter().any(|&bend| {
            segs.iter()
                .any(|s| distance_to_segment(bend, s.a, s.b) < tolerance)
        })
    };
    touches(first, second) || touches(second, first)
}

/// `dedupeConsecutivePoints`.
pub(crate) fn dedupe(points: &[Pt], eps: f64) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::with_capacity(points.len());
    for &p in points {
        if out.last().is_none_or(|&l| !same_point(l, p, eps)) {
            out.push(p);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Three {
    Hvh,
    Vhv,
}

/// `classifyThreeSegmentRoute`.
pub(crate) fn classify_three(points: &[Pt], eps: f64) -> Option<Three> {
    if points.len() != 4 {
        return None;
    }
    let [p0, p1, p2, p3] = [points[0], points[1], points[2], points[3]];
    if is_horizontal(p0, p1, eps) && is_vertical(p1, p2, eps) && is_horizontal(p2, p3, eps) {
        return Some(Three::Hvh);
    }
    if is_vertical(p0, p1, eps) && is_horizontal(p1, p2, eps) && is_vertical(p2, p3, eps) {
        return Some(Three::Vhv);
    }
    None
}

/// `segmentBoundsOverlapRect`.
pub(crate) fn segment_overlaps_rect(a: Pt, b: Pt, r: &Rect, buffer: f64) -> bool {
    jmax(a.x, b.x) > r.left - buffer
        && jmin(a.x, b.x) < r.right + buffer
        && jmax(a.y, b.y) > r.top - buffer
        && jmin(a.y, b.y) < r.bottom + buffer
}

/// `pointInsideRect`.
pub(crate) fn point_inside_rect(p: Pt, r: &Rect, buffer: f64) -> bool {
    p.x > r.left + buffer
        && p.x < r.right - buffer
        && p.y > r.top + buffer
        && p.y < r.bottom - buffer
}

/// `rectContainsRect`.
pub(crate) fn rect_contains(outer: &Rect, inner: &Rect) -> bool {
    outer.left <= inner.left
        && outer.right >= inner.right
        && outer.top <= inner.top
        && outer.bottom >= inner.bottom
}

/// `rectsOverlap`.
pub(crate) fn rects_overlap(a: &Rect, b: &Rect) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

/// `inflateRect`.
pub(crate) fn inflate(r: &Rect, m: f64) -> Rect {
    Rect {
        left: r.left - m,
        right: r.right + m,
        top: r.top - m,
        bottom: r.bottom + m,
    }
}

/// `rectFromCenterSize`.
pub(crate) fn rect_from_center(cx: f64, cy: f64, w: f64, h: f64) -> Rect {
    Rect {
        left: cx - w / 2.0,
        right: cx + w / 2.0,
        top: cy - h / 2.0,
        bottom: cy + h / 2.0,
    }
}

/// A measured node: centre and box (`NodeBoundsInfo`).
#[derive(Clone, Debug)]
pub(crate) struct NodeInfo {
    pub id: String,
    pub cx: f64,
    pub cy: f64,
    pub rect: Rect,
}

fn measured(node: &Node) -> Option<(f64, f64, Rect)> {
    let cx = node.x.unwrap_or(0.0);
    let cy = node.y.unwrap_or(0.0);
    let w = node.width.unwrap_or(0.0);
    let h = node.height.unwrap_or(0.0);
    (w > 0.0 && h > 0.0).then(|| (cx, cy, rect_from_center(cx, cy, w, h)))
}

/// `nodeBoundsInfoFor`.
pub(crate) fn node_info(node: &Node) -> Option<NodeInfo> {
    if node.is_group {
        return None;
    }
    measured(node).map(|(cx, cy, rect)| NodeInfo {
        id: node.id.clone(),
        cx,
        cy,
        rect,
    })
}

/// `rectOfNodeBounds`.
pub(crate) fn rect_of_node(node: &Node) -> Option<Rect> {
    measured(node).map(|m| m.2)
}

/// `portForRectSide`.
pub(crate) fn port_for_rect_side(n: &NodeInfo, side: RSide) -> Pt {
    match side {
        RSide::Top => pt(n.cx, n.rect.top),
        RSide::Bottom => pt(n.cx, n.rect.bottom),
        RSide::Left => pt(n.rect.left, n.cy),
        RSide::Right => pt(n.rect.right, n.cy),
    }
}

/// `buildOrthogonalPortPath`.
pub(crate) fn orthogonal_port_path(
    src: Pt,
    src_side: RSide,
    dst: Pt,
    dst_side: RSide,
    anchor: f64,
    eps: f64,
) -> Option<Vec<Pt>> {
    let src_h = src_side.horizontal();
    let dst_h = dst_side.horizontal();
    if src_h && dst_h {
        let opposing = (src_side == RSide::Right && dst_side == RSide::Left && src.x < dst.x)
            || (src_side == RSide::Left && dst_side == RSide::Right && src.x > dst.x);
        if opposing {
            if same_y(src, dst, eps) {
                return Some(vec![src, dst]);
            }
            let mid = (src.x + dst.x) / 2.0;
            return Some(vec![src, pt(mid, src.y), pt(mid, dst.y), dst]);
        }
        if src_side == dst_side {
            if same_y(src, dst, eps) {
                return None;
            }
            let x = if src_side == RSide::Left {
                jmin(src.x, dst.x) - anchor
            } else {
                jmax(src.x, dst.x) + anchor
            };
            return Some(vec![src, pt(x, src.y), pt(x, dst.y), dst]);
        }
        return None;
    }
    if !src_h && !dst_h {
        if src_side == dst_side {
            if same_x(src, dst, eps) {
                return None;
            }
            let y = if src_side == RSide::Top {
                jmin(src.y, dst.y) - anchor
            } else {
                jmax(src.y, dst.y) + anchor
            };
            return Some(vec![src, pt(src.x, y), pt(dst.x, y), dst]);
        }
        let same_dir = (src_side == RSide::Bottom && dst_side == RSide::Top && src.y < dst.y)
            || (src_side == RSide::Top && dst_side == RSide::Bottom && src.y > dst.y);
        if !same_dir {
            return None;
        }
        if same_x(src, dst, eps) {
            return Some(vec![src, dst]);
        }
        let mid = (src.y + dst.y) / 2.0;
        return Some(vec![src, pt(src.x, mid), pt(dst.x, mid), dst]);
    }
    if src_h && !dst_h {
        let s = (src_side == RSide::Right && dst.x > src.x)
            || (src_side == RSide::Left && dst.x < src.x);
        let d = (dst_side == RSide::Top && src.y < dst.y)
            || (dst_side == RSide::Bottom && src.y > dst.y);
        return (s && d).then(|| vec![src, pt(dst.x, src.y), dst]);
    }
    let s =
        (src_side == RSide::Bottom && dst.y > src.y) || (src_side == RSide::Top && dst.y < src.y);
    let d =
        (dst_side == RSide::Left && src.x < dst.x) || (dst_side == RSide::Right && src.x > dst.x);
    (s && d).then(|| vec![src, pt(src.x, dst.y), dst])
}

/// `buildSameSideTrackPath`.
pub(crate) fn same_side_track_path(src: Pt, side: RSide, dst: Pt, track: f64) -> Vec<Pt> {
    if side.horizontal() {
        vec![src, pt(track, src.y), pt(track, dst.y), dst]
    } else {
        vec![src, pt(src.x, track), pt(dst.x, track), dst]
    }
}

/// A node's box with its id (`NodeRectEntry`).
#[derive(Clone, Debug)]
pub(crate) struct RectEntry {
    pub id: String,
    pub rect: Rect,
}

/// `collectRealNodeBounds`.
pub(crate) fn collect_real_node_bounds(
    nodes: &[Node],
) -> (HashMap<String, NodeInfo>, Vec<RectEntry>) {
    let mut by_id = HashMap::default();
    let mut rects = Vec::new();
    for n in nodes {
        if n.is_edge_label {
            continue;
        }
        let Some(info) = node_info(n) else { continue };
        rects.push(RectEntry {
            id: info.id.clone(),
            rect: info.rect,
        });
        by_id.insert(info.id.clone(), info);
    }
    (by_id, rects)
}

/// `collectNodeRectEntries`: (real nodes, label nodes).
pub(crate) fn collect_node_rect_entries(nodes: &[Node]) -> (Vec<RectEntry>, Vec<RectEntry>) {
    let mut real = Vec::new();
    let mut labels = Vec::new();
    for n in nodes {
        let Some(info) = node_info(n) else { continue };
        let entry = RectEntry {
            id: info.id,
            rect: info.rect,
        };
        if n.is_edge_label {
            labels.push(entry);
        } else {
            real.push(entry);
        }
    }
    (real, labels)
}

/// `collectLayoutNodeRects`.
pub(crate) fn collect_layout_node_rects(nodes: &[Node], include_labels: bool) -> Vec<RectEntry> {
    nodes
        .iter()
        .filter(|n| !n.is_group && (include_labels || !n.is_edge_label))
        .map(|n| RectEntry {
            id: n.id.clone(),
            rect: rect_from_center(
                n.x.unwrap_or(0.0),
                n.y.unwrap_or(0.0),
                n.width.unwrap_or(0.0),
                n.height.unwrap_or(0.0),
            ),
        })
        .collect()
}

/// `getNodePairGeometry`: (source, target, collinear x, collinear y).
pub(crate) fn node_pair<'a>(
    edge: &Edge,
    infos: &'a HashMap<String, NodeInfo>,
    eps: f64,
) -> Option<(&'a NodeInfo, &'a NodeInfo, bool, bool)> {
    if edge.start.is_empty() || edge.end.is_empty() {
        return None;
    }
    let s = infos.get(&edge.start)?;
    let d = infos.get(&edge.end)?;
    Some((s, d, (s.cx - d.cx).abs() < eps, (s.cy - d.cy).abs() < eps))
}

/// `segmentHitsAnyRect`.
pub(crate) fn segment_hits_any_rect(
    a: Pt,
    b: Pt,
    rects: &[RectEntry],
    exclude: &[&str],
    shrink: f64,
) -> bool {
    rects
        .iter()
        .any(|e| !exclude.contains(&e.id.as_str()) && segment_overlaps_rect(a, b, &e.rect, -shrink))
}

/// `orthogonalSegmentsCross`.
pub(crate) fn segments_cross(a1: Pt, b1: Pt, a2: Pt, b2: Pt, eps: f64, end_tol: f64) -> bool {
    let (s1h, s1v) = (same_y(a1, b1, eps), same_x(a1, b1, eps));
    let (s2h, s2v) = (same_y(a2, b2, eps), same_x(a2, b2, eps));
    if (s1h && s2h) || (s1v && s2v) {
        return false;
    }
    if !(s1h || s1v) || !(s2h || s2v) {
        return false;
    }
    let (ha, hb) = if s1h { (a1, b1) } else { (a2, b2) };
    let (va, vb) = if s1v { (a1, b1) } else { (a2, b2) };
    let hy = ha.y;
    let (hx1, hx2) = (jmin(ha.x, hb.x), jmax(ha.x, hb.x));
    let vx = va.x;
    let (vy1, vy2) = (jmin(va.y, vb.y), jmax(va.y, vb.y));
    if vx < hx1 || vx > hx2 || hy < vy1 || hy > vy2 {
        return false;
    }
    let at = |p: Pt| (vx - p.x).abs() < end_tol && (hy - p.y).abs() < end_tol;
    !((at(ha) || at(hb)) && (at(va) || at(vb)))
}

/// `sameAxisSegmentsOverlap`.
pub(crate) fn same_axis_segments_overlap(a1: Pt, b1: Pt, a2: Pt, b2: Pt, eps: f64) -> bool {
    let (s1h, s1v) = (same_y(a1, b1, eps), same_x(a1, b1, eps));
    let (s2h, s2v) = (same_y(a2, b2, eps), same_x(a2, b2, eps));
    if s1v && s2v && same_x(a1, a2, eps) {
        return overlap_length(a1.y, b1.y, a2.y, b2.y) > eps;
    }
    if s1h && s2h && same_y(a1, a2, eps) {
        return overlap_length(a1.x, b1.x, a2.x, b2.x) > eps;
    }
    false
}

/// `segmentConflictsWithAnyEdge`.
pub(crate) fn segment_conflicts_with_any_edge(
    a: Pt,
    b: Pt,
    edges: &[Edge],
    exclude: Option<usize>,
    eps: f64,
    skip_degenerate: bool,
) -> bool {
    for (k, other) in edges.iter().enumerate() {
        if Some(k) == exclude || other.is_layout_only {
            continue;
        }
        let p = other.pts();
        if p.len() < 2 {
            continue;
        }
        for i in 0..p.len() - 1 {
            let (oa, ob) = (p[i], p[i + 1]);
            if skip_degenerate && same_point(oa, ob, eps) {
                continue;
            }
            if segments_cross(a, b, oa, ob, eps, 1e-6)
                || same_axis_segments_overlap(a, b, oa, ob, eps)
            {
                return true;
            }
        }
    }
    false
}

/// `orthogonalSegmentsStrictlyCross`.
pub(crate) fn segments_strictly_cross(a1: Pt, b1: Pt, a2: Pt, b2: Pt, eps: f64) -> bool {
    let (ah, av) = (same_y(a1, b1, eps), same_x(a1, b1, eps));
    let (bh, bv) = (same_y(a2, b2, eps), same_x(a2, b2, eps));
    if !((ah && bv) || (av && bh)) {
        return false;
    }
    let (ha, hb) = if ah { (a1, b1) } else { (a2, b2) };
    let (va, vb) = if ah { (a2, b2) } else { (a1, b1) };
    let hy = ha.y;
    let vx = va.x;
    vx > jmin(ha.x, hb.x) + eps
        && vx < jmax(ha.x, hb.x) - eps
        && hy > jmin(va.y, vb.y) + eps
        && hy < jmax(va.y, vb.y) - eps
}

fn strictly_between(v: f64, a: f64, b: f64) -> bool {
    v > jmin(a, b) + EPS && v < jmax(a, b) - EPS
}

fn collinear_intermediate(prev: Pt, cur: Pt, next: Pt) -> bool {
    if same_x(prev, cur, EPS) && same_x(cur, next, EPS) {
        return strictly_between(cur.y, prev.y, next.y);
    }
    if same_y(prev, cur, EPS) && same_y(cur, next, EPS) {
        return strictly_between(cur.x, prev.x, next.x);
    }
    false
}

/// `orthogonalizePolyline`.
pub(crate) fn orthogonalize(pts: &[Pt]) -> Vec<Pt> {
    if pts.is_empty() {
        return Vec::new();
    }
    let mut cleaned: Vec<Pt> = vec![pts[0]];
    for &curr in &pts[1..] {
        let prev = cleaned[cleaned.len() - 1];
        if !same_x(prev, curr, EPS) && !same_y(prev, curr, EPS) {
            let incoming_vertical =
                cleaned.len() >= 2 && same_x(cleaned[cleaned.len() - 2], prev, EPS);
            cleaned.push(if incoming_vertical {
                pt(prev.x, curr.y)
            } else {
                pt(curr.x, prev.y)
            });
        }
        cleaned.push(curr);
    }
    dedupe(&cleaned, EPS)
}

/// `simplifyPolyline`.
pub(crate) fn simplify(pts: Vec<Pt>) -> Vec<Pt> {
    if pts.len() < 3 {
        return pts;
    }
    let mut work = pts;
    for _ in 0..32 {
        let mut changed = false;
        let mut out: Vec<Pt> = Vec::with_capacity(work.len());
        let mut i = 0;
        while i < work.len() {
            let cur = work[i];
            if let (Some(&prev), Some(&next)) = (out.last(), work.get(i + 1)) {
                if same_point(prev, next, EPS) {
                    i += 2;
                    changed = true;
                    continue;
                }
                if collinear_intermediate(prev, cur, next) {
                    changed = true;
                    i += 1;
                    continue;
                }
            }
            out.push(cur);
            i += 1;
        }
        work = out;
        if !changed {
            break;
        }
    }
    work
}
