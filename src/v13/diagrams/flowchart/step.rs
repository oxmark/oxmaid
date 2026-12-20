//! Step-by-step flow animation (v12.3.0, D948): `render/step.ts`.
//!
//! The travelling dot, the active highlight, and the optional `flowchart.stepNumbers` badges
//! placed from layout geometry alone.

use std::collections::HashMap;

use super::parser::FlowModel;
use super::prepare::{section, EdgeView, Prepared};
use super::render::{compute_edge_path, inset_route_points};
use crate::fdlibm::hypot;
use crate::v13::core::config::Value;
use crate::v13::core::layout::types::{LayoutModel, RoutePoint};
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{js_number, to_fixed};
use crate::v13::core::svg::style::{js_trim, style_scope};
use crate::v13::core::svg::{translate, Attr, PathBuilder, SvgWriter};
use crate::v13::core::text::{FontKey, Measurer};
use crate::v13::shared::svg::arrowheads::Arrowheads;
use crate::v13::shared::svg::route::EdgePath;

const STEP_DURATION_DEFAULT: f64 = 1.0;
const STEP_HIGHLIGHT_WIDTH: f64 = 4.0;
const STEP_HIGHLIGHT_OPACITY: f64 = 0.6;
const STEP_DOT_RADIUS: f64 = 4.0;
const STEP_BADGE_RADIUS: f64 = 9.0;
pub(crate) const STEP_BADGE_FONT_SIZE: f64 = 11.0;
const STEP_BADGE_TEXT_PAD: f64 = 2.5;
const STEP_BADGE_PILL_PAD: f64 = 4.0;
const STEP_BADGE_GAP: f64 = 2.0;
const STEP_BADGE_OFFSETS: [f64; 4] = [14.0, 24.0, 34.0, 44.0];
const STEP_ARROWHEAD_LENGTH: f64 = 12.0;
const STEP_ARROWHEAD_HALF_WIDTH: f64 = 6.0;
const STEP_TANGENT_STEP: f64 = 0.01;
const STEP_BADGE_FRACTIONS: [f64; 9] = [0.25, 0.35, 0.15, 0.65, 0.75, 0.5, 0.85, 0.1, 0.9];
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

fn safe_step(s: Option<f64>) -> Option<f64> {
    s.filter(|s| *s > 0.0 && s.fract() == 0.0 && *s <= MAX_SAFE)
}

/// `hasEdgeStep`: the edge's step when it draws step marks.
pub(crate) fn edge_step(e: &EdgeView<'_>) -> Option<f64> {
    safe_step(e.edge.ext.step)
}

#[derive(Clone, Copy)]
struct Pt {
    x: f64,
    y: f64,
}

#[derive(Clone, Copy)]
struct Obstacle {
    x: f64,
    y: f64,
    half_width: f64,
    half_height: f64,
}

struct Badge {
    step: f64,
    x: f64,
    y: f64,
    half_width: f64,
    fill: String,
    text: String,
}

/// `prepareSteps` and what the draw reads from it.
pub(crate) struct Steps {
    /// Highest positive step across the model, 0 when no step animation is active.
    pub count: f64,
    duration: f64,
    scope: String,
    paths: Option<HashMap<String, EdgePath>>,
    badges: Vec<Badge>,
}

