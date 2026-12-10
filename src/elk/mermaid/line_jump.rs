//! The path rewriting of `rendering-elements/lineJump.ts`: where two drawn
//! edges cross, the one that gives way gets a hop (an arc, or a gap) and its
//! path `d` is rewritten. The DOM part (`applyLineJumpsToSvg`) works on
//! [`RenderedEdgePath`]s the caller gives instead of SVG elements.

use super::geometry::{hypot, P};
use super::line_with_offset::marker_offsets;
use crate::browser_math::{BrowserMath, BrowserMath64};

/// `DEFAULT_EDGE_CORNER_RADIUS`.
const ROUNDED_CORNER_RADIUS: f64 = 5.0;

/// `resolveEdgeCornerRadius`.
pub(crate) fn resolve_edge_corner_radius(value: Option<f64>) -> f64 {
    match value {
        Some(v) if v.is_finite() && v >= 0.0 => v,
        _ => ROUNDED_CORNER_RADIUS,
    }
}
const CORNER_EPSILON: f64 = 1e-5;
const CORNER_JUMP_CLEARANCE: f64 = 2.0;
const MIN_USEFUL_RADIUS_RATIO: f64 = 0.6;
const ENDPOINT_EPSILON: f64 = 1e-6;

/// `EdgeGeom`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct EdgeGeom {
    pub id: String,
    pub points: Vec<P>,
    pub curve: Option<String>,
    pub corner_radius: Option<f64>,
    pub arrow_type_start: Option<String>,
    pub arrow_type_end: Option<String>,
}

/// `jumpStyle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JumpStyle {
    Arc,
    Gap,
}

/// `LineJumpConfig`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LineJumpConfig {
    pub enabled: bool,
    pub jump_radius: f64,
    pub jump_style: JumpStyle,
}

/// `Crossing`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Crossing {
    pub jump_edge_id: String,
    pub other_edge_id: String,
    pub seg_index: usize,
    pub t: f64,
    pub point: P,
}

#[derive(Clone, Copy)]
struct Segment {
    a: P,
    b: P,
}

/// An axis-aligned box, widened slightly so that rounding in
/// [`segment_intersection`] can never find a crossing it rejects.
#[derive(Clone, Copy)]
struct BBox {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

impl BBox {
    const EMPTY: BBox = BBox {
        min_x: f64::INFINITY,
        min_y: f64::INFINITY,
        max_x: f64::NEG_INFINITY,
        max_y: f64::NEG_INFINITY,
    };

    fn of(points: &[P]) -> BBox {
        let mut b = BBox::EMPTY;
        for p in points {
            b.min_x = b.min_x.min(p.x);
            b.min_y = b.min_y.min(p.y);
            b.max_x = b.max_x.max(p.x);
            b.max_y = b.max_y.max(p.y);
        }
        let margin = 1e-6
            * (1.0
                + b.max_x
                    .abs()
                    .max(b.max_y.abs())
                    .max(b.min_x.abs())
                    .max(b.min_y.abs()));
        b.min_x -= margin;
        b.min_y -= margin;
        b.max_x += margin;
        b.max_y += margin;
        b
    }

    fn union(boxes: &[BBox]) -> BBox {
        boxes.iter().fold(BBox::EMPTY, |a, b| BBox {
            min_x: a.min_x.min(b.min_x),
            min_y: a.min_y.min(b.min_y),
            max_x: a.max_x.max(b.max_x),
            max_y: a.max_y.max(b.max_y),
        })
    }

