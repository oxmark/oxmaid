//! Drawing an ELK-laid-out state diagram the way Mermaid paints its layout
//! data (`rendering-util/layout-algorithms/common`: clusters, then edges,
//! edge labels and nodes in data order, then `applyElkLineJumps`).

use crate::browser_math::{BrowserMath, BrowserMath64};
use std::fmt::Write;

use super::elk_layout::{EdgeItem, EdgeLabel, HdLeaf, Item, Laid};
use super::emit::{
    attr, emit_with, html_text, js_num_pair, label_html, node_label, points_attr, rough_rect,
    state_node, Ctx,
};
use super::geometry::{NodeText, Text};
use super::{State, StateKind};
use crate::dom::js_num;
use crate::elk::mermaid::line_hops::apply_elk_line_jumps;
use crate::elk::mermaid::line_jump::{rewrite_dasharray_style, RenderedEdgePath};
use crate::elk::mermaid::{self, P};
use crate::elk::Rect;
use crate::flowchart::path_length::{chromium_length, total_length};
use crate::layout::Point;
use crate::rough::RectF;
use crate::RenderOptions;

/// A bounding box being grown, as `getBBox` unions its children; in the
/// hand-drawn look, also the boxes of the root's groups (clusters, edge
/// paths, edge labels, nodes) in single precision.
struct BBox(f64, f64, f64, f64, HdBox);

#[derive(Default)]
struct HdBox {
    groups: [Option<RectF>; 4],
    group: usize,
}

impl BBox {
    /// Adds an element's box to the current root group.
    fn add_hd(&mut self, r: Option<RectF>) {
        let Some(r) = r else { return };
        let g = &mut self.4.groups[self.4.group];
        *g = Some(g.map_or(r, |g| g.union(r)));
    }
    /// The root group's box: its groups united in turn.
    fn hd_root(&self) -> Option<RectF> {
        self.4.groups.iter().flatten().copied().reduce(RectF::union)
    }
    fn add(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            return;
        }
        self.0 = self.0.min(x0);
        self.1 = self.1.min(y0);
        self.2 = self.2.max(x1);
        self.3 = self.3.max(y1);
    }
    /// An element's own box, in single precision as Blink keeps it.
    fn add_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let (l, t) = (f(x), f(y));
        self.add(l, t, f(l + f(w)), f(t + f(h)));
    }
    /// A box `(lx, ly, w, h)` inside a group translated by `(cx, cy)`.
    fn add_local(&mut self, cx: f64, cy: f64, lx: f64, ly: f64, w: f64, h: f64) {
        let (lx, ly) = (f(lx), f(ly));
        let (r, b) = (f(lx + f(w)), f(ly + f(h)));
        self.add(f(cx + lx), f(cy + ly), f(cx + r), f(cy + b));
    }
    fn add_center(&mut self, cx: f64, cy: f64, w: f64, h: f64) {
        self.add_local(cx, cy, -w / 2.0, -h / 2.0, w, h);
    }
}

/// A number in single precision.
fn f(v: f64) -> f64 {
    f64::from(v as f32)
}

/// `calculateDeltaAndAngle` + `applyMarkerOffsetsToPoints`.
fn apply_marker_offsets(points: &[P], start: Option<&str>, end: Option<&str>) -> Vec<P> {
    let mut out = points.to_vec();
    let n = points.len();
    let offset = |t: Option<&str>| {
        t.and_then(mermaid::line_with_offset::marker_offsets)
            .filter(|&o| o != 0.0)
    };
    if n >= 2 {
        if let Some(o) = offset(start) {
            let angle = (points[1].y - points[0].y).browser_atan2(points[1].x - points[0].x);
            out[0].x = points[0].x + o * angle.browser_cos();
            out[0].y = points[0].y + o * angle.browser_sin();
        }
        if let Some(o) = offset(end) {
            let (p1, p2) = (points[n - 1], points[n - 2]);
            let angle = (p1.y - p2.y).browser_atan2(p1.x - p2.x);
            out[n - 1].x = p1.x - o * angle.browser_cos();
            out[n - 1].y = p1.y - o * angle.browser_sin();
        }
    }
    out
}