impl Steps {
    pub(crate) fn new(
        model: &FlowModel,
        layout: &LayoutModel,
        flow: &Prepared<'_>,
        heads: &Arrowheads,
        line: &str,
        ctx: &RenderContext<'_>,
    ) -> Steps {
        let conf = section(ctx.config);
        let count = model
            .edges
            .iter()
            .filter_map(|e| safe_step(e.ext.step))
            .fold(0.0, f64::max);
        let duration = match conf.and_then(|c| c.get("stepDuration")) {
            Some(Value::Num(n)) if n.is_finite() && *n > 0.0 => *n,
            _ => STEP_DURATION_DEFAULT,
        };
        let scope = if count > 0.0 {
            style_scope(ctx.id_prefix)
        } else {
            String::new()
        };
        let numbers = conf
            .and_then(|c| c.get("stepNumbers"))
            .is_some_and(Value::truthy);
        let mut steps = Steps {
            count,
            duration,
            scope,
            paths: None,
            badges: Vec::new(),
        };
        if count > 0.0 && numbers {
            let mut paths = HashMap::new();
            let mut geoms: HashMap<String, Vec<RoutePoint>> = HashMap::new();
            for e in &flow.edges {
                let Some(points) = inset_route_points(layout, flow, e) else {
                    continue;
                };
                if let Some(p) = compute_edge_path(layout, flow, heads, e, Some(points.clone())) {
                    paths.insert(e.id.clone(), p);
                    geoms.insert(e.id.clone(), points);
                }
            }
            steps.badges = place_badges(layout, flow, &paths, &geoms, line, ctx);
            steps.paths = Some(paths);
        }
        steps
    }

    /// Whether the edge paths were worked out before the root opened.
    pub(crate) fn has_paths(&self) -> bool {
        self.paths.is_some()
    }

    pub(crate) fn path(&self, id: &str) -> Option<&EdgePath> {
        self.paths.as_ref().and_then(|p| p.get(id))
    }

