//! A block's shapes: the outline as data (clipping and classifying against it), the block
//! arrow's polygons, the leaf shapes' sizes and outlines, and their drawing.
//!
//! Ports `src/shapes/{outline,block-arrow,leaf,draw}.ts` of `@mermaid-js/diagram-block`.

// `!(a > b)` keeps JavaScript's reading of NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::v13::core::layout::box_exit::box_exit;
use crate::v13::core::svg::writer::{set_attr, Attrs, OutlineRole, OutlineTag};
use crate::v13::core::svg::{Attr, SvgWriter};
use crate::v13::shared::shapes::basic::{
    CIRCLE, CYLINDER, DIAMOND, DOUBLE_CIRCLE, FRAMED_RECT, HEXAGON, LEAN_LEFT, LEAN_RIGHT, ODD,
    RECT, STADIUM, TRAPEZOID_BOTTOM, TRAPEZOID_TOP,
};
use crate::v13::shared::shapes::kit::{
    cap_ry, cylinder_path, cylinder_rim, draw_poly, frame_lines, ring, rounded_polygon, Barrel,
    Pads, Shape, ShapeSize, TIP_STEPS,
};

/// A point (`Point`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
}

/// `Outline`, in the block's frame about its centre.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Outline {
    Rect {
        width: f64,
        height: f64,
        rx: f64,
    },
    Polygon {
        points: Vec<Point>,
        r: Option<f64>,
        /// The rounded edge points, for `r > 0`.
        rounded: Option<Vec<Point>>,
    },
    Ellipse {
        rx: f64,
        ry: f64,
    },
    Cylinder {
        width: f64,
        height: f64,
        ry: f64,
    },
}

fn to_points(coords: &[f64]) -> Vec<Point> {
    coords
        .chunks_exact(2)
        .map(|c| Point { x: c[0], y: c[1] })
        .collect()
}

fn flat(points: &[Point]) -> Vec<f64> {
    let mut out = Vec::with_capacity(points.len() * 2);
    for p in points {
        out.push(p.x);
        out.push(p.y);
    }
    out
}

fn js_min(a: f64, b: f64) -> f64 {
    crate::v13::core::svg::escape::js_min(a, b)
}

fn js_max(a: f64, b: f64) -> f64 {
    crate::v13::core::svg::escape::js_max(a, b)
}

/// `polyPoints`.
fn poly_points<'p>(points: &'p [Point], rounded: &'p Option<Vec<Point>>) -> &'p [Point] {
    rounded.as_deref().unwrap_or(points)
}

/// `outlineExtent`: `[minX, minY, maxX, maxY]`.
pub(crate) fn outline_extent(o: &Outline) -> [f64; 4] {
    match o {
        Outline::Rect { width, height, .. } | Outline::Cylinder { width, height, .. } => {
            [-width / 2.0, -height / 2.0, width / 2.0, height / 2.0]
        }
        Outline::Ellipse { rx, ry } => [-rx, -ry, *rx, *ry],
        Outline::Polygon { points, .. } => {
            if points.is_empty() {
                return [0.0; 4];
            }
            let mut e = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for p in points {
                e[0] = js_min(e[0], p.x);
                e[1] = js_min(e[1], p.y);
                e[2] = js_max(e[2], p.x);
                e[3] = js_max(e[3], p.y);
            }
            e
        }
    }
}

/// `ellipseExit`.
fn ellipse_exit(rx: f64, ry: f64, cy: f64, dx: f64, dy: f64) -> f64 {
    if rx <= 0.0 || ry <= 0.0 {
        return 0.0;
    }
    let a = (dx / rx).powi(2) + (dy / ry).powi(2);
    let b = (-2.0 * dy * cy) / (ry * ry);
    let c = (cy / ry).powi(2) - 1.0;
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        0.0
    } else {
        js_max(0.0, (-b + disc.sqrt()) / (2.0 * a))
    }
}

/// `polygonExit`.
fn polygon_exit(points: &[Point], dx: f64, dy: f64) -> f64 {
    let mut best = 0.0;
    let n = points.len();
    for i in 0..n {
        let a = points[i];
        let b = points[(i + 1) % n];
        let ex = b.x - a.x;
        let ey = b.y - a.y;
        let den = dx * ey - dy * ex;
        if den == 0.0 {
            continue;
        }
        let t = (a.x * ey - a.y * ex) / den;
        let u = (a.x * dy - a.y * dx) / den;
        if t > best && (0.0..=1.0).contains(&u) {
            best = t;
        }
    }
    best
}