/// `generateRoundedPath(points, radius)`.
fn rounded_path(points: &[P], radius: f64) -> String {
    let mut path = String::new();
    if points.len() < 2 {
        return path;
    }
    let eps = 1e-5;
    let size = points.len();
    for i in 0..size {
        let c = points[i];
        if i == 0 {
            let _ = write!(path, "M{}", js_num_pair(c.x, c.y));
        } else if i == size - 1 {
            let _ = write!(path, "L{}", js_num_pair(c.x, c.y));
        } else {
            let (prev, next) = (points[i - 1], points[i + 1]);
            let (dx1, dy1) = (c.x - prev.x, c.y - prev.y);
            let (dx2, dy2) = (next.x - c.x, next.y - c.y);
            let len1 = dx1.hypot(dy1);
            let len2 = dx2.hypot(dy2);
            if len1 < eps || len2 < eps {
                let _ = write!(path, "L{}", js_num_pair(c.x, c.y));
                continue;
            }
            let (nx1, ny1) = (dx1 / len1, dy1 / len1);
            let (nx2, ny2) = (dx2 / len2, dy2 / len2);
            let dot = (nx1 * nx2 + ny1 * ny2).clamp(-1.0, 1.0);
            let angle = dot.browser_acos();
            if angle < eps || (std::f64::consts::PI - angle).abs() < eps {
                let _ = write!(path, "L{}", js_num_pair(c.x, c.y));
                continue;
            }
            let cut = (radius / (angle / 2.0).browser_sin())
                .min(len1 / 2.0)
                .min(len2 / 2.0);
            let (sx, sy) = (c.x - nx1 * cut, c.y - ny1 * cut);
            let (ex, ey) = (c.x + nx2 * cut, c.y + ny2 * cut);
            let _ = write!(
                path,
                "L{}Q{} {}",
                js_num_pair(sx, sy),
                js_num_pair(c.x, c.y),
                js_num_pair(ex, ey)
            );
        }
    }
    path
}

/// d3's `line()` with `curveLinear` over `fixCorners`, with the marker
/// offsets of `getLineFunctionsWithOffset`; d3-path rounds to three
/// decimals.
fn linear_path(points: &[P], start: Option<&str>, end: Option<&str>) -> String {
    let pts: Vec<(f64, f64)> = points.iter().map(|p| (p.x, p.y)).collect();
    let pts = offset_points(&fix_corners(&pts), start, end);
    let mut path = String::new();
    for (i, p) in pts.iter().enumerate() {
        let _ = write!(
            path,
            "{}{}",
            if i == 0 { "M" } else { "L" },
            js_num_pair(round3(p.0), round3(p.1))
        );
    }
    path
}

/// d3-path's rounding to three decimals (`Math.round(x * 1e3) / 1e3`).
fn round3(v: f64) -> f64 {
    let k = v * 1000.0;
    let f = k.floor();
    let r = if k - f >= 0.5 { f + 1.0 } else { f };
    r / 1000.0
}

/// `getLineFunctionsWithOffset` applied to every point.
fn offset_points(points: &[(f64, f64)], start: Option<&str>, end: Option<&str>) -> Vec<(f64, f64)> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    let start_h = start.and_then(mermaid::line_with_offset::marker_offsets);
    let end_h = end.and_then(mermaid::line_with_offset::marker_offsets);
    let first = points[0];
    let last = points[n - 1];
    let dir_right = first.0.partial_cmp(&last.0) != Some(std::cmp::Ordering::Less);
    let dir_up = first.1.partial_cmp(&last.1) != Some(std::cmp::Ordering::Less);
    let angle = |a: (f64, f64), b: (f64, f64)| {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        ((dy / dx).browser_atan(), dx, dy)
    };
    let mut out = Vec::with_capacity(n);
    for (i, &d) in points.iter().enumerate() {
        // x
        let mut ox = 0.0;
        if i == 0 && start_h.is_some() {
            let (a, dx, _) = if n > 1 {
                angle(points[0], points[1])
            } else {
                (0.0, 0.0, 0.0)
            };
            ox = start_h.unwrap_or(0.0) * a.browser_cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
        } else if i == n - 1 && end_h.is_some() {
            let (a, dx, _) = if n > 1 {
                angle(points[n - 1], points[n - 2])
            } else {
                (0.0, 0.0, 0.0)
            };
            ox = end_h.unwrap_or(0.0) * a.browser_cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
        }
        let to_end = (d.0 - last.0).abs();
        let y_end = (d.1 - last.1).abs();
        let to_start = (d.0 - first.0).abs();
        let y_start = (d.1 - first.1).abs();
        if let Some(eh) = end_h {
            if to_end < eh && to_end > 0.0 && y_end < eh {
                let mut adj = eh + 1.0 - to_end;
                adj *= if dir_right { -1.0 } else { 1.0 };
                ox -= adj;
            }
        }
        if let Some(sh) = start_h {
            if to_start < sh && to_start > 0.0 && y_start < sh {
                let mut adj = sh + 1.0 - to_start;
                adj *= if dir_right { -1.0 } else { 1.0 };
                ox += adj;
            }
        }
        // y
        let mut oy = 0.0;
        if i == 0 && start_h.is_some() {
            let (a, _, dy) = if n > 1 {
                angle(points[0], points[1])
            } else {
                (0.0, 0.0, 0.0)
            };
            oy =
                start_h.unwrap_or(0.0) * a.browser_sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
        } else if i == n - 1 && end_h.is_some() {
            let (a, _, dy) = if n > 1 {
                angle(points[n - 1], points[n - 2])
            } else {
                (0.0, 0.0, 0.0)
            };
            oy = end_h.unwrap_or(0.0) * a.browser_sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
        }
        let ty_end = (d.1 - last.1).abs();
        let x_end = (d.0 - last.0).abs();
        let ty_start = (d.1 - first.1).abs();
        let x_start = (d.0 - first.0).abs();
        if let Some(eh) = end_h {
            if ty_end < eh && ty_end > 0.0 && x_end < eh {
                let mut adj = eh + 1.0 - ty_end;
                adj *= if dir_up { -1.0 } else { 1.0 };
                oy -= adj;
            }
        }
        if let Some(sh) = start_h {
            if ty_start < sh && ty_start > 0.0 && x_start < sh {
                let mut adj = sh + 1.0 - ty_start;
                adj *= if dir_up { -1.0 } else { 1.0 };
                oy += adj;
            }
        }
        out.push((d.0 + ox, d.1 + oy));
    }
    out
}

