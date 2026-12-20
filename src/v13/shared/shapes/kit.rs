//! What node shapes are built from: `packages/shared/src/shapes/kit.ts`.
//!
//! The padding a shape is sized with ([`Pads`], `themePads`), the shape definition
//! ([`Shape`]), and the sizers, outline helpers and path builders several shapes share. Every
//! shape draws through `SvgWriter::outline` (D302): the outline as `Node`, inner lines as
//! `Divider`, a filled piece inside a shape as `Part`, small dots as `Mark`.

use crate::fdlibm;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{set_attr, Attr, Attrs, PathBuilder, SvgWriter};
use crate::v13::core::theme::Theme;

/// Attributes as a diagram passes them to a drawer.
pub(crate) type A<'x, 'a> = &'x [(&'a str, Attr<'a>)];

/// `{ ...base, ...a }`: `base` with every attribute of `a` set over it, in place where `base`
/// has the name (as an object spread).
pub(crate) fn spread<'a>(mut base: Attrs<'a>, a: &[(&'a str, Attr<'a>)]) -> Attrs<'a> {
    for (n, v) in a {
        set_attr(&mut base, n, v.clone());
    }
    base
}

/// `{ ...a, name: value }`.
pub(crate) fn with<'a>(a: &[(&'a str, Attr<'a>)], name: &'a str, value: Attr<'a>) -> Attrs<'a> {
    let mut out = a.to_vec();
    set_attr(&mut out, name, value);
    out
}

/// `a[name]`, cloned (`Attr::None` when unset).
pub(crate) fn attr<'a>(a: &[(&'a str, Attr<'a>)], name: &str) -> Attr<'a> {
    a.iter()
        .find(|(n, _)| *n == name)
        .map_or(Attr::None, |(_, v)| v.clone())
}

/// Padding added across (`x`) and down (`y`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct PadXY {
    pub x: f64,
    pub y: f64,
}

/// The frame round the label a shape's outline is drawn about (v12's cloud), `Frame`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    pub w: f64,
    pub h: f64,
}

/// Room around the label (`Pads`, and `FramedPads` with `frame`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Pads {
    /// `nodePaddingX` / `nodePaddingY`, per side.
    pub node: PadXY,
    /// Corner radius of rounded shapes.
    pub r: f64,
    /// The diagram's `padding`.
    pub pad: f64,
    pub stadium: PadXY,
    pub hexagon: PadXY,
    pub hexagon_slant: f64,
    pub subroutine: PadXY,
    pub cylinder: PadXY,
    pub lean: PadXY,
    pub odd: PadXY,
    pub ring_gap: f64,
    pub ring_pad: f64,
    pub circle_pad: f64,
    pub circle_min: f64,
    /// `diamondRadius` (D909); `None` as `undefined`.
    pub diamond_r: Option<f64>,
    /// The frame a shape's size gave (`FramedPads.frame`).
    pub frame: Option<Frame>,
}

/// The smallest `hexagonSlant` drawn.
const MIN_SLANT: f64 = 1.0;

/// `themePads`: the theme's shape padding over the diagram's own `padding`.
pub(crate) fn theme_pads(theme: &Theme, pad: f64) -> Pads {
    let pad_of = |name: &str| theme.padding(name, pad);
    let xy = |shape: &str| PadXY {
        x: pad_of(&format!("{shape}PaddingX")),
        y: pad_of(&format!("{shape}PaddingY")),
    };
    Pads {
        node: xy("node"),
        r: theme.number("radius"),
        pad,
        stadium: xy("stadium"),
        hexagon: xy("hexagon"),
        hexagon_slant: js_max(theme.number("hexagonSlant"), MIN_SLANT),
        subroutine: xy("subroutine"),
        cylinder: xy("cylinder"),
        lean: xy("lean"),
        odd: xy("odd"),
        ring_gap: theme.number("doubleCircleGap"),
        ring_pad: pad_of("doubleCirclePadding"),
        circle_pad: pad_of("circlePadding"),
        circle_min: theme.number("circleMinDiameter"),
        diamond_r: Some(theme.number("diamondRadius")),
        frame: None,
    }
}