/// `roundedExit`.
fn rounded_exit(w: f64, h: f64, rx: f64, dx: f64, dy: f64) -> f64 {
    let hw = w / 2.0;
    let hh = h / 2.0;
    let t = box_exit(hw, hh, dx, dy);
    let r = js_min(js_min(rx, hw), hh);
    if r <= 0.0 {
        return t;
    }
    let x = (t * dx).abs();
    let y = (t * dy).abs();
    if x <= hw - r || y <= hh - r {
        return t;
    }
    let cx = hw - r;
    let cy = hh - r;
    let ax = dx.abs();
    let ay = dy.abs();
    let b = -2.0 * (ax * cx + ay * cy);
    let c = cx * cx + cy * cy - r * r;
    let disc = b * b - 4.0 * c;
    if disc < 0.0 {
        t
    } else {
        (-b + disc.sqrt()) / 2.0
    }
}

/// `clipOutline`: where the ray from the centre towards (`dx`, `dy`) leaves the outline.
pub(crate) fn clip_outline(o: &Outline, dx: f64, dy: f64) -> Point {
    let len = dx.hypot(dy);
    if !(len > 0.0) {
        return Point::default();
    }
    let ux = dx / len;
    let uy = dy / len;
    let t = match o {
        Outline::Rect { width, height, rx } => rounded_exit(*width, *height, *rx, ux, uy),
        Outline::Ellipse { rx, ry } => ellipse_exit(*rx, *ry, 0.0, ux, uy),
        Outline::Polygon {
            points, rounded, ..
        } => {
            let pts = poly_points(points, rounded);
            if pts.len() >= 3 {
                polygon_exit(pts, ux, uy)
            } else {
                0.0
            }
        }
        Outline::Cylinder { width, height, ry } => {
            let ry = js_min(*ry, height / 2.0);
            let body = box_exit(width / 2.0, height / 2.0 - ry, ux, uy);
            let cap_y = height / 2.0 - ry;
            js_max(
                js_max(body, ellipse_exit(width / 2.0, ry, -cap_y, ux, uy)),
                ellipse_exit(width / 2.0, ry, cap_y, ux, uy),
            )
        }
    };
    if t.is_finite() {
        Point {
            x: t * ux,
            y: t * uy,
        }
    } else {
        Point::default()
    }
}

/// Where a rectangle is against an outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Against {
    Cross,
    In,
    Out,
}