    /// `expandViewBoxForBadges`.
    pub(crate) fn expand_view_box(&self, vb: [f64; 4]) -> [f64; 4] {
        if self.badges.is_empty() {
            return vb;
        }
        let [vx, vy, vw, vh] = vb;
        let (mut x0, mut y0, mut x1, mut y1) = (vx, vy, vx + vw, vy + vh);
        for b in &self.badges {
            if b.x - b.half_width < x0 {
                x0 = (b.x - b.half_width).floor();
            }
            if b.y - STEP_BADGE_RADIUS < y0 {
                y0 = (b.y - STEP_BADGE_RADIUS).floor();
            }
            if b.x + b.half_width > x1 {
                x1 = (b.x + b.half_width).ceil();
            }
            if b.y + STEP_BADGE_RADIUS > y1 {
                y1 = (b.y + STEP_BADGE_RADIUS).ceil();
            }
        }
        [x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)]
    }

    /// `drawStepMarks`: the highlight stroke and travelling dot of a step edge.
    pub(crate) fn draw_marks(
        &self,
        w: &mut SvgWriter,
        step: f64,
        d: &str,
        color: &str,
        opacity: Option<&str>,
        stroke_opacity: Option<&str>,
    ) {
        type Keys = Option<(Vec<f64>, Vec<f64>)>;
        let (x0, y0, rel) = relative_path(d);
        let n = self.count.max(step);
        let raw = n * self.duration;
        let dur = if raw.is_finite() && raw > 0.0 { raw } else { n };
        let (motion, op_anim): (Keys, Keys) = if n == 1.0 {
            (None, None)
        } else {
            let t0 = (step - 1.0) / n;
            let t1 = step / n;
            if step == 1.0 {
                (
                    Some((vec![0.0, 1.0, 1.0], vec![0.0, t1, 1.0])),
                    Some((vec![1.0, 0.0], vec![0.0, t1])),
                )
            } else if step == n {
                (
                    Some((vec![0.0, 0.0, 1.0], vec![0.0, t0, 1.0])),
                    Some((vec![0.0, 1.0], vec![0.0, t0])),
                )
            } else {
                (
                    Some((vec![0.0, 0.0, 1.0, 1.0], vec![0.0, t0, t1, 1.0])),
                    Some((vec![0.0, 1.0, 0.0], vec![0.0, t0, t1])),
                )
            }
        };
        let op = parse_opacity(opacity);
        let sop = parse_opacity(stroke_opacity);
        let group = (op.is_some() || sop.is_some()).then(|| op.unwrap_or(1.0) * sop.unwrap_or(1.0));
        if let Some(g) = group {
            w.open("g", &[("opacity", Attr::Num(g))]);
        }
        let dur_s = format_duration(dur);
        let anim = op_anim.as_ref().map(|(values, times)| {
            vec![
                ("attributeName", Attr::Str("opacity")),
                ("values", Attr::Owned(key_list(values))),
                ("keyTimes", Attr::Owned(key_list(times))),
                ("calcMode", Attr::Str("discrete")),
                ("dur", Attr::Str(&dur_s)),
                ("repeatCount", Attr::Str("indefinite")),
            ]
        });
        let hidden = if anim.is_some() {
            Attr::Num(0.0)
        } else {
            Attr::None
        };
        let highlight = [
            ("class", Attr::Str("edge-step-highlight")),
            ("aria-hidden", Attr::Str("true")),
            ("d", Attr::Str(d)),
            ("fill", Attr::Str("none")),
            ("stroke", Attr::Str(color)),
            ("stroke-width", Attr::Num(STEP_HIGHLIGHT_WIDTH)),
            ("stroke-linecap", Attr::Str("round")),
            ("stroke-opacity", Attr::Num(STEP_HIGHLIGHT_OPACITY)),
            ("opacity", hidden.clone()),
            ("pointer-events", Attr::Str("none")),
            ("data-step", Attr::Num(step)),
            ("data-p", Attr::Str(&self.scope)),
        ];
        if let Some(a) = &anim {
            w.open("path", &highlight);
            w.leaf("animate", a);
            w.close();
        } else {
            w.leaf("path", &highlight);
        }
        w.open(
            "circle",
            &[
                ("class", Attr::Str("edge-step-dot")),
                ("aria-hidden", Attr::Str("true")),
                ("cx", Attr::Num(x0)),
                ("cy", Attr::Num(y0)),
                ("r", Attr::Num(STEP_DOT_RADIUS)),
                ("fill", Attr::Str(color)),
                ("stroke", Attr::Str("none")),
                ("opacity", hidden),
                ("data-step", Attr::Num(step)),
                ("data-p", Attr::Str(&self.scope)),
            ],
        );
        let mut motion_attrs: Vec<(&str, Attr<'_>)> = vec![("path", Attr::Str(&rel))];
        if let Some((points, times)) = &motion {
            motion_attrs.push(("keyPoints", Attr::Owned(key_list(points))));
            motion_attrs.push(("keyTimes", Attr::Owned(key_list(times))));
            motion_attrs.push(("calcMode", Attr::Str("linear")));
        }
        motion_attrs.push(("dur", Attr::Str(&dur_s)));
        motion_attrs.push(("repeatCount", Attr::Str("indefinite")));
        w.leaf("animateMotion", &motion_attrs);
        if let Some(a) = &anim {
            w.leaf("animate", a);
        }
        w.close();
        if group.is_some() {
            w.close();
        }
    }

    /// `drawStepBadges`: the badge layer above the nodes.
    pub(crate) fn draw_badges(&self, w: &mut SvgWriter) {
        if self.badges.is_empty() {
            return;
        }
        w.open("g", &[("class", Attr::Str("edge-step-badges"))]);
        for b in &self.badges {
            w.open(
                "g",
                &[
                    ("class", Attr::Str("edge-step-badge")),
                    ("transform", Attr::Owned(translate(b.x, b.y))),
                    ("pointer-events", Attr::Str("none")),
                    ("data-step", Attr::Num(b.step)),
                ],
            );
            if b.half_width <= STEP_BADGE_RADIUS {
                w.leaf(
                    "circle",
                    &[
                        ("r", Attr::Num(STEP_BADGE_RADIUS)),
                        ("fill", Attr::Str(&b.fill)),
                    ],
                );
            } else {
                w.leaf(
                    "rect",
                    &[
                        ("x", Attr::Num(-b.half_width)),
                        ("y", Attr::Num(-STEP_BADGE_RADIUS)),
                        ("width", Attr::Num(b.half_width * 2.0)),
                        ("height", Attr::Num(STEP_BADGE_RADIUS * 2.0)),
                        ("rx", Attr::Num(STEP_BADGE_RADIUS)),
                        ("fill", Attr::Str(&b.fill)),
                    ],
                );
            }
            w.open(
                "text",
                &[
                    ("text-anchor", Attr::Str("middle")),
                    ("dominant-baseline", Attr::Str("central")),
                    ("font-size", Attr::Num(STEP_BADGE_FONT_SIZE)),
                    ("fill", Attr::Str(&b.text)),
                ],
            );
            w.text(&js_number(b.step));
            w.close();
            w.close();
        }
        w.close();
    }
}