/// A shape's size about a label box (`ShapeSize`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ShapeSize {
    pub w: f64,
    pub h: f64,
    /// Shift of the label from the shape's centre.
    pub dy: f64,
    /// Shift of the label sideways; `None` as absent.
    pub dx: Option<f64>,
    /// The frame, for a shape whose box does not fix it.
    pub frame: Option<Frame>,
}

impl ShapeSize {
    pub(crate) fn new(w: f64, h: f64, dy: f64) -> Self {
        Self {
            w,
            h,
            dy,
            dx: None,
            frame: None,
        }
    }
}

/// A shape's size about a label box `tw` × `th`.
pub(crate) type Sizer = fn(f64, f64, &Pads) -> ShapeSize;
/// Draws a `W` × `H` shape centred on the origin: `a` paints its outline, `line` its inner lines.
pub(crate) type Drawer = for<'x, 'a> fn(&mut SvgWriter, f64, f64, A<'x, 'a>, A<'x, 'a>, &Pads);
/// Distance from the box to the outline on a side (0 top, 1 right, 2 bottom, 3 left).
pub(crate) type Inset = fn(f64, f64, u8, f64, &Pads) -> f64;
/// How much of a side edges may spread along.
pub(crate) type Span = fn(f64, f64, bool) -> f64;
/// A straight-sided shape's outline as flat coordinates about its centre.
pub(crate) type Points = fn(f64, f64, &Pads) -> Vec<f64>;
/// The drawn outline as closed polygons.
pub(crate) type Polygons = fn(f64, f64, &Pads) -> Vec<Vec<f64>>;

/// One shape (`Shape`).
#[derive(Clone, Copy)]
pub(crate) struct Shape {
    pub size: Sizer,
    pub draw: Drawer,
    pub inset: Option<Inset>,
    pub span: Option<Span>,
    /// A straight-sided shape's outline as flat coordinates about its centre, clockwise.
    pub points: Option<Points>,
    /// The drawn outline as closed polygons.
    pub outline: Option<Polygons>,
    pub symbol: bool,
    pub no_label: bool,
    pub bare: bool,
    pub plain: bool,
    pub solid: bool,
}

impl std::fmt::Debug for Shape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shape").finish_non_exhaustive()
    }
}

fn no_draw(_: &mut SvgWriter, _: f64, _: f64, _: A<'_, '_>, _: A<'_, '_>, _: &Pads) {}
fn no_size(_: f64, _: f64, _: &Pads) -> ShapeSize {
    ShapeSize::new(0.0, 0.0, 0.0)
}

/// A shape with nothing set, to build the others from with `..BLANK`.
pub(crate) const BLANK: Shape = Shape {
    size: no_size,
    draw: no_draw,
    inset: None,
    span: None,
    points: None,
    outline: None,
    symbol: false,
    no_label: false,
    bare: false,
    plain: false,
    solid: false,
};

impl Shape {
    /// `shape.outline ?? [shape.points]`: the drawn outline, for a shape that has one.
    pub(crate) fn polygons(&self, w: f64, h: f64, p: &Pads) -> Option<Vec<Vec<f64>>> {
        if let Some(o) = self.outline {
            return Some(o(w, h, p));
        }
        self.points.map(|pts| vec![pts(w, h, p)])
    }
}

/// Kept clear at each end of a flat side when edges spread along it.
pub(crate) const CORNER: f64 = 12.0;
/// A framed rectangle's two frame lines stand this far inside its sides.
pub(crate) const FRAME: f64 = 8.0;

/// `NONE`: `{ fill: 'none', stroke: 'none' }`.
pub(crate) fn none_paint() -> Attrs<'static> {
    vec![("fill", Attr::Str("none")), ("stroke", Attr::Str("none"))]
}

/// `flat`.
pub(crate) fn flat(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w }) - 2.0 * CORNER
}

/// `flatAcross(cut)`: the span of a box with its top and bottom corners cut in by `cut`.
pub(crate) fn flat_across(w: f64, h: f64, s: bool, cut: f64) -> f64 {
    (if s { h } else { w - 2.0 * cut }) - 2.0 * CORNER
}

fn axis_extent<P: AsRef<[f64]>>(polygons: &[P], u: usize) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for c in polygons {
        let c = c.as_ref();
        let mut i = u;
        while i < c.len() {
            lo = js_min(lo, c[i]);
            hi = js_max(hi, c[i]);
            i += 2;
        }
    }
    (lo, hi)
}