/// `fixCorners`.
fn fix_corners(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut corners = Vec::new();
    for i in 1..points.len().saturating_sub(1) {
        let (prev, cur, next) = (points[i - 1], points[i], points[i + 1]);
        if (prev.0 == cur.0
            && cur.1 == next.1
            && (cur.0 - next.0).abs() > 5.0
            && (cur.1 - prev.1).abs() > 5.0)
            || (prev.1 == cur.1
                && cur.0 == next.0
                && (cur.0 - prev.0).abs() > 5.0
                && (cur.1 - next.1).abs() > 5.0)
        {
            corners.push(i);
        }
    }
    let adjacent = |a: (f64, f64), b: (f64, f64), dist: f64| {
        let xd = b.0 - a.0;
        let yd = b.1 - a.1;
        let len = (xd * xd + yd * yd).sqrt();
        let ratio = dist / len;
        (b.0 - ratio * xd, b.1 - ratio * yd)
    };
    let mut out = Vec::new();
    for i in 0..points.len() {
        if corners.contains(&i) {
            let prev = points[i - 1];
            let next = points[i + 1];
            let corner = points[i];
            let np = adjacent(prev, corner, 5.0);
            let nn = adjacent(next, corner, 5.0);
            let xd = nn.0 - np.0;
            let yd = nn.1 - np.1;
            out.push(np);
            let a = 2.0f64.sqrt() * 2.0;
            let mut nc = corner;
            if (next.0 - prev.0).abs() > 10.0 && (next.1 - prev.1).abs() >= 10.0 {
                let r = 5.0;
                nc = if corner.0 == np.0 {
                    (
                        if xd < 0.0 { np.0 - r + a } else { np.0 + r - a },
                        if yd < 0.0 { np.1 - a } else { np.1 + a },
                    )
                } else {
                    (
                        if xd < 0.0 { np.0 - a } else { np.0 + a },
                        if yd < 0.0 { np.1 - r + a } else { np.1 + r - a },
                    )
                };
            }
            out.push(nc);
            out.push(nn);
        } else {
            out.push(points[i]);
        }
    }
    out
}

/// The bounding box of a path made of `M`, `L`, `Q` and `A` commands, as
/// `getBBox` computes it (curve extrema included).
fn path_bbox(d: &str, bbox: &mut BBox) {
    let mut cmds: Vec<(char, Vec<f64>)> = Vec::new();
    let mut tok = String::new();
    let flush = |tok: &mut String, cmds: &mut Vec<(char, Vec<f64>)>| {
        if !tok.is_empty() {
            if let Some(last) = cmds.last_mut() {
                last.1.push(tok.parse().unwrap_or(0.0));
            }
            tok.clear();
        }
    };
    for c in d.chars() {
        match c {
            'M' | 'L' | 'Q' | 'A' | 'C' | 'Z' => {
                flush(&mut tok, &mut cmds);
                cmds.push((c, Vec::new()));
            }
            ',' | ' ' => flush(&mut tok, &mut cmds),
            '-' if !tok.is_empty() && !tok.ends_with(['e', 'E']) => {
                flush(&mut tok, &mut cmds);
                tok.push(c);
            }
            _ => tok.push(c),
        }
    }
    flush(&mut tok, &mut cmds);
    let mut cur = (0.0, 0.0);
    let add = |p: (f64, f64), bbox: &mut BBox| bbox.add(f(p.0), f(p.1), f(p.0), f(p.1));
    for (c, n) in cmds {
        match (c, n.as_slice()) {
            ('M' | 'L', [x, y, ..]) => {
                cur = (*x, *y);
                add(cur, bbox);
            }
            ('Q', [cx, cy, x, y, ..]) => {
                let (p0, p1, p2) = (cur, (*cx, *cy), (*x, *y));
                for axis in 0..2 {
                    let g = |p: (f64, f64)| if axis == 0 { p.0 } else { p.1 };
                    let den = g(p0) - 2.0 * g(p1) + g(p2);
                    if den != 0.0 {
                        let t = (g(p0) - g(p1)) / den;
                        if t > 0.0 && t < 1.0 {
                            let u = 1.0 - t;
                            let pt = (
                                u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
                                u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
                            );
                            add(pt, bbox);
                        }
                    }
                }
                cur = p2;
                add(cur, bbox);
            }
            ('A', [rx, _, _, _, _, x, y, ..]) => {
                // A hop: half a circle over the segment's middle.
                let mid = ((cur.0 + x) / 2.0, (cur.1 + y) / 2.0);
                bbox.add(f(mid.0 - rx), f(mid.1 - rx), f(mid.0 + rx), f(mid.1 + rx));
                cur = (*x, *y);
                add(cur, bbox);
            }
            _ => {}
        }
    }
}