/// `formatFixed`.
fn format_fixed(value: f64, digits: usize) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let raw = to_fixed(value, digits);
    if raw.contains('e') {
        return raw;
    }
    let s = if raw.contains('.') {
        raw.trim_end_matches('0').trim_end_matches('.')
    } else {
        raw.as_str()
    };
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.to_string()
    }
}

/// `formatKeyList`.
fn key_list(numbers: &[f64]) -> String {
    let short: Vec<String> = numbers.iter().map(|&n| format_fixed(n, 6)).collect();
    for (i, &n) in numbers.iter().enumerate() {
        let s = &short[i];
        let boundary = (n != 0.0 && s == "0") || (n != 1.0 && s == "1");
        let pair = i > 0 && n != numbers[i - 1] && *s == short[i - 1];
        if boundary || pair {
            return numbers
                .iter()
                .map(|&v| format_fixed(v, 16))
                .collect::<Vec<_>>()
                .join(";");
        }
    }
    short.join(";")
}

/// `formatDuration`.
fn format_duration(value: f64) -> String {
    if value >= 1e21 {
        return js_number(value);
    }
    let s = format_fixed(value, 6);
    if s == "0" {
        format_fixed(value, 16)
    } else {
        s
    }
}

fn parse_opacity(value: Option<&str>) -> Option<f64> {
    let s = js_trim(value?);
    let n = match s.strip_suffix('%') {
        Some(p) => crate::v13::plugins::jsnum::string_to_number(p) / 100.0,
        None => crate::v13::plugins::jsnum::string_to_number(s),
    };
    n.is_finite().then(|| n.clamp(0.0, 1.0))
}

/// The numbers of a path segment (`RE_NUM`).
fn numbers(seg: &str) -> Vec<f64> {
    let b = seg.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let mut j = i;
        if b[j] == b'-' {
            j += 1;
        }
        let d0 = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j == d0 {
            i += 1;
            continue;
        }
        if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
            j += 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
        }
        if j < b.len() && b[j] == b'e' {
            let mut k = j + 1;
            if k < b.len() && (b[k] == b'-' || b[k] == b'+') {
                k += 1;
            }
            let k0 = k;
            while k < b.len() && b[k].is_ascii_digit() {
                k += 1;
            }
            if k > k0 {
                j = k;
            }
        }
        out.push(crate::v13::plugins::jsnum::string_to_number(&seg[start..j]));
        i = j;
    }
    out
}

/// `relativePath`: `d` translated to start at `(0, 0)`, and where it started.
fn relative_path(d: &str) -> (f64, f64, String) {
    let mut segs: Vec<&str> = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in d.char_indices() {
        if matches!(c, 'M' | 'L' | 'C' | 'Q' | 'A' | 'Z') {
            if let Some(s) = start {
                segs.push(&d[s..i]);
            }
            start = Some(i);
        }
    }
    if let Some(s) = start {
        segs.push(&d[s..]);
    }
    let (mut x0, mut y0) = (0.0, 0.0);
    let mut p = PathBuilder::new();
    for (i, seg) in segs.iter().enumerate() {
        let cmd = seg.as_bytes()[0];
        let n = numbers(&seg[1..]);
        if i == 0 && n.len() >= 2 {
            x0 = n[0];
            y0 = n[1];
        }
        let at = |k: usize| n.get(k).copied().unwrap_or(f64::NAN);
        match cmd {
            b'M' => {
                p.move_to(at(0) - x0, at(1) - y0);
            }
            b'L' => {
                p.line_to(at(0) - x0, at(1) - y0);
            }
            b'C' => {
                p.curve_to(
                    at(0) - x0,
                    at(1) - y0,
                    at(2) - x0,
                    at(3) - y0,
                    at(4) - x0,
                    at(5) - y0,
                );
            }
            b'Q' => {
                p.quad_to(at(0) - x0, at(1) - y0, at(2) - x0, at(3) - y0);
            }
            b'A' => {
                p.arc_to(
                    at(0),
                    at(1),
                    at(2),
                    at(3) != 0.0,
                    at(4) != 0.0,
                    at(5) - x0,
                    at(6) - y0,
                );
            }
            _ => {
                p.close();
            }
        }
    }
    (x0, y0, p.done())
}