/// `polygonInset(points)(W, H, side, t, p)`.
pub(crate) fn polygon_inset(c: &[f64], w: f64, h: f64, side: u8, t: f64) -> f64 {
    let (lo, hi) = axis_extent(&[c], (side & 1) as usize);
    polygon_hit(c, w, h, side, js_min(hi, js_max(lo, t)), true)
}

fn polygon_hit(c: &[f64], w: f64, h: f64, side: u8, t: f64, flat_side: bool) -> f64 {
    let u = (side & 1) as usize;
    let far = if side == 1 || side == 2 { 1.0 } else { -1.0 };
    let mut best = f64::INFINITY;
    let n = c.len();
    let mut i = 0;
    while i + 1 < n {
        let j = (i + 2) % n;
        let (a, b) = (c[i + u], c[j + u]);
        if (a - t) * (b - t) > 0.0 || (a == b && !flat_side) {
            i += 2;
            continue;
        }
        let (av, bv) = (c[i + (u ^ 1)], c[j + (u ^ 1)]);
        let v = if a == b {
            far * js_max(far * av, far * bv)
        } else {
            av + ((t - a) / (b - a)) * (bv - av)
        };
        best = js_min(best, (if u == 1 { w } else { h }) / 2.0 - far * v);
        i += 2;
    }
    best
}

/// `outlineInset`: how far the drawn outline is inside its box on `side` at `t`.
pub(crate) fn outline_inset<P: AsRef<[f64]>>(
    polygons: &[P],
    w: f64,
    h: f64,
    side: u8,
    t: f64,
) -> f64 {
    let (lo, hi) = axis_extent(polygons, (side & 1) as usize);
    let at = js_min(hi - 1e-9, js_max(lo + 1e-9, t));
    let mut best = f64::INFINITY;
    for c in polygons {
        best = js_min(best, polygon_hit(c.as_ref(), w, h, side, at, false));
    }
    best
}

/// `ellipsePolygon`: an ellipse as a closed polygon of `n` corners.
pub(crate) fn ellipse_polygon(cx: f64, cy: f64, rx: f64, ry: f64, n: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(2 * n);
    for i in 0..n {
        let a = (2.0 * std::f64::consts::PI * i as f64) / n as f64;
        out.push(cx + rx * fdlibm::cos(a));
        out.push(cy + ry * fdlibm::sin(a));
    }
    out
}

/// `roundedRectPolygon`.
pub(crate) fn rounded_rect_polygon(x: f64, y: f64, w: f64, h: f64, r: f64) -> Vec<f64> {
    use std::f64::consts::PI;
    let k = js_min(js_min(r, w / 2.0), h / 2.0);
    let corners = [
        (x + w - k, y + k, -PI / 2.0),
        (x + w - k, y + h - k, 0.0),
        (x + k, y + h - k, PI / 2.0),
        (x + k, y + k, PI),
    ];
    let mut out = Vec::with_capacity(72);
    for (cx, cy, a0) in corners {
        for i in 0..=8 {
            let a = a0 + (i as f64 * PI) / 16.0;
            out.push(cx + k * fdlibm::cos(a));
            out.push(cy + k * fdlibm::sin(a));
        }
    }
    out
}

/// `circleOutline`: a circle as wide as the box.
pub(crate) fn circle_outline(w: f64, _h: f64, _p: &Pads) -> Vec<Vec<f64>> {
    vec![ellipse_polygon(0.0, 0.0, w / 2.0, w / 2.0, 64)]
}

/// `bulge`.
pub(crate) fn bulge(t: f64, half: f64, depth: f64) -> f64 {
    let k = js_min(1.0, t.abs() / half);
    depth * (1.0 - (1.0 - k * k).sqrt())
}

/// `roundInset`.
pub(crate) fn round_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    if side & 1 != 0 {
        bulge(t, h / 2.0, w / 2.0)
    } else {
        bulge(t, w / 2.0, h / 2.0)
    }
}

/// `roundSpan`.
pub(crate) fn round_span(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w }) * 0.6
}

/// `capRy`: a cylinder's cap radius for its width.
pub(crate) fn cap_ry(w: f64) -> f64 {
    js_min(12.0, js_max(6.0, w / 14.0))
}