fn point_in_polygon(px: f64, py: f64, pts: &[Point]) -> bool {
    let mut inside = false;
    let n = pts.len();
    let mut j = n - 1;
    for i in 0..n {
        let a = pts[i];
        let b = pts[j];
        if (a.y > py) != (b.y > py) && px < ((b.x - a.x) * (py - a.y)) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn segment_misses_box(a: Point, b: Point, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
    js_max(a.x, b.x) < x0 || js_min(a.x, b.x) > x1 || js_max(a.y, b.y) < y0 || js_min(a.y, b.y) > y1
}

fn axis_enter(a: f64, d: f64, lo: f64, hi: f64) -> f64 {
    if d > 0.0 {
        (lo - a) / d
    } else {
        (hi - a) / d
    }
}

fn axis_exit(a: f64, d: f64, lo: f64, hi: f64) -> f64 {
    if d > 0.0 {
        (hi - a) / d
    } else {
        (lo - a) / d
    }
}

fn axis_open(a: f64, d: f64, lo: f64, hi: f64) -> bool {
    d != 0.0 || (a > lo && a < hi)
}

/// `segmentRectHit`: 0 misses, 1 touches the boundary only, 2 enters the interior.
fn segment_rect_hit(a: Point, b: Point, x0: f64, y0: f64, x1: f64, y1: f64) -> u8 {
    if segment_misses_box(a, b, x0, y0, x1, y1) {
        return 0;
    }
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let t0 = js_max(
        js_max(
            0.0,
            if dx != 0.0 {
                axis_enter(a.x, dx, x0, x1)
            } else {
                0.0
            },
        ),
        if dy != 0.0 {
            axis_enter(a.y, dy, y0, y1)
        } else {
            0.0
        },
    );
    let t1 = js_min(
        js_min(
            1.0,
            if dx != 0.0 {
                axis_exit(a.x, dx, x0, x1)
            } else {
                1.0
            },
        ),
        if dy != 0.0 {
            axis_exit(a.y, dy, y0, y1)
        } else {
            1.0
        },
    );
    if t0 > t1 {
        return 0;
    }
    if t0 < t1 && axis_open(a.x, dx, x0, x1) && axis_open(a.y, dy, y0, y1) {
        2
    } else {
        1
    }
}

fn min_abs(lo: f64, hi: f64) -> f64 {
    if lo > 0.0 {
        lo
    } else if hi < 0.0 {
        -hi
    } else {
        0.0
    }
}

fn is_axis_diamond(a: Point, b: Point, c: Point, d: Point) -> bool {
    a.x == 0.0 && c.x == 0.0 && b.y == 0.0 && d.y == 0.0 && a.y == -c.y && b.x == -d.x
}

const OUTLINE_EPS: f64 = 1e-6;

fn diamond_against(pts: &[Point], x0: f64, y0: f64, x1: f64, y1: f64) -> Option<Against> {
    let [p0, p1, p2, p3] = pts else {
        return None;
    };
    let (hw, hh) = if is_axis_diamond(*p0, *p1, *p2, *p3) {
        (p1.x.abs(), p0.y.abs())
    } else if is_axis_diamond(*p1, *p2, *p3, *p0) {
        (p2.x.abs(), p1.y.abs())
    } else {
        return None;
    };
    if !(hw > 0.0 && hh > 0.0) {
        return Some(Against::Out);
    }
    let lim = 1.0 - OUTLINE_EPS * (1.0 / hw).hypot(1.0 / hh);
    let max_ax = js_max(x0.abs(), x1.abs());
    let max_ay = js_max(y0.abs(), y1.abs());
    if max_ax / hw + max_ay / hh < lim {
        return Some(Against::In);
    }
    Some(if min_abs(x0, x1) / hw + min_abs(y0, y1) / hh >= lim {
        Against::Out
    } else {
        Against::Cross
    })
}

fn polygon_against(pts: &[Point], x0: f64, y0: f64, x1: f64, y1: f64) -> Against {
    if pts.len() < 3 {
        return Against::Out;
    }
    if let Some(d) = diamond_against(pts, x0, y0, x1, y1) {
        return d;
    }
    let ix0 = x0 + OUTLINE_EPS;
    let iy0 = y0 + OUTLINE_EPS;
    let ix1 = x1 - OUTLINE_EPS;
    let iy1 = y1 - OUTLINE_EPS;
    let shrunk = ix0 < ix1 && iy0 < iy1;
    let mut hits_boundary = false;
    let n = pts.len();
    let mut j = n - 1;
    for i in 0..n {
        let a = pts[j];
        let b = pts[i];
        j = i;
        let hit = segment_rect_hit(a, b, x0, y0, x1, y1);
        if hit == 0 {
            continue;
        }
        hits_boundary = true;
        if hit == 2 && (!shrunk || segment_rect_hit(a, b, ix0, iy0, ix1, iy1) == 2) {
            return Against::Cross;
        }
    }
    if !point_in_polygon((x0 + x1) / 2.0, (y0 + y1) / 2.0, pts) {
        return Against::Out;
    }
    if hits_boundary {
        Against::Cross
    } else {
        Against::In
    }
}

#[allow(clippy::too_many_arguments)]
fn rounded_rect_against(
    width: f64,
    height: f64,
    rx: f64,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
) -> Against {
    let hw = width / 2.0;
    let hh = height / 2.0;
    let max_ax = js_max(x0.abs(), x1.abs());
    let max_ay = js_max(y0.abs(), y1.abs());
    let in_hw = hw - OUTLINE_EPS;
    let in_hh = hh - OUTLINE_EPS;
    if min_abs(x0, x1) >= in_hw || min_abs(y0, y1) >= in_hh {
        return Against::Out;
    }
    let plain = || {
        if max_ax < in_hw && max_ay < in_hh {
            Against::In
        } else {
            Against::Cross
        }
    };
    if rx <= 0.0 {
        return plain();
    }
    let rad = js_min(js_min(rx, hw), hh);
    if rad <= OUTLINE_EPS {
        return plain();
    }
    let cx = hw - rad;
    let cy = hh - rad;
    let r2 = (rad - OUTLINE_EPS) * (rad - OUTLINE_EPS);
    let max_qx = js_max(0.0, max_ax - cx);
    let max_qy = js_max(0.0, max_ay - cy);
    if max_qx * max_qx + max_qy * max_qy < r2 {
        return Against::In;
    }
    let min_qx = js_max(0.0, min_abs(x0, x1) - cx);
    let min_qy = js_max(0.0, min_abs(y0, y1) - cy);
    if min_qx * min_qx + min_qy * min_qy >= r2 {
        Against::Out
    } else {
        Against::Cross
    }
}

fn ellipse_against(erx: f64, ery: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> Against {
    let rx = erx - OUTLINE_EPS;
    let ry = ery - OUTLINE_EPS;
    if rx <= 0.0 || ry <= 0.0 {
        return Against::Out;
    }
    let ux = js_max(x0.abs(), x1.abs()) / rx;
    let uy = js_max(y0.abs(), y1.abs()) / ry;
    if ux * ux + uy * uy < 1.0 {
        return Against::In;
    }
    let lx = min_abs(x0, x1) / rx;
    let ly = min_abs(y0, y1) / ry;
    if lx * lx + ly * ly >= 1.0 {
        Against::Out
    } else {
        Against::Cross
    }
}

#[allow(clippy::too_many_arguments)]
fn cylinder_against(
    width: f64,
    height: f64,
    cry: f64,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
) -> Against {
    let hw = width / 2.0;
    let hh = height / 2.0;
    let in_hw = hw - OUTLINE_EPS;
    if in_hw <= 0.0 || hh <= OUTLINE_EPS {
        return Against::Out;
    }
    let max_ax = js_max(x0.abs(), x1.abs());
    let max_ay = js_max(y0.abs(), y1.abs());
    let ry = js_min(cry, hh);
    let cap_y = hh - ry;
    let in_ry = ry - OUTLINE_EPS;
    if in_ry <= 0.0 {
        return if max_ax < in_hw && max_ay < hh - OUTLINE_EPS {
            Against::In
        } else {
            Against::Cross
        };
    }
    let ux = max_ax / in_hw;
    let uy = js_max(0.0, max_ay - cap_y) / in_ry;
    if ux * ux + uy * uy < 1.0 {
        return Against::In;
    }
    let lx = min_abs(x0, x1) / in_hw;
    let ly = js_max(0.0, min_abs(y0, y1) - cap_y) / in_ry;
    if lx * lx + ly * ly >= 1.0 {
        Against::Out
    } else {
        Against::Cross
    }
}

/// `rectAgainstOutline`.
pub(crate) fn rect_against_outline(o: &Outline, x0: f64, y0: f64, x1: f64, y1: f64) -> Against {
    match o {
        Outline::Rect { width, height, rx } => {
            rounded_rect_against(*width, *height, *rx, x0, y0, x1, y1)
        }
        Outline::Ellipse { rx, ry } => ellipse_against(*rx, *ry, x0, y0, x1, y1),
        Outline::Cylinder { width, height, ry } => {
            cylinder_against(*width, *height, *ry, x0, y0, x1, y1)
        }
        Outline::Polygon {
            points, rounded, ..
        } => polygon_against(poly_points(points, rounded), x0, y0, x1, y1),
    }
}

// ---------------------------------------------------------------------------------------------
// The block arrow (`block-arrow.ts`).

const RIGHT: u8 = 1;
const LEFT: u8 = 2;
const UP: u8 = 4;
const DOWN: u8 = 8;

/// `arrowSides`: the sides `directions` point to, as bits.
fn arrow_sides(directions: &[String]) -> u8 {
    let mut out = 0;
    for d in directions {
        out |= match d.as_str() {
            "x" => RIGHT | LEFT,
            "y" => UP | DOWN,
            "right" => RIGHT,
            "left" => LEFT,
            "up" => UP,
            "down" => DOWN,
            _ => 0,
        };
    }
    out
}

/// `ArrowMetrics`.
struct ArrowMetrics {
    height: f64,
    midpoint: f64,
    padding: f64,
    width: f64,
}

/// `arrowMetrics`.
fn arrow_metrics(bw: f64, bh: f64, node_padding: f64, total_width: Option<f64>) -> ArrowMetrics {
    let padding = node_padding / 2.0;
    let height = bh + 4.0 * padding;
    let midpoint = height / 2.0;
    ArrowMetrics {
        height,
        midpoint,
        padding,
        width: total_width.unwrap_or(bw + 2.0 * midpoint + 2.0 * padding),
    }
}

/// `getArrowPoints`'s factories, by the sides' bits.
fn arrow_points(sides: u8, m: &ArrowMetrics) -> Vec<(f64, f64)> {
    let ArrowMetrics {
        height: h,
        midpoint: mid,
        padding: p,
        width: w,
    } = *m;
    match sides {
        15 => vec![
            (0.0, 0.0),
            (mid, 0.0),
            (w / 2.0, 2.0 * p),
            (w - mid, 0.0),
            (w, 0.0),
            (w, -h / 3.0),
            (w + 2.0 * p, -h / 2.0),
            (w, (-2.0 * h) / 3.0),
            (w, -h),
            (w - mid, -h),
            (w / 2.0, -h - 2.0 * p),
            (mid, -h),
            (0.0, -h),
            (0.0, (-2.0 * h) / 3.0),
            (-2.0 * p, -h / 2.0),
            (0.0, -h / 3.0),
        ],
        7 => vec![
            (mid, 0.0),
            (w - mid, 0.0),
            (w, -h / 2.0),
            (w - mid, -h),
            (mid, -h),
            (0.0, -h / 2.0),
        ],
        11 => vec![(0.0, 0.0), (mid, -h), (w - mid, -h), (w, 0.0)],
        13 => vec![(0.0, 0.0), (w, -mid), (w, -h + mid), (0.0, -h)],
        14 => vec![(w, 0.0), (0.0, -mid), (0.0, -h + mid), (w, -h)],
        3 => vec![
            (mid, 0.0),
            (mid, -p),
            (w - mid, -p),
            (w - mid, 0.0),
            (w, -h / 2.0),
            (w - mid, -h),
            (w - mid, -h + p),
            (mid, -h + p),
            (mid, -h),
            (0.0, -h / 2.0),
        ],
        12 => vec![
            (w / 2.0, 0.0),
            (0.0, -p),
            (mid, -p),
            (mid, -h + p),
            (0.0, -h + p),
            (w / 2.0, -h),
            (w, -h + p),
            (w - mid, -h + p),
            (w - mid, -p),
            (w, -p),
        ],
        5 => vec![(0.0, 0.0), (w, -mid), (0.0, -h)],
        9 => vec![(0.0, 0.0), (w, 0.0), (0.0, -h)],
        6 => vec![(w, 0.0), (0.0, -mid), (w, -h)],
        10 => vec![(w, 0.0), (0.0, 0.0), (w, -h)],
        1 => vec![
            (mid, -p),
            (mid, -p),
            (w - mid, -p),
            (w - mid, 0.0),
            (w, -h / 2.0),
            (w - mid, -h),
            (w - mid, -h + p),
            (mid, -h + p),
            (mid, -h + p),
        ],
        2 => vec![
            (mid, 0.0),
            (mid, -p),
            (w - mid, -p),
            (w - mid, -h + p),
            (mid, -h + p),
            (mid, -h),
            (0.0, -h / 2.0),
        ],
        4 => vec![
            (mid, -p),
            (mid, -h + p),
            (0.0, -h + p),
            (w / 2.0, -h),
            (w, -h + p),
            (w - mid, -h + p),
            (w - mid, -p),
        ],
        8 => vec![
            (w / 2.0, 0.0),
            (0.0, -p),
            (mid, -p),
            (mid, -h + p),
            (w - mid, -h + p),
            (w - mid, -p),
            (w, -p),
        ],
        _ => vec![(0.0, 0.0)],
    }
}

/// `blockArrowReach`'s `x` (and `y`): only the four-way arrow reaches past its body.
pub(crate) fn block_arrow_reach(directions: &[String], padding: f64) -> f64 {
    if arrow_sides(directions) != 15 || !(padding > 0.0) {
        0.0
    } else {
        padding
    }
}

/// `blockArrowSize`.
pub(crate) fn block_arrow_size(
    lw: f64,
    lh: f64,
    padding: f64,
    directions: &[String],
) -> (f64, f64) {
    let m = arrow_metrics(lw, lh, padding, None);
    let reach = block_arrow_reach(directions, padding);
    (m.width + 2.0 * reach, m.height + 2.0 * reach)
}

/// `blockArrowPolygon`: the arrow about the block's centre.
pub(crate) fn block_arrow_polygon(
    directions: &[String],
    lw: f64,
    lh: f64,
    padding: f64,
    width: f64,
) -> Vec<Point> {
    let m = arrow_metrics(lw, lh, padding, Some(width));
    arrow_points(arrow_sides(directions), &m)
        .into_iter()
        .map(|(x, y)| Point {
            x: x - width / 2.0,
            y: y + m.height / 2.0,
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Leaf shapes (`leaf.ts`).

/// `LeafShape`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leaf {
    Rect,
    Stadium,
    FrRect,
    Cyl,
    Circle,
    DblCirc,
    Diam,
    Hex,
    Odd,
    LeanR,
    LeanL,
    TrapB,
    TrapT,
}

impl Leaf {
    fn shape(self) -> &'static Shape {
        match self {
            Leaf::Rect => &RECT,
            Leaf::Stadium => &STADIUM,
            Leaf::FrRect => &FRAMED_RECT,
            Leaf::Cyl => &CYLINDER,
            Leaf::Circle => &CIRCLE,
            Leaf::DblCirc => &DOUBLE_CIRCLE,
            Leaf::Diam => &DIAMOND,
            Leaf::Hex => &HEXAGON,
            Leaf::Odd => &ODD,
            Leaf::LeanR => &LEAN_RIGHT,
            Leaf::LeanL => &LEAN_LEFT,
            Leaf::TrapB => &TRAPEZOID_BOTTOM,
            Leaf::TrapT => &TRAPEZOID_TOP,
        }
    }

    /// `keepsSize`.
    pub(crate) fn keeps_size(self) -> bool {
        matches!(self, Leaf::Circle | Leaf::DblCirc | Leaf::Diam)
    }

    /// `leafSize`.
    pub(crate) fn size(self, tw: f64, th: f64, p: &Pads) -> ShapeSize {
        (self.shape().size)(tw, th, p)
    }

    /// `leafOutline`.
    pub(crate) fn outline(self, w: f64, h: f64, p: &Pads, rx: f64) -> Outline {
        match self {
            Leaf::Rect => Outline::Rect {
                width: w,
                height: h,
                rx: js_min(js_min(rx, w / 2.0), h / 2.0),
            },
            Leaf::Stadium => Outline::Rect {
                width: w,
                height: h,
                rx: js_min(h / 2.0, w / 2.0),
            },
            Leaf::FrRect => Outline::Rect {
                width: w,
                height: h,
                rx: 0.0,
            },
            Leaf::Cyl => Outline::Cylinder {
                width: w,
                height: h,
                ry: cap_ry(w),
            },
            Leaf::Circle | Leaf::DblCirc => Outline::Ellipse {
                rx: w / 2.0,
                ry: w / 2.0,
            },
            _ => {
                let coords = self.shape().points.map(|f| f(w, h, p)).unwrap_or_default();
                let points = to_points(&coords);
                let r = if self == Leaf::Diam {
                    p.diamond_r
                } else {
                    None
                };
                match r {
                    Some(r) if r > 0.0 => Outline::Polygon {
                        rounded: Some(to_points(&rounded_polygon(&coords, r, TIP_STEPS))),
                        points,
                        r: Some(r),
                    },
                    _ => Outline::Polygon {
                        points,
                        r: None,
                        rounded: None,
                    },
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Drawing (`draw.ts`).

/// What a block is drawn as (`BlockShape` but `space`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drawn {
    Leaf(Leaf),
    BlockArrow,
    Composite,
}

const CONTAINER: &str = "label-container";
const BLOCK_ARROW: &str = "label-container block-arrow";
const COMPOSITE: &str = "basic cluster composite label-container";

fn barrel_of(width: f64, height: f64, ry: f64) -> Barrel {
    let rx = width / 2.0;
    let ry = js_min(ry, height / 2.0);
    Barrel {
        left: -rx,
        right: rx,
        top: -height / 2.0 + ry,
        bottom: height / 2.0 - ry,
        rx,
        ry,
    }
}

fn spread<'a>(mut base: Attrs<'a>, over: &[(&'a str, Attr<'a>)]) -> Attrs<'a> {
    for (n, v) in over {
        set_attr(&mut base, n, v.clone());
    }
    base
}

fn emit<'a>(w: &mut SvgWriter, tag: OutlineTag, attrs: &[(&'a str, Attr<'a>)], sketched: bool) {
    if sketched {
        w.outline(OutlineRole::Node, tag, attrs);
    } else {
        w.leaf(tag.name(), attrs);
    }
}

/// `emitOutline`.
fn emit_outline<'a>(
    w: &mut SvgWriter,
    o: &Outline,
    cls: &'a str,
    outline: &[(&'a str, Attr<'a>)],
    sketched: bool,
) {
    match o {
        Outline::Rect { width, height, rx } => {
            let attrs = spread(
                vec![
                    ("class", Attr::Str(cls)),
                    ("x", Attr::Num(-width / 2.0)),
                    ("y", Attr::Num(-height / 2.0)),
                    ("width", Attr::Num(*width)),
                    ("height", Attr::Num(*height)),
                    (
                        "rx",
                        if *rx > 0.0 {
                            Attr::Num(*rx)
                        } else {
                            Attr::None
                        },
                    ),
                ],
                outline,
            );
            emit(w, OutlineTag::Rect, &attrs, sketched);
        }
        Outline::Polygon { points, r, .. } => {
            if let (true, Some(r)) = (sketched, r.filter(|&r| r > 0.0)) {
                let attrs = spread(vec![("class", Attr::Str(cls))], outline);
                draw_poly(w, OutlineRole::Node, flat(points), Some(r), &attrs);
                return;
            }
            let attrs = spread(
                vec![
                    ("class", Attr::Str(cls)),
                    ("points", Attr::Points(flat(points))),
                ],
                outline,
            );
            emit(w, OutlineTag::Polygon, &attrs, sketched);
        }
        Outline::Ellipse { rx, .. } => {
            let attrs = spread(
                vec![("class", Attr::Str(cls)), ("r", Attr::Num(*rx))],
                outline,
            );
            emit(w, OutlineTag::Circle, &attrs, sketched);
        }
        Outline::Cylinder { width, height, ry } => {
            let d = cylinder_path(&barrel_of(*width, *height, *ry));
            let attrs = spread(
                vec![("class", Attr::Str(cls)), ("d", Attr::Owned(d))],
                outline,
            );
            emit(w, OutlineTag::Path, &attrs, sketched);
        }
    }
}

fn get<'a>(attrs: &[(&'a str, Attr<'a>)], name: &str) -> Attr<'a> {
    attrs
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v.clone())
        .unwrap_or(Attr::None)
}

/// `drawShape`.
pub(crate) fn draw_shape<'a>(
    w: &mut SvgWriter,
    shape: Drawn,
    o: &Outline,
    outline: &[(&'a str, Attr<'a>)],
    ring_gap: f64,
) {
    let leaf = match shape {
        Drawn::Composite => return emit_outline(w, o, COMPOSITE, outline, false),
        Drawn::BlockArrow => return emit_outline(w, o, BLOCK_ARROW, outline, false),
        Drawn::Leaf(l) => l,
    };
    let line = || {
        vec![
            ("stroke", get(outline, "stroke")),
            ("stroke-width", get(outline, "stroke-width")),
        ]
    };
    if leaf == Leaf::Cyl {
        if let Outline::Cylinder { width, height, ry } = o {
            let barrel = barrel_of(*width, *height, *ry);
            let attrs = spread(
                vec![
                    ("class", Attr::Str(CONTAINER)),
                    ("d", Attr::Owned(cylinder_path(&barrel))),
                ],
                outline,
            );
            w.outline(OutlineRole::Node, OutlineTag::Path, &attrs);
            let mut rim = vec![("d", Attr::Owned(cylinder_rim(&barrel, 0.0)))];
            rim.extend(line());
            rim.push(("fill", Attr::Str("none")));
            w.outline(OutlineRole::Divider, OutlineTag::Path, &rim);
            return;
        }
        return emit_outline(w, o, CONTAINER, outline, true);
    }
    emit_outline(w, o, CONTAINER, outline, true);
    match (leaf, o) {
        (Leaf::FrRect, Outline::Rect { width, height, .. }) => {
            frame_lines(w, *width, *height, &line());
        }
        (Leaf::DblCirc, Outline::Ellipse { rx, .. }) => {
            ring(w, js_max(0.0, rx - ring_gap), &line());
        }
        _ => {}
    }
}