/// `generateDashArray(len, 0, 0)` for a dashed edge.
fn dashed_array(len: f64) -> String {
    let pairs = (len / 4.0).floor().max(0.0) as usize;
    let middle = vec!["2 2"; pairs].join(" ");
    format!("0 0 {middle} 0")
}

/// Writes an ELK-laid-out state diagram.
pub(super) fn emit_elk(
    chart: &State,
    text: &[NodeText],
    labels: &[EdgeLabel],
    notes: &[Vec<Text>],
    laid: &Laid,
    options: &RenderOptions,
) -> String {
    emit_with(chart, options, |ctx, inner| {
        let mut bbox = BBox(
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            HdBox::default(),
        );
        let hd = ctx.look == "handDrawn";
        let data = &laid.data;
        let by_id = |id: &str| data.nodes.iter().rev().find(|n| n.id == id);
        inner.push_str(r#"<g class="root"><g class="clusters">"#);
        clusters(chart, text, laid, ctx, inner, &mut bbox);
        inner.push_str(r#"</g><g class="edges edgePaths">"#);
        let edges = edge_paths(chart, laid, ctx);
        for e in &edges {
            match e.routed.and_then(|k| laid.routed.as_ref()?[k].as_ref()) {
                Some(r) => r
                    .drawn_points()
                    .for_each(|p| bbox.add(f(p.x), f(p.y), f(p.x), f(p.y))),
                None => path_bbox(&e.d, &mut bbox),
            }
        }
        // applyElkLineJumps, on the painted paths.
        let rendered: Vec<RenderedEdgePath> = edges
            .iter()
            .map(|e| RenderedEdgePath {
                id: e.id.clone(),
                data_points: Some(e.points.clone()),
                d: e.d.clone(),
                style: e.style.clone(),
            })
            .collect();
        let mut edges = edges;
        let hops = if laid.grid_paint.is_some() {
            crate::elk::mermaid::line_hops::apply_grid_line_jumps(data, &rendered)
        } else {
            apply_elk_line_jumps(data, &rendered)
        };
        for rw in hops {
            let e = &mut edges[rw.path];
            e.d = rw.d;
            if let Some((s, end)) = rw.dasharray {
                let len = f64::from(if e.routed.is_some() {
                    total_length(&e.d)
                } else {
                    chromium_length(&e.d)
                });
                e.style = rewrite_dasharray_style(&e.style, len, s, end);
            }
            path_bbox(&e.d, &mut bbox);
        }
        bbox.4.group = 1;
        for e in &mut edges {
            if hd {
                // `rc.path(linePath, { roughness: 0.3, seed })`.
                let (d, b) = super::hand_drawn::edge_path(ctx, &e.d);
                e.d = d;
                e.hd = true;
                bbox.add_hd(b);
            }
            inner.push_str(&e.svg());
        }
        bbox.4.group = 2;
        inner.push_str(r#"</g><g class="edgeLabels">"#);
        for edge in &data.edges {
            let Some(EdgeItem::Transition(t)) = laid.edge_items.get(&edge.id).copied() else {
                continue;
            };
            let label = &labels[t];
            if label.segments.is_empty() || edge.label_node_id.is_some() {
                continue;
            }
            let (x, y) = (edge.x.unwrap_or(0.0), edge.y.unwrap_or(0.0));
            let (w, h) = (label.width, label.height);
            bbox.add_center(x, y, w, h);
            bbox.add_hd(Some(
                super::hand_drawn::label_box(-w / 2.0, -h / 2.0, w, h)
                    .translate(x as f32, y as f32),
            ));
            let _ = write!(
                inner,
                r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{}" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" class="labelBkg" style="{}"><span class="edgeLabel"><p>{}</p></span></div></foreignObject></g></g>"#,
                js_num(x),
                js_num(y),
                attr(&edge.id),
                js_num(-w / 2.0),
                js_num(-h / 2.0),
                js_num(w),
                js_num(h),
                if label.wrapped {
                    "display: table; white-space: break-spaces; line-height: 1.5; max-width: 200px; text-align: center; width: 200px;"
                } else {
                    "display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 200px; text-align: center;"
                },
                label
                    .segments
                    .iter()
                    .map(|s| html_text(s))
                    .collect::<Vec<_>>()
                    .join("<br>")
            );
        }
        inner.push_str(r#"</g><g class="nodes">"#);
        bbox.4.group = 3;
        for id in &laid.leaves {
            let (Some(node), Some(item)) = (by_id(id), laid.items.get(id)) else {
                continue;
            };
            let c = Point {
                x: node.x.unwrap_or(0.0),
                y: node.y.unwrap_or(0.0),
            };
            let (w, h) = laid
                .sizes
                .get(id)
                .copied()
                .unwrap_or((node.width.unwrap_or(0.0), node.height.unwrap_or(0.0)));
            let rect = Rect {
                x: c.x - w / 2.0,
                y: c.y - h / 2.0,
                w,
                h,
            };
            match *item {
                Item::State(i) => {
                    let state = &chart.nodes[i];
                    node_bbox(state.kind, c, w, h, &mut bbox);
                    let hd_leaf = laid.hd.get(id);
                    if let Some(l) = hd_leaf {
                        bbox.add_hd(l.bbox.map(|b| b.translate(c.x as f32, c.y as f32)));
                    }
                    leaf(inner, ctx, state, &text[i], c, rect, hd_leaf);
                }
                Item::Note { node: i, note: j } => {
                    bbox.add_center(c.x, c.y, w, h);
                    let dom = laid.dom_ids.get(id).cloned().unwrap_or_default();
                    let hd_leaf = laid.hd.get(id);
                    if let Some(l) = hd_leaf {
                        bbox.add_hd(l.bbox.map(|b| b.translate(c.x as f32, c.y as f32)));
                    }
                    note(inner, ctx, &dom, &notes[i][j], c, w, h, hd_leaf);
                }
                Item::NoteGroup { .. } => {}
            }
        }
        // grid: the label helper nodes, after the states.
        for edge in &data.edges {
            let Some(EdgeItem::Transition(t)) = laid.edge_items.get(&edge.id).copied() else {
                continue;
            };
            let label = &labels[t];
            let Some(node) = edge.label_node_id.as_deref().and_then(by_id) else {
                continue;
            };
            if label.segments.is_empty() {
                continue;
            }
            let (x, y) = (node.x.unwrap_or(0.0), node.y.unwrap_or(0.0));
            let (w, h) = (label.width, label.height);
            bbox.add_center(x, y, w, h);
            let _ = write!(
                inner,
                r#"<g class="label edgeLabel" id="{}" transform="translate({}, {})"><rect width="0.1" height="0.1"></rect><g class="label" style="" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="{}"><span class="nodeLabel"><p>{}</p></span></div></foreignObject></g></g>"#,
                attr(&node.id),
                js_num(x),
                js_num(y),
                js_num(-w / 2.0),
                js_num(-h / 2.0),
                js_num(w),
                js_num(h),
                if label.wrapped {
                    "display: table; white-space: break-spaces; line-height: 1.5; max-width: 120px; text-align: center; width: 120px;"
                } else {
                    "display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 120px; text-align: center;"
                },
                label
                    .segments
                    .iter()
                    .map(|s| html_text(s))
                    .collect::<Vec<_>>()
                    .join("<br>")
            );
        }
        inner.push_str("</g></g>");
        if let Some(r) = bbox.hd_root().filter(|_| hd) {
            let (x0, y0, w, h) = r.to_f64();
            return (x0, y0, x0 + w, y0 + h);
        }
        // getBBox works in single precision.
        let (x0, y0) = (bbox.0, bbox.1);
        let (w, h) = (f(bbox.2 - x0), f(bbox.3 - y0));
        (x0, y0, x0 + w, y0 + h)
    })
}

/// The bounding box of a leaf state's drawing.
fn node_bbox(kind: StateKind, c: Point, w: f64, h: f64, bbox: &mut BBox) {
    match kind {
        StateKind::Start => bbox.add_center(c.x, c.y, 14.0, 14.0),
        StateKind::End => bbox.add_local(c.x, c.y, -7.0, -7.0, 14.013_293_266_296_387, 14.0),
        _ => bbox.add_center(c.x, c.y, w, h),
    }
}

fn leaf(
    out: &mut String,
    ctx: &Ctx,
    node: &super::Node,
    text: &NodeText,
    c: Point,
    rect: Rect,
    hd: Option<&HdLeaf>,
) {
    let draw = |out: &mut String| match hd {
        Some(l) => hd_state_node(out, ctx, node, text, c, rect, l),
        None => state_node(out, ctx, node, text, c, rect),
    };
    // `sanitizeUrl`: script-like schemes become `about:blank`, other links
    // stay as written.
    let link = node.link.as_deref().and_then(|l| {
        crate::flowchart::format_url(l).map(|f| {
            if f == "about:blank" {
                f
            } else {
                l.trim().to_string()
            }
        })
    });
    let Some(url) = &link else {
        draw(out);
        return;
    };
    let _ = write!(out, r#"<a xlink:href="{}""#, attr(url));
    if let Some(tip) = &node.tooltip {
        let _ = write!(out, r#" title="{}""#, attr(tip));
    }
    out.push('>');
    let mut node_svg = String::new();
    draw(&mut node_svg);
    if let Some(tip) = &node.tooltip {
        // The tooltip also lands on the node group, last.
        if let Some(end) = node_svg.find('>') {
            node_svg.insert_str(end, &format!(r#" title="{}""#, attr(tip)));
        }
    }
    out.push_str(&node_svg);
    out.push_str("</a>");
}

/// A leaf state in the hand-drawn look.
fn hd_state_node(
    out: &mut String,
    ctx: &Ctx,
    node: &super::Node,
    text: &NodeText,
    c: Point,
    rect: Rect,
    l: &HdLeaf,
) {
    let id = ctx.id;
    let terminal = matches!(node.kind, StateKind::Start | StateKind::End);
    let class = if terminal {
        "node default".to_string()
    } else {
        format!("rough-node {} statediagram-state", node.classes.join(" "))
    };
    let _ = write!(
        out,
        r#"<g class="{class}" id="{}" data-look="handDrawn" transform="translate({}, {})">"#,
        super::emit::dom_id(id, node, ""),
        js_num(c.x),
        js_num(c.y)
    );
    out.push_str(&l.svg);
    if node.kind == StateKind::Normal {
        let label_w = (rect.w - 16.0).max(0.0);
        out.push_str(&node_label(
            &text.title,
            label_w,
            text.title.height,
            120.0,
            120.0,
        ));
    }
    out.push_str("</g>");
}

/// The `note` shape: a roughjs rectangle and its label.
#[allow(clippy::too_many_arguments)]
fn note(
    out: &mut String,
    ctx: &Ctx,
    dom: &str,
    text: &Text,
    c: Point,
    w: f64,
    h: f64,
    hd: Option<&HdLeaf>,
) {
    let id = ctx.id;
    let look = ctx.look;
    if let Some(l) = hd {
        let _ = write!(
            out,
            r#"<g class="rough-node statediagram-note" id="{id}-{}" data-look="{look}" transform="translate({}, {})">{}"#,
            attr(dom),
            js_num(c.x),
            js_num(c.y),
            l.svg
        );
        out.push_str(
            &node_label(text, text.width, text.height, 120.0, 120.0).replacen(
                r#"<g class="label""#,
                r#"<g class="label noteLabel""#,
                1,
            ),
        );
        out.push_str("</g>");
        return;
    }
    let (x, y) = (-w / 2.0, -h / 2.0);
    let (fill_d, outline_d) = rough_rect(ctx, x, y, w, h);
    let _ = write!(
        out,
        r#"<g class="node statediagram-note" id="{id}-{}" data-look="{look}" transform="translate({}, {})"><g class="basic label-container outer-path"><path d="{}" stroke="none" stroke-width="0" fill="{}" style=""></path><path d="{}" stroke="{}" stroke-width="1.3" fill="none" stroke-dasharray="0 0" style=""></path></g>"#,
        attr(dom),
        js_num(c.x),
        js_num(c.y),
        fill_d,
        ctx.theme.s("noteBkgColor"),
        outline_d,
        ctx.theme.s("noteBorderColor"),
    );
    out.push_str(
        &node_label(text, text.width, text.height, 120.0, 120.0).replacen(
            r#"<g class="label""#,
            r#"<g class="label noteLabel""#,
            1,
        ),
    );
    out.push_str("</g>");
}

fn clusters(
    chart: &State,
    text: &[NodeText],
    laid: &Laid,
    ctx: &Ctx,
    out: &mut String,
    bbox: &mut BBox,
) {
    let id = ctx.id;
    let look = ctx.look;
    // Color themes give each composite a color slot in turn; its regions
    // share it. Nesting levels alternate the `-alt` cluster class.
    let color_theme = matches!(ctx.theme.name.as_str(), "redux-color" | "redux-dark-color");
    let mut colors: Vec<Option<usize>> = vec![None; chart.nodes.len()];
    let mut slot = 0;
    for (i, node) in chart.nodes.iter().enumerate() {
        colors[i] = match node.kind {
            StateKind::Composite if color_theme => {
                slot += 1;
                Some(slot - 1)
            }
            StateKind::Concurrent => node.parent.and_then(|p| colors.get(p).copied().flatten()),
            _ => None,
        };
    }
    for node in laid.data.nodes.iter().filter(|n| n.is_group) {
        let Some(item) = laid.items.get(&node.id) else {
            continue;
        };
        let (cx, cy) = (node.x.unwrap_or(0.0), node.y.unwrap_or(0.0));
        let (w, h) = (node.width.unwrap_or(0.0), node.height.unwrap_or(0.0));
        match *item {
            Item::NoteGroup { .. } => {
                let (x, y) = (cx - w / 2.0, cy - h / 2.0);
                bbox.add_rect(x, y, w, h);
                bbox.add_hd(Some(RectF::from_f64((x, y, w, h))));
                let dom = laid.dom_ids.get(&node.id).cloned().unwrap_or_default();
                let _ = write!(
                    out,
                    r#"<g class="note-cluster" id="{id}-{}"><rect x="{}" y="{}" width="{}" height="{}" fill="none"></rect></g>"#,
                    attr(&dom),
                    js_num(x),
                    js_num(y),
                    js_num(w),
                    js_num(h)
                );
            }
            Item::State(i) => {
                let state = &chart.nodes[i];
                let color = colors[i]
                    .filter(|_| state.classes.is_empty())
                    .map(|c| format!(r#" data-color-id="color-{c}""#))
                    .unwrap_or_default();
                let mut depth = 0;
                let mut up = state.parent;
                while let Some(p) = up {
                    depth += 1;
                    up = chart.nodes.get(p).and_then(|n| n.parent);
                    if depth > chart.nodes.len() {
                        break;
                    }
                }
                let alt = if depth % 2 == 1 {
                    " statediagram-cluster-alt"
                } else {
                    ""
                };
                let dom = super::emit::dom_id(id, state, "");
                if state.kind == StateKind::Concurrent {
                    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
                    bbox.add_rect(x, y, w, h);
                    if look == "handDrawn" {
                        let (svg, b) = super::hand_drawn::divider_frame(ctx, (x, y, w, h));
                        bbox.add_hd(b);
                        let _ = write!(
                            out,
                            r#"<g class="statediagram-state statediagram-cluster{alt}" id="{dom}" data-look="{look}"{color}>{svg}<g></g></g>"#
                        );
                        continue;
                    }
                    let _ = write!(
                        out,
                        r#"<g class="statediagram-state statediagram-cluster{alt}" id="{dom}" data-look="{look}"{color}><g><rect class="divider" x="{}" y="{}" width="{}" height="{}" data-look="{look}"></rect></g></g>"#,
                        js_num(x),
                        js_num(y),
                        js_num(w),
                        js_num(h)
                    );
                    continue;
                }
                // roundedWithTitle
                let t = &text[i].title;
                let padding = node.padding.unwrap_or(0.0);
                let width = if w <= t.width + padding {
                    t.width + padding
                } else {
                    w
                };
                let x = cx - width / 2.0;
                let y = cy - h / 2.0;
                let inner_y = cy - h / 2.0 + t.height + 2.0;
                let inner_h = h - t.height - 6.0;
                bbox.add_rect(x, y, width, h);
                if look == "handDrawn" {
                    let (outer, inner_g, bo, bi) = super::hand_drawn::composite_frames(
                        ctx,
                        (x, y, width, h),
                        (inner_y, inner_h),
                        !alt.is_empty(),
                    );
                    let (lx, ly) = (cx - t.width / 2.0, y + 1.0);
                    bbox.add_hd(bo);
                    bbox.add_hd(Some(super::hand_drawn::label_box(
                        lx, ly, t.width, t.height,
                    )));
                    bbox.add_hd(bi);
                    let _ = write!(
                        out,
                        r#"<g class="{}statediagram-state statediagram-cluster{alt}" id="{dom}" data-id="{}" data-look="{look}"{color}>{outer}<g></g><g class="cluster-label" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5;"><span class="nodeLabel">{}</span></div></foreignObject></g><rect></rect>{inner_g}</g>"#,
                        state
                            .classes
                            .iter()
                            .map(|c| format!("{c} "))
                            .collect::<String>(),
                        attr(&state.id),
                        js_num(lx),
                        js_num(ly),
                        js_num(t.width),
                        js_num(t.height),
                        label_html(&t.lines),
                    );
                    continue;
                }
                let _ = write!(
                    out,
                    r#"<g class="{}statediagram-state statediagram-cluster{alt}" id="{dom}" data-id="{}" data-look="{look}"{color}><g><rect class="outer" x="{}" y="{}" width="{}" height="{}" data-look="{look}"></rect></g><g class="cluster-label" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5;"><span class="nodeLabel">{}</span></div></foreignObject></g><rect class="inner" x="{}" y="{}" width="{}" height="{}"></rect></g>"#,
                    state
                        .classes
                        .iter()
                        .map(|c| format!("{c} "))
                        .collect::<String>(),
                    attr(&state.id),
                    js_num(x),
                    js_num(y),
                    js_num(width),
                    js_num(h),
                    js_num(cx - t.width / 2.0),
                    js_num(y + 1.0),
                    js_num(t.width),
                    js_num(t.height),
                    label_html(&t.lines),
                    js_num(x),
                    js_num(inner_y),
                    js_num(width),
                    js_num(inner_h)
                );
            }
            Item::Note { .. } => {}
        }
    }
}

/// A painted edge path.
struct EdgePath {
    id: String,
    points: Vec<P>,
    d: String,
    style: String,
    class: &'static str,
    marker: Option<String>,
    look: String,
    dom_id: String,
    /// `layered`: the index of its routed edge.
    routed: Option<usize>,
    /// `layered`: `data-points`, before base64.
    routed_points: Option<String>,
    /// Drawn by rough.js (the hand-drawn look).
    hd: bool,
}

impl EdgePath {
    fn points_attr(&self) -> String {
        match self.routed_points.as_deref() {
            Some(json) => crate::elk::base64(json.as_bytes()),
            None => points_attr(
                &self
                    .points
                    .iter()
                    .map(|p| Point { x: p.x, y: p.y })
                    .collect::<Vec<_>>(),
            ),
        }
    }

    fn svg(&self) -> String {
        if self.hd {
            let class = self
                .class
                .replacen(" transition", " transition transition", 1);
            let mut s = format!(
                r##"<path d="{}" stroke="#000" stroke-width="1" fill="none" id="{}" class="{class}" style=";fill:none" data-edge="true" data-et="edge" data-id="{}" data-points="{}" data-look="handDrawn""##,
                self.d,
                attr(&self.dom_id),
                attr(&self.id),
                self.points_attr(),
            );
            if let Some(m) = &self.marker {
                let _ = write!(s, r#" marker-end="url(#{m})""#);
            }
            s.push_str("></path>");
            return s;
        }
        let mut s = format!(
            r#"<path d="{}" id="{}" class="{}" style="{}" data-edge="true" data-et="edge" data-id="{}" data-points="{}" data-look="{}""#,
            self.d,
            attr(&self.dom_id),
            self.class,
            self.style,
            attr(&self.id),
            self.points_attr(),
            self.look
        );
        if let Some(m) = &self.marker {
            let _ = write!(s, r#" marker-end="url(#{m})""#);
        }
        s.push_str("></path>");
        s
    }
}

fn edge_paths(chart: &State, laid: &Laid, ctx: &Ctx) -> Vec<EdgePath> {
    let id = ctx.id;
    let look = ctx.look;
    let _ = chart;
    let mut out = Vec::new();
    for (k, edge) in laid.data.edges.iter().enumerate() {
        let Some(item) = laid.edge_items.get(&edge.id).copied() else {
            continue;
        };
        let painted = laid
            .grid_paint
            .as_ref()
            .map(|g| g.get(k).and_then(Option::as_ref));
        let points = match painted {
            Some(p) => p.map(|p| p.points.clone()),
            None => edge.points.clone(),
        };
        let Some(points) = points.filter(|p| p.len() >= 2) else {
            continue;
        };
        let routed = laid.routed.as_ref().and_then(|r| r[k].as_ref());
        let rounded = edge.curve.as_deref() != Some("linear");
        let note = matches!(item, EdgeItem::Note { .. });
        let drawn = apply_marker_offsets(
            &points,
            edge.arrow_type_start.as_deref(),
            edge.arrow_type_end.as_deref(),
        );
        let d = if let Some(Some(p)) = painted {
            p.d.clone()
        } else if let Some(r) = routed {
            r.path.d.clone()
        } else if rounded {
            rounded_path(&drawn, 5.0)
        } else {
            linear_path(
                &points,
                edge.arrow_type_start.as_deref(),
                edge.arrow_type_end.as_deref(),
            )
        };
        let len = f64::from(if routed.is_some() {
            total_length(&d)
        } else {
            chromium_length(&d)
        });
        let style = if look == "neo" {
            let dash = if note {
                dashed_array(len)
            } else {
                format!("0 0 {} 0", js_num(len))
            };
            format!("stroke-dasharray: {dash}; stroke-dashoffset: 0;fill:none;;;fill:none")
        } else {
            "fill:none;;;fill:none".to_string()
        };
        let marker = (!note).then(|| {
            if look == "neo" {
                format!("{id}_stateDiagram-barbEnd-margin")
            } else {
                format!("{id}_stateDiagram-barbEnd")
            }
        });
        out.push(EdgePath {
            id: edge.id.clone(),
            points,
            d,
            style,
            class: if note {
                "edge-thickness-normal edge-pattern-dashed transition note-edge"
            } else {
                "edge-thickness-normal edge-pattern-solid transition"
            },
            marker,
            look: look.to_string(),
            dom_id: format!("{id}-{}", edge.id),
            routed: routed.map(|_| k),
            routed_points: routed.map(|r| crate::layered::route_path::points_json(&r.route)),
            hd: false,
        });
    }
    out
}