/// `queueRx`: a horizontal cylinder's cap radius for its height.
pub(crate) fn queue_rx(h: f64) -> f64 {
    js_min(12.0, h / 4.0)
}

/// `capInset`.
pub(crate) fn cap_inset(w: f64, _h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    if side & 1 != 0 {
        0.0
    } else {
        bulge(t, w / 2.0, cap_ry(w))
    }
}

/// `box`: the label box with the node padding on each side, at least 12 wide.
pub(crate) fn box_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    ShapeSize::new(js_max(tw, 12.0) + 2.0 * p.node.x, th + 2.0 * p.node.y, 0.0)
}

/// `grown(ex, ey, dy, exH)`.
pub(crate) fn grown(tw: f64, th: f64, p: &Pads, ex: f64, ey: f64, dy: f64, ex_h: f64) -> ShapeSize {
    let h = th + 2.0 * p.node.y + ey;
    ShapeSize::new(tw + 2.0 * p.node.x + ex + ex_h * h, h, dy)
}

/// `padded(pick, ex, exH, each)`.
pub(crate) fn padded(tw: f64, th: f64, pad: PadXY, ex: f64, ex_h: f64, each: bool) -> ShapeSize {
    let k = if each { 2.0 } else { 1.0 };
    let h = th + k * pad.y;
    ShapeSize::new(tw + k * pad.x + ex + ex_h * h, h, 0.0)
}

/// `cylinderSize`.
pub(crate) fn cylinder_size(tw: f64, th: f64, pad: PadXY, extra: f64, least: f64) -> ShapeSize {
    let w = js_max(tw + pad.x, least);
    let ry = cap_ry(w);
    ShapeSize::new(w, th + pad.y + 3.0 * ry + extra, ry / 2.0 + extra / 2.0)
}

/// `RectAt`: a rectangle by its top left corner and size, corners rounded by `rx`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RectAt {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rx: Option<f64>,
}

/// `drawRect`.
pub(crate) fn draw_rect(w: &mut SvgWriter, at: RectAt, a: A<'_, '_>) {
    let attrs = spread(
        vec![
            ("x", Attr::Num(at.x)),
            ("y", Attr::Num(at.y)),
            ("width", Attr::Num(at.width)),
            ("height", Attr::Num(at.height)),
            ("rx", at.rx.into()),
        ],
        a,
    );
    w.outline(OutlineRole::Node, OutlineTag::Rect, &attrs);
}

/// `centred`.
pub(crate) fn centred(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, rx: Option<f64>) {
    draw_rect(
        w,
        RectAt {
            x: -ww / 2.0,
            y: -hh / 2.0,
            width: ww,
            height: hh,
            rx,
        },
        a,
    );
}

/// `poly`.
pub(crate) fn poly(w: &mut SvgWriter, points: Vec<f64>, a: A<'_, '_>) {
    let attrs = spread(vec![("points", Attr::Points(points))], a);
    w.outline(OutlineRole::Node, OutlineTag::Polygon, &attrs);
}

type Corner = [f64; 6];

fn rounded_corners(points: &[f64], r: f64) -> Vec<Corner> {
    let n = points.len();
    let mut out = Vec::with_capacity(n / 2);
    let mut i = 0;
    while i + 1 < n {
        let (x, y) = (points[i], points[i + 1]);
        let mut c = [0.0; 6];
        c[2] = x;
        c[3] = y;
        for (slot, j) in [(0usize, (i + n - 2) % n), (4usize, (i + 2) % n)] {
            let (dx, dy) = (points[j] - x, points[j + 1] - y);
            let len = fdlibm::hypot(dx, dy);
            let k = if len > 0.0 {
                js_min(js_max(r, 0.0) / len, 0.5)
            } else {
                0.0
            };
            c[slot] = x + dx * k;
            c[slot + 1] = y + dy * k;
        }
        out.push(c);
        i += 2;
    }
    out
}

/// `roundedPolyPath`.
pub(crate) fn rounded_poly_path(points: &[f64], r: f64) -> String {
    let mut b = PathBuilder::new();
    for (i, [sx, sy, cx, cy, ex, ey]) in rounded_corners(points, r).into_iter().enumerate() {
        if i == 0 {
            b.move_to(sx, sy);
        } else {
            b.line_to(sx, sy);
        }
        b.quad_to(cx, cy, ex, ey);
    }
    b.close().done()
}