fn point_along(pts: &[Pt], fraction: f64) -> Option<Pt> {
    match pts.len() {
        0 => return None,
        1 => return Some(pts[0]),
        _ => {}
    }
    let mut lens = Vec::with_capacity(pts.len() - 1);
    let mut total = 0.0;
    for i in 1..pts.len() {
        let len = hypot(pts[i].x - pts[i - 1].x, pts[i].y - pts[i - 1].y);
        lens.push(len);
        total += len;
    }
    let mut rem = total * fraction;
    for (i, &len) in lens.iter().enumerate() {
        if rem <= len && len > 0.0 {
            let ratio = rem / len;
            let (a, b) = (pts[i], pts[i + 1]);
            return Some(Pt {
                x: a.x + (b.x - a.x) * ratio,
                y: a.y + (b.y - a.y) * ratio,
            });
        }
        rem -= len;
    }
    pts.last().copied()
}

fn room_around(p: Pt, half_width: f64, obstacles: &[Obstacle]) -> f64 {
    let mut best = f64::INFINITY;
    for o in obstacles {
        let dx = (p.x - o.x).abs() - o.half_width - half_width;
        let dy = (p.y - o.y).abs() - o.half_height - STEP_BADGE_RADIUS;
        let dist = if dx > 0.0 && dy > 0.0 {
            hypot(dx, dy)
        } else {
            crate::v13::core::svg::escape::js_max(dx, dy)
        };
        if dist < best {
            best = dist;
        }
    }
    best
}

fn beside_path(pts: &[Pt], fraction: f64, offset: f64, out: &mut Vec<Option<Pt>>) {
    let pt = point_along(pts, fraction);
    let before = point_along(pts, (fraction - STEP_TANGENT_STEP).max(0.0));
    let after = point_along(pts, (fraction + STEP_TANGENT_STEP).min(1.0));
    let (Some(pt), Some(before), Some(after)) = (pt, before, after) else {
        return;
    };
    let len = hypot(after.x - before.x, after.y - before.y);
    if len == 0.0 {
        return;
    }
    let nx = -(after.y - before.y) / len;
    let ny = (after.x - before.x) / len;
    out.push(Some(Pt {
        x: pt.x + nx * offset,
        y: pt.y + ny * offset,
    }));
    out.push(Some(Pt {
        x: pt.x - nx * offset,
        y: pt.y - ny * offset,
    }));
}

fn choose_badge_position(pts: &[Pt], half_width: f64, obstacles: &[Obstacle]) -> Option<Pt> {
    let mut candidates: Vec<Option<Pt>> = STEP_BADGE_FRACTIONS
        .iter()
        .map(|&f| point_along(pts, f))
        .collect();
    for off in STEP_BADGE_OFFSETS {
        for f in STEP_BADGE_FRACTIONS {
            beside_path(pts, f, off, &mut candidates);
        }
    }
    let mut best = None;
    let mut best_room = f64::NEG_INFINITY;
    for pt in candidates.into_iter().flatten() {
        if !pt.x.is_finite() || !pt.y.is_finite() {
            continue;
        }
        let room = room_around(pt, half_width, obstacles);
        if room >= STEP_BADGE_GAP {
            return Some(pt);
        }
        if room > best_room {
            best = Some(pt);
            best_room = room;
        }
    }
    if best_room >= 0.0 {
        best
    } else {
        None
    }
}