    /// False only when the boxes are certainly apart. NaN coordinates
    /// compare false and keep the pair.
    fn overlaps(&self, o: &BBox) -> bool {
        !(self.max_x < o.min_x
            || o.max_x < self.min_x
            || self.max_y < o.min_y
            || o.max_y < self.min_y)
    }
}

fn build_segment_list(points: &[P]) -> Vec<Segment> {
    (0..points.len().saturating_sub(1))
        .map(|i| Segment {
            a: points[i],
            b: points[i + 1],
        })
        .collect()
}

/// `segmentIntersection`: the crossing of two segments strictly inside both.
fn segment_intersection(a1: P, a2: P, b1: P, b2: P) -> Option<(P, f64, f64)> {
    let dx_a = a2.x - a1.x;
    let dy_a = a2.y - a1.y;
    let dx_b = b2.x - b1.x;
    let dy_b = b2.y - b1.y;
    let denom = dx_a * dy_b - dy_a * dx_b;
    if denom == 0.0 {
        return None;
    }
    let dx = b1.x - a1.x;
    let dy = b1.y - a1.y;
    let t_a = (dx * dy_b - dy * dx_b) / denom;
    let t_b = (dx * dy_a - dy * dx_a) / denom;
    if t_a <= ENDPOINT_EPSILON
        || t_a >= 1.0 - ENDPOINT_EPSILON
        || t_b <= ENDPOINT_EPSILON
        || t_b >= 1.0 - ENDPOINT_EPSILON
    {
        return None;
    }
    Some((P::new(a1.x + t_a * dx_a, a1.y + t_a * dy_a), t_a, t_b))
}

fn is_horizontal_seg(seg: &Segment) -> bool {
    (seg.b.x - seg.a.x).abs() >= (seg.b.y - seg.a.y).abs()
}

/// `crossingSitsInRoundedCorner`.
fn crossing_sits_in_rounded_corner(edge: &EdgeGeom, seg_index: usize, t: f64) -> bool {
    if edge.curve.as_deref() != Some("rounded") {
        return false;
    }
    let pts = &edge.points;
    let (Some(&a), Some(&b)) = (pts.get(seg_index), pts.get(seg_index + 1)) else {
        return false;
    };
    let seg_len = hypot(b.x - a.x, b.y - a.y);
    let d = t * seg_len;
    let corner_radius = resolve_edge_corner_radius(edge.corner_radius);
    let entering = if seg_index > 0 {
        compute_rounded_corner(pts[seg_index - 1], a, b, corner_radius)
    } else {
        None
    };
    if entering.is_some_and(|c| d < c.cut_len) {
        return true;
    }
    let leaving = if seg_index + 2 < pts.len() {
        compute_rounded_corner(a, b, pts[seg_index + 2], corner_radius)
    } else {
        None
    };
    leaving.is_some_and(|c| seg_len - d < c.cut_len)
}

/// `findEdgeIntersections`.
pub(crate) fn find_edge_intersections(edges: &[EdgeGeom]) -> Vec<Crossing> {
    let mut crossings = Vec::new();
    // Mermaid tests every pair of segments. Bounding boxes skip the pairs
    // that cannot cross (a crossing lies strictly inside both segments),
    // without changing which crossings are found or their order.
    let segments: Vec<Vec<Segment>> = edges
        .iter()
        .map(|e| build_segment_list(&e.points))
        .collect();
    let seg_boxes: Vec<Vec<BBox>> = segments
        .iter()
        .map(|segs| segs.iter().map(|s| BBox::of(&[s.a, s.b])).collect())
        .collect();
    let edge_boxes: Vec<BBox> = seg_boxes.iter().map(|b| BBox::union(b)).collect();
    for i in 0..edges.len() {
        let edge_a = &edges[i];
        let segments_a = &segments[i];
        for (j, edge_b) in edges.iter().enumerate().skip(i + 1) {
            if !edge_boxes[i].overlaps(&edge_boxes[j]) {
                continue;
            }
            let segments_b = &segments[j];
            for (si, seg_a) in segments_a.iter().enumerate() {
                if !seg_boxes[i][si].overlaps(&edge_boxes[j]) {
                    continue;
                }
                for (sj, seg_b) in segments_b.iter().enumerate() {
                    if !seg_boxes[i][si].overlaps(&seg_boxes[j][sj]) {
                        continue;
                    }
                    let Some((point, t_a, t_b)) =
                        segment_intersection(seg_a.a, seg_a.b, seg_b.a, seg_b.b)
                    else {
                        continue;
                    };
                    if crossing_sits_in_rounded_corner(edge_a, si, t_a)
                        || crossing_sits_in_rounded_corner(edge_b, sj, t_b)
                    {
                        continue;
                    }
                    let a_horiz = is_horizontal_seg(seg_a);
                    let b_horiz = is_horizontal_seg(seg_b);
                    let orthogonal_pair = a_horiz != b_horiz;
                    let jump_on_a = if orthogonal_pair { a_horiz } else { false };
                    if jump_on_a {
                        crossings.push(Crossing {
                            jump_edge_id: edge_a.id.clone(),
                            other_edge_id: edge_b.id.clone(),
                            seg_index: si,
                            t: t_a,
                            point,
                        });
                    } else {
                        crossings.push(Crossing {
                            jump_edge_id: edge_b.id.clone(),
                            other_edge_id: edge_a.id.clone(),
                            seg_index: sj,
                            t: t_b,
                            point,
                        });
                    }
                }
            }
        }
    }
    crossings
}

/// JavaScript's `Math.round`.
fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// `fmt`: rounded to 3 decimals.
fn fmt(n: f64) -> String {
    crate::svg::Decimal(js_round(n * 1000.0) / 1000.0).to_string()
}

fn point_to_string(p: P) -> String {
    format!("{},{}", fmt(p.x), fmt(p.y))
}

/// `getArcSweepFlag`.
fn get_arc_sweep_flag(seg: &Segment) -> u8 {
    let dx = seg.b.x - seg.a.x;
    let dy = seg.b.y - seg.a.y;
    if dx.abs() >= dy.abs() {
        return u8::from(dx >= 0.0);
    }
    u8::from(dy >= 0.0)
}

#[derive(Clone, Copy)]
struct JumpOnSegment {
    t: f64,
    point: P,
    d: f64,
    r: f64,
}

/// `applyMarkerOffsets`.
fn apply_marker_offsets(points: &[P], edge: &EdgeGeom) -> Vec<P> {
    let mut out = points.to_vec();
    if points.len() < 2 {
        return out;
    }
    let off = |t: &Option<String>| t.as_deref().and_then(marker_offsets).filter(|o| *o != 0.0);
    if let Some(start_off) = off(&edge.arrow_type_start) {
        let (a, b) = (points[0], points[1]);
        let ang = (b.y - a.y).browser_atan2(b.x - a.x);
        out[0].x = a.x + start_off * ang.browser_cos();
        out[0].y = a.y + start_off * ang.browser_sin();
    }
    if let Some(end_off) = off(&edge.arrow_type_end) {
        let n = points.len();
        let (a, b) = (points[n - 2], points[n - 1]);
        let ang = (b.y - a.y).browser_atan2(b.x - a.x);
        out[n - 1].x = b.x - end_off * ang.browser_cos();
        out[n - 1].y = b.y - end_off * ang.browser_sin();
    }
    out
}

/// `emitJump`.
fn emit_jump(jump: &JumpOnSegment, ux: f64, uy: f64, sweep: u8, style: JumpStyle) -> Vec<String> {
    let (cx, cy) = (jump.point.x, jump.point.y);
    let pre = P::new(cx - ux * jump.r, cy - uy * jump.r);
    let post = P::new(cx + ux * jump.r, cy + uy * jump.r);
    let mut out = vec![format!("L{}", point_to_string(pre))];
    match style {
        JumpStyle::Arc => out.push(format!(
            "A{},{} 0 0 {sweep} {}",
            fmt(jump.r),
            fmt(jump.r),
            point_to_string(post)
        )),
        JumpStyle::Gap => out.push(format!("M{}", point_to_string(post))),
    }
    out
}

/// `RoundedCorner`.
#[derive(Clone, Copy)]
struct RoundedCorner {
    start_x: f64,
    start_y: f64,
    end_x: f64,
    end_y: f64,
    ctrl_x: f64,
    ctrl_y: f64,
    cut_len: f64,
}

/// `computeRoundedCorner`.
fn compute_rounded_corner(prev: P, curr: P, next: P, radius: f64) -> Option<RoundedCorner> {
    let dx1 = curr.x - prev.x;
    let dy1 = curr.y - prev.y;
    let dx2 = next.x - curr.x;
    let dy2 = next.y - curr.y;
    let len1 = hypot(dx1, dy1);
    let len2 = hypot(dx2, dy2);
    if len1 < CORNER_EPSILON || len2 < CORNER_EPSILON {
        return None;
    }
    let (nx1, ny1) = (dx1 / len1, dy1 / len1);
    let (nx2, ny2) = (dx2 / len2, dy2 / len2);
    let dot = nx1 * nx2 + ny1 * ny2;
    let clamped = dot.clamp(-1.0, 1.0);
    let angle = clamped.browser_acos();
    if angle < CORNER_EPSILON || (std::f64::consts::PI - angle).abs() < CORNER_EPSILON {
        return None;
    }
    let cut_len = (radius / (angle / 2.0).browser_sin())
        .min(len1 / 2.0)
        .min(len2 / 2.0);
    Some(RoundedCorner {
        start_x: curr.x - nx1 * cut_len,
        start_y: curr.y - ny1 * cut_len,
        end_x: curr.x + nx2 * cut_len,
        end_y: curr.y + ny2 * cut_len,
        ctrl_x: curr.x,
        ctrl_y: curr.y,
        cut_len,
    })
}

/// `rewriteEdgePath`.
pub(crate) fn rewrite_edge_path(
    edge: &EdgeGeom,
    jumps: &[&Crossing],
    config: &LineJumpConfig,
) -> String {
    let raw_points = &edge.points;
    if raw_points.len() < 2 {
        return String::new();
    }
    let points = apply_marker_offsets(raw_points, edge);
    let rounded = edge.curve.as_deref() == Some("rounded");
    let corner_radius = resolve_edge_corner_radius(edge.corner_radius);
    let segments = build_segment_list(&points);
    let mut by_seg: Vec<(usize, Vec<JumpOnSegment>)> = Vec::new();
    for j in jumps {
        let Some(seg) = segments.get(j.seg_index) else {
            continue;
        };
        let seg_len = hypot(seg.b.x - seg.a.x, seg.b.y - seg.a.y);
        let jump = JumpOnSegment {
            t: j.t,
            point: j.point,
            d: j.t * seg_len,
            r: config.jump_radius,
        };
        match by_seg.iter_mut().find(|(i, _)| *i == j.seg_index) {
            Some((_, list)) => list.push(jump),
            None => by_seg.push((j.seg_index, vec![jump])),
        }
    }

    let mut parts = vec![format!("M{}", point_to_string(points[0]))];
    for (i, seg) in segments.iter().enumerate() {
        let seg_len = hypot(seg.b.x - seg.a.x, seg.b.y - seg.a.y);
        let ux = if seg_len == 0.0 {
            0.0
        } else {
            (seg.b.x - seg.a.x) / seg_len
        };
        let uy = if seg_len == 0.0 {
            0.0
        } else {
            (seg.b.y - seg.a.y) / seg_len
        };
        let sweep = get_arc_sweep_flag(seg);

        let mut seg_start_consumed = 0.0;
        if rounded && i > 0 {
            if let Some(corner) = compute_rounded_corner(
                points[i - 1],
                points[i],
                *points.get(i + 1).unwrap_or(&points[i]),
                corner_radius,
            ) {
                seg_start_consumed = corner.cut_len;
            }
        }

        let mut seg_end_stop = seg_len;
        let mut upcoming_corner = None;
        if rounded && i < segments.len() - 1 {
            upcoming_corner = compute_rounded_corner(
                points[i],
                points[i + 1],
                *points.get(i + 2).unwrap_or(&points[i + 1]),
                corner_radius,
            );
            if let Some(c) = upcoming_corner {
                seg_end_stop = seg_len - c.cut_len;
            }
        }

        let min_useful_radius = config.jump_radius * MIN_USEFUL_RADIUS_RATIO;
        let mut seg_jumps: Vec<JumpOnSegment> = by_seg
            .iter()
            .find(|(s, _)| *s == i)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        seg_jumps.sort_by(|a, b| {
            (a.t - b.t)
                .partial_cmp(&0.0)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut seg_jumps: Vec<JumpOnSegment> = seg_jumps
            .into_iter()
            .filter_map(|mut j| {
                let room =
                    (j.d - seg_start_consumed).min(seg_end_stop - j.d) - CORNER_JUMP_CLEARANCE;
                j.r = j.r.min(room);
                (j.r >= min_useful_radius).then_some(j)
            })
            .collect();
        for k in 0..seg_jumps.len().saturating_sub(1) {
            let gap = seg_jumps[k + 1].d - seg_jumps[k].d;
            if seg_jumps[k].r + seg_jumps[k + 1].r > gap {
                let half = gap / 2.0;
                seg_jumps[k].r = seg_jumps[k].r.min(half);
                seg_jumps[k + 1].r = seg_jumps[k + 1].r.min(half);
            }
        }
        for j in &seg_jumps {
            if j.r < min_useful_radius {
                continue;
            }
            parts.extend(emit_jump(j, ux, uy, sweep, config.jump_style));
        }

        match upcoming_corner {
            Some(c) if rounded => {
                parts.push(format!("L{},{}", fmt(c.start_x), fmt(c.start_y)));
                parts.push(format!(
                    "Q{},{} {},{}",
                    fmt(c.ctrl_x),
                    fmt(c.ctrl_y),
                    fmt(c.end_x),
                    fmt(c.end_y)
                ));
            }
            _ => parts.push(format!("L{}", point_to_string(seg.b))),
        }
    }
    parts.join(" ")
}

/// `plainPath`.
fn plain_path(points: &[P]) -> String {
    if points.is_empty() {
        return String::new();
    }
    let mut parts = vec![format!("M{}", point_to_string(points[0]))];
    for p in &points[1..] {
        parts.push(format!("L{}", point_to_string(*p)));
    }
    parts.join(" ")
}

fn jumps_by_edge(crossings: &[Crossing]) -> Vec<(&str, Vec<&Crossing>)> {
    let mut by_edge: Vec<(&str, Vec<&Crossing>)> = Vec::new();
    let mut index: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for c in crossings {
        match index.get(c.jump_edge_id.as_str()) {
            Some(&i) => by_edge[i].1.push(c),
            None => {
                index.insert(&c.jump_edge_id, by_edge.len());
                by_edge.push((&c.jump_edge_id, vec![c]));
            }
        }
    }
    by_edge
}

/// `processEdgesWithJumps`: the path of every edge, by id.
pub(crate) fn process_edges_with_jumps(
    edges: &[EdgeGeom],
    config: &LineJumpConfig,
) -> Vec<(String, String)> {
    let mut result: Vec<(String, String)> = Vec::new();
    let mut set = |id: &str, d: String| match result.iter_mut().find(|(i, _)| i == id) {
        Some(entry) => entry.1 = d,
        None => result.push((id.to_string(), d)),
    };
    if !config.enabled {
        for edge in edges {
            set(&edge.id, plain_path(&edge.points));
        }
        return result;
    }
    let crossings = find_edge_intersections(edges);
    let by_edge = jumps_by_edge(&crossings);
    for edge in edges {
        match by_edge.iter().find(|(id, _)| *id == edge.id) {
            Some((_, jumps)) if !jumps.is_empty() => {
                set(&edge.id, rewrite_edge_path(edge, jumps, config))
            }
            _ => set(&edge.id, plain_path(&edge.points)),
        }
    }
    result
}

/// `isStraightPath`: only `M`/`L` commands and numbers.
pub(crate) fn is_straight_path(d: &str) -> bool {
    d.chars()
        .all(|c| c.is_ascii_digit() || c.is_whitespace() || "+,.LMelm-".contains(c))
}

/// `curveSupportsLineHops`.
pub(crate) fn curve_supports_line_hops(curve: Option<&str>) -> bool {
    match curve {
        None | Some("") => true,
        Some(c) => matches!(
            c,
            "linear" | "rounded" | "step" | "stepBefore" | "stepAfter"
        ),
    }
}

/// A drawn edge path, as `applyLineJumpsToSvg` reads it from the SVG.
#[derive(Clone, Debug, Default)]
pub(crate) struct RenderedEdgePath {
    /// `data-id`.
    pub id: String,
    /// The decoded `data-points`, if any.
    pub data_points: Option<Vec<P>>,
    /// `d`.
    pub d: String,
    /// `style`.
    pub style: String,
}

/// A path rewritten by [`apply_line_jumps_to_svg`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LineJumpRewrite {
    /// The index of the rewritten path in the given paths.
    pub path: usize,
    /// The new `d`.
    pub d: String,
    /// The `oValueS`/`oValueE` of the path's `stroke-dasharray: 0 S L E`,
    /// when it has one: the caller rewrites the style with
    /// [`rewrite_dasharray_style`] once it knows the new path length.
    pub dasharray: Option<(f64, f64)>,
}

/// `applyLineJumpsToSvg`, on paths instead of SVG elements: the paths to
/// rewrite and their new `d`, in order.
pub(crate) fn apply_line_jumps_to_svg(
    paths: &[RenderedEdgePath],
    edges: &[EdgeGeom],
    config: &LineJumpConfig,
) -> Vec<LineJumpRewrite> {
    let mut out = Vec::new();
    if !config.enabled {
        return out;
    }
    let mut path_index: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (i, p) in paths.iter().enumerate() {
        path_index.entry(p.id.as_str()).or_insert(i);
    }
    let path_by_data_id = |id: &str| path_index.get(id).copied();
    let mut rendered: Vec<(usize, EdgeGeom)> = Vec::new();
    for e in edges {
        let Some(path) = path_by_data_id(&e.id) else {
            continue;
        };
        let points = paths[path]
            .data_points
            .clone()
            .filter(|p| p.len() >= 2)
            .unwrap_or_else(|| e.points.clone());
        rendered.push((
            path,
            EdgeGeom {
                points,
                ..e.clone()
            },
        ));
    }
    let geoms: Vec<EdgeGeom> = rendered.iter().map(|(_, g)| g.clone()).collect();
    let crossings = find_edge_intersections(&geoms);
    if crossings.is_empty() {
        return out;
    }
    let by_edge = jumps_by_edge(&crossings);
    let mut jumps_index: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (i, (id, _)) in by_edge.iter().enumerate() {
        jumps_index.entry(*id).or_insert(i);
    }
    let mut last_meta: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        last_meta.insert(e.id.as_str(), i);
    }
    for (path, edge) in &rendered {
        let Some((_, jumps)) = jumps_index.get(edge.id.as_str()).map(|&i| &by_edge[i]) else {
            continue;
        };
        if jumps.is_empty() {
            continue;
        }
        let meta = last_meta.get(edge.id.as_str()).map(|&i| &edges[i]);
        let curve_hint = meta.and_then(|m| m.curve.as_deref());
        if curve_hint.is_some() && !curve_supports_line_hops(curve_hint) {
            continue;
        }
        if curve_hint.is_none() && !is_straight_path(&paths[*path].d) {
            continue;
        }
        out.push(LineJumpRewrite {
            path: *path,
            d: rewrite_edge_path(edge, jumps, config),
            dasharray: dasharray_values(&paths[*path].style),
        });
    }
    out
}

/// The `S` and `E` of `stroke-dasharray: 0 S L E` in a style.
fn dasharray_values(style: &str) -> Option<(f64, f64)> {
    let i = style.find("stroke-dasharray")?;
    let rest = style[i + "stroke-dasharray".len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('0')?;
    let mut parts = rest.split_whitespace();
    let num = |s: &str| -> Option<f64> {
        let n: String = s
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if n.is_empty() {
            None
        } else {
            n.parse().ok()
        }
    };
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let s = num(parts.next()?)?;
    num(parts.next()?)?;
    let e = num(parts.next()?)?;
    Some((s, e))
}

/// The style of a rewritten path whose new length is `new_len`.
pub(crate) fn rewrite_dasharray_style(style: &str, new_len: f64, s: f64, e: f64) -> String {
    let on_len = (new_len - s - e).max(0.0);
    let new_dasharray = format!(
        "0 {} {} {}",
        crate::svg::Decimal(s),
        crate::svg::Decimal(on_len),
        crate::svg::Decimal(e)
    );
    // .replace(/stroke-dasharray\s*:[^;]*;?/g, `stroke-dasharray: ${new};`)
    let mut out = String::new();
    let mut rest = style;
    while let Some(i) = rest.find("stroke-dasharray") {
        let after = &rest[i + "stroke-dasharray".len()..];
        let trimmed = after.trim_start();
        if let Some(value) = trimmed.strip_prefix(':') {
            let end = value.find(';').map_or(value.len(), |j| j + 1);
            out.push_str(&rest[..i]);
            out.push_str(&format!("stroke-dasharray: {new_dasharray};"));
            rest = &value[end..];
        } else {
            out.push_str(&rest[..i + "stroke-dasharray".len()]);
            rest = after;
        }
    }
    out.push_str(rest);
    // .replace(/;\s*;+/g, ';')
    let chars: Vec<char> = out.chars().collect();
    let mut cleaned = String::new();
    let mut i = 0;
    while i < chars.len() {
        cleaned.push(chars[i]);
        if chars[i] == ';' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && chars[j] == ';' {
                while j < chars.len() && chars[j] == ';' {
                    j += 1;
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    cleaned
}