/// The straight pieces `roundedPolygon` draws each rounded corner in.
pub(crate) const TIP_STEPS: usize = 4;

/// `roundedPolygon`.
pub(crate) fn rounded_polygon(points: &[f64], r: f64, steps: usize) -> Vec<f64> {
    let mut out = Vec::new();
    for [sx, sy, cx, cy, ex, ey] in rounded_corners(points, r) {
        for i in 0..=steps {
            let u = i as f64 / steps as f64;
            let (a, b, c) = ((1.0 - u) * (1.0 - u), 2.0 * u * (1.0 - u), u * u);
            out.push(a * sx + b * cx + c * ex);
            out.push(a * sy + b * cy + c * ey);
        }
    }
    out
}

/// `drawPoly`: a polygon as `role`, its corners rounded by `r` when above 0.
pub(crate) fn draw_poly(
    w: &mut SvgWriter,
    role: OutlineRole,
    points: Vec<f64>,
    r: Option<f64>,
    a: A<'_, '_>,
) {
    match r {
        Some(r) if r > 0.0 => {
            let attrs = spread(vec![("d", Attr::Owned(rounded_poly_path(&points, r)))], a);
            w.outline(role, OutlineTag::Path, &attrs);
        }
        _ => {
            let attrs = spread(vec![("points", Attr::Points(points))], a);
            w.outline(role, OutlineTag::Polygon, &attrs);
        }
    }
}

/// `drawCircle`.
pub(crate) fn draw_circle(
    w: &mut SvgWriter,
    r: f64,
    a: A<'_, '_>,
    role: OutlineRole,
    cx: Option<f64>,
    cy: Option<f64>,
) {
    let attrs = spread(
        vec![("cx", cx.into()), ("cy", cy.into()), ("r", Attr::Num(r))],
        a,
    );
    w.outline(role, OutlineTag::Circle, &attrs);
}

/// `ring`: a double circle's inner ring.
pub(crate) fn ring(w: &mut SvgWriter, r: f64, line: A<'_, '_>) {
    let a = with(line, "fill", Attr::Str("none"));
    draw_circle(w, r, &a, OutlineRole::Divider, None, None);
}

/// `segments`: line segments as one path's data.
pub(crate) fn segments(coords: &[f64]) -> String {
    let mut b = PathBuilder::new();
    let mut i = 0;
    while i + 3 < coords.len() {
        b.move_to(coords[i], coords[i + 1])
            .line_to(coords[i + 2], coords[i + 3]);
        i += 4;
    }
    b.done()
}

/// `lines`: segments as one `divider`.
pub(crate) fn lines(w: &mut SvgWriter, coords: &[f64], a: A<'_, '_>) {
    let mut attrs = spread(vec![("d", Attr::Owned(segments(coords)))], a);
    set_attr(&mut attrs, "fill", Attr::Str("none"));
    w.outline(OutlineRole::Divider, OutlineTag::Path, &attrs);
}

/// `frameLines`.
pub(crate) fn frame_lines(w: &mut SvgWriter, ww: f64, hh: f64, line: A<'_, '_>) {
    let x = ww / 2.0 - FRAME;
    lines(
        w,
        &[-x, -hh / 2.0, -x, hh / 2.0, x, -hh / 2.0, x, hh / 2.0],
        line,
    );
}

/// `WAVE.depth`.
pub(crate) const WAVE_DEPTH: f64 = 10.0;
/// `WAVE.control`.
pub(crate) const WAVE_CONTROL: f64 = 12.0;

/// `waveDip`.
pub(crate) fn wave_dip(x: f64, half: f64) -> f64 {
    let u = js_min(1.0, x.abs() / half);
    2.0 * WAVE_CONTROL * u * (1.0 - u) * (if x > 0.0 { -1.0 } else { 1.0 })
}

/// A lined shape's rule stands this far inside its left side.
pub(crate) const RULE: f64 = 8.0;