fn head_obstacle(tip_x: f64, tip_y: f64, dir_x: f64, dir_y: f64) -> Obstacle {
    let half = STEP_ARROWHEAD_LENGTH / 2.0;
    Obstacle {
        x: tip_x - dir_x * half,
        y: tip_y - dir_y * half,
        half_width: dir_x.abs() * half + dir_y.abs() * STEP_ARROWHEAD_HALF_WIDTH,
        half_height: dir_y.abs() * half + dir_x.abs() * STEP_ARROWHEAD_HALF_WIDTH,
    }
}

/// `placeStepBadges`.
fn place_badges(
    layout: &LayoutModel,
    flow: &Prepared<'_>,
    paths: &HashMap<String, EdgePath>,
    geoms: &HashMap<String, Vec<RoutePoint>>,
    line: &str,
    ctx: &RenderContext<'_>,
) -> Vec<Badge> {
    let (px, py) = PX_BUILDER.label_patch;
    let mut obstacles: Vec<Obstacle> = Vec::new();
    for &k in &flow.nodes {
        if let Some(b) = layout.nodes.get(flow.views[k].id) {
            obstacles.push(Obstacle {
                x: b.x,
                y: b.y,
                half_width: b.width / 2.0,
                half_height: b.height / 2.0,
            });
        }
    }
    for e in &flow.edges {
        if let Some(at) = layout.edges.get(&e.id).and_then(|r| r.label) {
            if e.label.width > 0.0 {
                obstacles.push(Obstacle {
                    x: at.x,
                    y: at.y,
                    half_width: (e.label.width + px) / 2.0,
                    half_height: (e.label.height + py) / 2.0,
                });
            }
        }
        let Some(p) = paths.get(&e.id) else { continue };
        if e.start != "none" {
            obstacles.push(head_obstacle(p.sx, p.sy, p.sdx, p.sdy));
        }
        if e.end != "none" {
            obstacles.push(head_obstacle(p.ex, p.ey, p.edx, p.edy));
        }
    }
    let mut badges = Vec::new();
    for e in &flow.edges {
        let Some(step) = e.edge.ext.step.filter(|s| *s > 0.0) else {
            continue;
        };
        let Some(points) = geoms.get(&e.id) else {
            continue;
        };
        let pts: Vec<Pt> = points.iter().map(|p| Pt { x: p.x, y: p.y }).collect();
        let half_width = e.step_badge_half_width.unwrap_or(STEP_BADGE_RADIUS);
        let Some(pos) = choose_badge_position(&pts, half_width, &obstacles) else {
            continue;
        };
        let own = e.style.shape_get("stroke");
        let fill = own.unwrap_or(line).to_string();
        let text = match own {
            None => ctx.theme.color("background"),
            Some(s) => ctx
                .theme
                .ink(s)
                .map_or_else(|| ctx.theme.color("nodeTextColor"), str::to_string),
        };
        badges.push(Badge {
            step,
            x: pos.x,
            y: pos.y,
            half_width,
            fill,
            text,
        });
        obstacles.push(Obstacle {
            x: pos.x,
            y: pos.y,
            half_width,
            half_height: STEP_BADGE_RADIUS,
        });
    }
    badges
}

/// `measureStepBadgeHalfWidth`: a step badge's half-width, measured before layout.
pub(crate) fn measure_step_badge_half_width(
    step: Option<f64>,
    font: Option<&FontKey>,
    measurer: &Measurer,
) -> Option<f64> {
    let font = font?;
    let step = safe_step(step)?;
    let width = measurer.width(&js_number(step), font, 0);
    Some(
        if width + 2.0 * STEP_BADGE_TEXT_PAD <= STEP_BADGE_RADIUS * 2.0 {
            STEP_BADGE_RADIUS
        } else {
            (width / 2.0 + STEP_BADGE_PILL_PAD).ceil()
        },
    )
}