/// `wave`: a rectangle whose bottom is a wave.
pub(crate) fn wave(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>) {
    let x = ww / 2.0;
    let base = hh / 2.0 - WAVE_DEPTH;
    let q = ww / 4.0;
    let d = PathBuilder::new()
        .move_to(-x, -hh / 2.0)
        .line_to(x, -hh / 2.0)
        .line_to(x, base)
        .quad_to(x - q, base - WAVE_CONTROL, 0.0, base)
        .quad_to(-q, base + WAVE_CONTROL, -x, base)
        .close()
        .done();
    let attrs = spread(vec![("d", Attr::Owned(d))], a);
    w.outline(OutlineRole::Node, OutlineTag::Path, &attrs);
}

/// `Barrel`: a cylinder's body between its caps' centres and the caps' radii.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Barrel {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub rx: f64,
    pub ry: f64,
}

/// `cylinderPath`.
pub(crate) fn cylinder_path(b: &Barrel) -> String {
    PathBuilder::new()
        .move_to(b.left, b.top)
        .arc_to(b.rx, b.ry, 0.0, false, true, b.right, b.top)
        .line_to(b.right, b.bottom)
        .arc_to(b.rx, b.ry, 0.0, false, true, b.left, b.bottom)
        .close()
        .done()
}

/// `cylinderRim`.
pub(crate) fn cylinder_rim(b: &Barrel, extra: f64) -> String {
    let mut p = PathBuilder::new();
    p.move_to(b.left, b.top)
        .arc_to(b.rx, b.ry, 0.0, false, false, b.right, b.top);
    if extra != 0.0 && !extra.is_nan() {
        p.move_to(b.left, b.top + extra).arc_to(
            b.rx,
            b.ry,
            0.0,
            false,
            false,
            b.right,
            b.top + extra,
        );
    }
    p.done()
}

/// `queuePath`.
pub(crate) fn queue_path(b: &Barrel) -> String {
    PathBuilder::new()
        .move_to(b.left, b.top)
        .line_to(b.right, b.top)
        .arc_to(b.rx, b.ry, 0.0, false, true, b.right, b.bottom)
        .line_to(b.left, b.bottom)
        .arc_to(b.rx, b.ry, 0.0, false, true, b.left, b.top)
        .close()
        .done()
}

/// `queueRim`.
pub(crate) fn queue_rim(b: &Barrel) -> String {
    PathBuilder::new()
        .move_to(b.right, b.top)
        .arc_to(b.rx, b.ry, 0.0, false, false, b.right, b.bottom)
        .done()
}

const HEAD: f64 = 0.23;
const HEAD_MIN: f64 = 16.0;
const HEAD_MAX: f64 = 80.0;
const OVERLAP: f64 = 0.27;
const BODY: f64 = 0.6;

/// `personHead`.
pub(crate) fn person_head(w: f64) -> f64 {
    js_min(HEAD_MAX, js_max(HEAD_MIN, w * HEAD))
}

/// `personNeck`.
pub(crate) fn person_neck(r: f64) -> f64 {
    2.0 * r - r * OVERLAP
}

/// `personSize`: the figure's height and the label's shift.
pub(crate) fn person_size(w: f64, h: f64) -> (f64, f64) {
    let r = person_head(w);
    let overlap = r * OVERLAP;
    let body = js_max(overlap + h, w * BODY);
    (body + 2.0 * r - overlap, r)
}

/// `personFigure`: the head's radius and the body's top.
pub(crate) fn person_figure(w: f64, h: f64) -> (f64, f64) {
    let r = person_head(w);
    (r, -h / 2.0 + 2.0 * r - r * OVERLAP)
}

/// `towardCentre`.
pub(crate) fn toward_centre<P: AsRef<[f64]>>(px: f64, py: f64, polygons: &[P]) -> f64 {
    let mut best = 1.0;
    for c in polygons {
        let c = c.as_ref();
        if c.len() < 2 {
            continue;
        }
        let mut j = c.len() - 2;
        let mut i = 0;
        while i + 1 < c.len() {
            let (ex, ey) = (c[i] - c[j], c[i + 1] - c[j + 1]);
            let (ax, ay) = (c[j] - px, c[j + 1] - py);
            let den = ey * -px + ex * py;
            if den != 0.0 {
                let s = (ax * ey - ay * ex) / den;
                let u = (ay * px - ax * py) / den;
                if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&u) {
                    best = js_min(best, s);
                }
            }
            j = i;
            i += 2;
        }
    }
    best
}
