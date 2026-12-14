//! A port of rough.js 4.6.6, the sketchy-shape library Mermaid draws node
//! outlines with (`rc.rectangle`, `rc.path`, ...), including in the classic
//! look, where the roughness is 0 but the control points of every stroke
//! still sit at a random point along it.
//!
//! rough.js draws its random numbers from `Math.random` unless the options
//! carry a `seed` (Mermaid's `handDrawnSeed`), in which case it uses a
//! Park-Miller generator restarted for every shape. With a seed, this port
//! gives the same path data as rough.js, operation for operation; without
//! one, a fixed generator stands in for `Math.random`.
//!
//! The order in which random numbers are drawn is part of the output, so
//! the code follows rough.js' evaluation order closely, including its
//! sharing of one generator between an options object and its copies.

// Not every shape is wired to a diagram yet.
#![allow(dead_code)]

mod fill;
mod path;

use std::cell::Cell;
use std::rc::Rc;

use crate::dom::push_js_num;
use crate::jsmath;

pub(crate) use path::points_on_path;

/// A point, as rough.js' `[x, y]`.
pub(crate) type Point = [f64; 2];

/// One drawing operation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    Move(f64, f64),
    /// `bcurveTo`: two control points and the end point.
    Curve([f64; 6]),
    LineTo(f64, f64),
}

/// What an operation set is drawn as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SetKind {
    /// A stroke.
    Path,
    /// A filled area, without stroke.
    FillPath,
    /// Fill strokes (hachures and the like), drawn in the fill color.
    FillSketch,
}

#[derive(Clone, Debug)]
pub(crate) struct OpSet {
    pub(crate) kind: SetKind,
    pub(crate) ops: Vec<Op>,
    /// The `d` of [`OpSet::to_path`], spelled once and shared with the
    /// bounding box, which reads its numbers back as Blink parses them.
    /// Filled on first use, so `ops` must not change afterwards.
    path: std::cell::OnceCell<String>,
}

impl OpSet {
    fn path(ops: Vec<Op>) -> Self {
        OpSet {
            kind: SetKind::Path,
            ops,
            path: Default::default(),
        }
    }

    /// `opsToPath`: the `d` attribute of the set.
    pub(crate) fn to_path(&self) -> String {
        self.d().to_owned()
    }

    /// The path data, spelled on first use.
    pub(crate) fn d(&self) -> &str {
        self.path.get_or_init(|| self.spell())
    }

    fn spell(&self) -> String {
        let mut path = String::with_capacity(self.ops.len() * 64);
        for op in &self.ops {
            match *op {
                Op::Move(x, y) => {
                    path.push('M');
                    push_js_num(&mut path, x);
                    path.push(' ');
                    push_js_num(&mut path, y);
                    path.push(' ');
                }
                Op::Curve(d) => {
                    path.push('C');
                    push_js_num(&mut path, d[0]);
                    path.push(' ');
                    push_js_num(&mut path, d[1]);
                    path.push_str(", ");
                    push_js_num(&mut path, d[2]);
                    path.push(' ');
                    push_js_num(&mut path, d[3]);
                    path.push_str(", ");
                    push_js_num(&mut path, d[4]);
                    path.push(' ');
                    push_js_num(&mut path, d[5]);
                    path.push(' ');
                }
                Op::LineTo(x, y) => {
                    path.push('L');
                    push_js_num(&mut path, x);
                    path.push(' ');
                    push_js_num(&mut path, y);
                    path.push(' ');
                }
            }
        }
        path.truncate(path.trim_end().len());
        path
    }
}

/// The fill patterns of rough.js. Only `hachure` and `solid` are drawn
/// faithfully; the others fall back to `hachure`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FillStyle {
    Hachure,
    Solid,
    CrossHatch,
}

/// The random generator of rough.js' `Random`: Park-Miller with the
/// multiplier 48271, or `Math.random` when the seed is 0.
#[derive(Clone, Copy, Debug)]
struct Random {
    seed: i32,
    /// The stand-in for `Math.random` (xorshift), used with seed 0.
    fallback: u64,
}

impl Random {
    fn new(seed: i32) -> Self {
        Random {
            seed,
            fallback: 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn next(&mut self) -> f64 {
        if self.seed != 0 {
            self.seed = self.seed.wrapping_mul(48271);
            f64::from(self.seed & 0x7fff_ffff) / 2_147_483_648.0
        } else {
            let mut x = self.fallback;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.fallback = x;
            (x >> 11) as f64 / (1u64 << 53) as f64
        }
    }
}

/// rough.js' resolved options (`Options`), with its lazily created
/// `randomizer`, shared by copies made after its creation.
#[derive(Clone, Debug)]
pub(crate) struct Options {
    pub(crate) max_randomness_offset: f64,
    pub(crate) roughness: f64,
    pub(crate) bowing: f64,
    pub(crate) stroke_width: f64,
    pub(crate) curve_tightness: f64,
    pub(crate) curve_fitting: f64,
    pub(crate) curve_step_count: f64,
    pub(crate) fill_style: FillStyle,
    pub(crate) fill_weight: f64,
    pub(crate) hachure_angle: f64,
    pub(crate) hachure_gap: f64,
    pub(crate) seed: i32,
    pub(crate) disable_multi_stroke: bool,
    pub(crate) disable_multi_stroke_fill: bool,
    pub(crate) preserve_vertices: bool,
    pub(crate) fill_shape_roughness_gain: f64,
    /// Whether a fill color is set (`o.fill` truthy and not `none`).
    pub(crate) fill: bool,
    /// Whether the stroke is drawn (`o.stroke !== 'none'`).
    pub(crate) stroke: bool,
    randomizer: Option<Rc<Cell<Random>>>,
}

impl Default for Options {
    /// rough.js' `defaultOptions`, with no fill.
    fn default() -> Self {
        Options {
            max_randomness_offset: 2.0,
            roughness: 1.0,
            bowing: 1.0,
            stroke_width: 1.0,
            curve_tightness: 0.0,
            curve_fitting: 0.95,
            curve_step_count: 9.0,
            fill_style: FillStyle::Hachure,
            fill_weight: -1.0,
            hachure_angle: -41.0,
            hachure_gap: -1.0,
            seed: 0,
            disable_multi_stroke: false,
            disable_multi_stroke_fill: false,
            preserve_vertices: false,
            fill_shape_roughness_gain: 0.8,
            fill: false,
            stroke: true,
            randomizer: None,
        }
    }
}

impl Options {
    /// Mermaid's `userNodeOverrides(node, {})`: hand-drawn defaults with a
    /// fill, the given stroke width and seed.
    pub(crate) fn mermaid_node(stroke_width: f64, seed: i32) -> Self {
        Options {
            roughness: 0.7,
            fill: true,
            fill_style: FillStyle::Hachure,
            fill_weight: 1.5,
            hachure_gap: 1.5,
            seed,
            stroke_width,
            ..Options::default()
        }
    }

    /// The classic look of Mermaid's shapes: the same with no roughness and
    /// a solid fill.
    pub(crate) fn mermaid_classic(stroke_width: f64, seed: i32) -> Self {
        Options {
            roughness: 0.0,
            fill_style: FillStyle::Solid,
            ..Options::mermaid_node(stroke_width, seed)
        }
    }

    /// `random(ops)`.
    fn random(&mut self) -> f64 {
        let seed = self.seed;
        let cell = self
            .randomizer
            .get_or_insert_with(|| Rc::new(Cell::new(Random::new(seed))));
        let mut r = cell.get();
        let v = r.next();
        cell.set(r);
        v
    }

    /// `o.randomizer?.next() || Math.random()`, as the hachure filler reads it.
    fn randomizer_next(&mut self) -> f64 {
        let v = match &self.randomizer {
            Some(cell) => {
                let mut r = cell.get();
                let v = r.next();
                cell.set(r);
                v
            }
            None => 0.0,
        };
        if v != 0.0 {
            v
        } else {
            Random::new(0).next()
        }
    }

    /// `cloneOptionsAlterSeed`.
    fn clone_alter_seed(&self) -> Self {
        let mut o = self.clone();
        o.randomizer = None;
        if o.seed != 0 {
            o.seed = o.seed.wrapping_add(1);
        }
        o
    }

    /// `_o(options)`: the copy a generator call works on, with a generator
    /// of its own.
    fn fresh_copy(&self) -> Self {
        let mut o = self.clone();
        o.randomizer = None;
        o
    }
}

/// A rough.js shape: its operation sets, in drawing order.
#[derive(Clone, Debug)]
pub(crate) struct Drawable {
    pub(crate) sets: Vec<OpSet>,
}

impl Drawable {
    /// The box `getBBox` gives the shape's `<g>`: the union of the tight
    /// bounds of its paths (curve extrema included), as `(x, y, width,
    /// height)` in single precision, like Chromium's geometry.
    pub(crate) fn bbox(&self) -> Option<(f64, f64, f64, f64)> {
        let mut b: Option<RectF> = None;
        for set in &self.sets {
            if let Some((x0, y0, x1, y1)) = set_bounds(set) {
                let r = RectF::from_path_bounds(x0, y0, x1, y1);
                b = Some(match b {
                    None => r,
                    Some(b) => b.union(r),
                });
            }
        }
        b.map(RectF::to_f64)
    }

    /// The box `getBBox` gives one `<path>` holding all the sets' `d`s
    /// (Mermaid's `mergePaths`).
    pub(crate) fn merged_bbox(&self) -> Option<(f64, f64, f64, f64)> {
        let b = self
            .sets
            .iter()
            .filter_map(set_bounds)
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
        Some(RectF::from_path_bounds(b.0, b.1, b.2, b.3).to_f64())
    }

    /// The `d` of the first set of the given kind.
    pub(crate) fn d(&self, kind: SetKind) -> Option<String> {
        self.sets
            .iter()
            .find(|s| s.kind == kind)
            .map(OpSet::to_path)
    }
}

/// Chromium's `gfx::RectF`: a box in single precision.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RectF {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl RectF {
    pub(crate) fn from_f64((x, y, w, h): (f64, f64, f64, f64)) -> Self {
        RectF {
            x: x as f32,
            y: y as f32,
            w: w as f32,
            h: h as f32,
        }
    }

    pub(crate) fn to_f64(self) -> (f64, f64, f64, f64) {
        (
            f64::from(self.x),
            f64::from(self.y),
            f64::from(self.w),
            f64::from(self.h),
        )
    }

    /// `AffineTransform::MapRect` for a translation: Skia moves the rect's
    /// edges in floats, and the box comes back as `SkRectToRectF` makes it.
    pub(crate) fn translate(self, tx: f32, ty: f32) -> RectF {
        RectF::from_path_bounds(
            self.x + tx,
            self.y + ty,
            (self.x + self.w) + tx,
            (self.y + self.h) + ty,
        )
    }

    /// The box of a group drawn with the attribute `translate(tx, ty)`:
    /// Blink reads the attribute's numbers back digit by digit in single
    /// precision, and moves the box's corners in double precision.
    pub(crate) fn translate_attr(self, tx: f64, ty: f64) -> RectF {
        let parse = |v: f64| {
            f64::from(crate::flowchart::path_length::blink_number_bytes(
                crate::dom::js_num(v).to_string().as_bytes(),
            ))
        };
        let (tx, ty) = (parse(tx), parse(ty));
        RectF::from_bounds(
            (f64::from(self.x) + tx) as f32,
            (f64::from(self.y) + ty) as f32,
            (f64::from(self.x + self.w) + tx) as f32,
            (f64::from(self.y + self.h) + ty) as f32,
        )
    }

    /// `UnionEvenIfEmpty`.
    pub(crate) fn union(self, o: RectF) -> RectF {
        RectF::from_bounds(
            self.x.min(o.x),
            self.y.min(o.y),
            (self.x + self.w).max(o.x + o.w),
            (self.y + self.h).max(o.y + o.h),
        )
    }

    /// A path's tight bounds as `getBBox` gives them (`gfx::SkRectToRectF`):
    /// a size one ulp larger whenever adding it back to the near edge misses
    /// the far one, in either direction.
    pub(crate) fn from_path_bounds(left: f32, top: f32, right: f32, bottom: f32) -> RectF {
        let size = |min: f32, max: f32| {
            let s = max - min;
            if min + s != max && s.is_finite() {
                f32::from_bits(s.to_bits() + 1)
            } else {
                s
            }
        };
        RectF {
            x: left,
            y: top,
            w: size(left, right),
            h: size(top, bottom),
        }
    }

    /// `SetByBounds` (also how Skia's bounds become a `RectF`), which widens
    /// a size by an ulp when rounding would leave the far edge short.
    pub(crate) fn from_bounds(left: f32, top: f32, right: f32, bottom: f32) -> RectF {
        let size = |min: f32, max: f32| {
            let mut s = max - min;
            if min + s < max {
                s = f32::from_bits(s.to_bits() + 1);
            }
            s
        };
        RectF {
            x: left,
            y: top,
            w: size(left, right),
            h: size(top, bottom),
        }
    }
}

/// Skia's `computeTightBounds` of one operation set, in single precision,
/// with the coordinates read back from the `d` as Blink parses them.
fn set_bounds(set: &OpSet) -> Option<(f32, f32, f32, f32)> {
    // The numbers of the `d`, in op order: `M x y`, `C x y, x y, x y`, `L x y`.
    let d = set.d();
    let mut rest = d.as_bytes();
    let mut nums = std::iter::from_fn(|| {
        let sep = |b: &u8| matches!(b, b' ' | b',' | b'M' | b'C' | b'L');
        let start = rest.iter().position(|b| !sep(b))?;
        let len = rest[start..]
            .iter()
            .position(sep)
            .unwrap_or(rest.len() - start);
        let token = &rest[start..start + len];
        rest = &rest[start + len..];
        Some(crate::flowchart::path_length::blink_number_bytes(token))
    });
    let mut f = |_: f64| nums.next().unwrap_or(0.0);
    let mut b: Option<(f32, f32, f32, f32)> = None;
    let mut add = |x: f32, y: f32| {
        b = Some(match b {
            None => (x, y, x, y),
            Some((a, c, e, f)) => (a.min(x), c.min(y), e.max(x), f.max(y)),
        });
    };
    let mut cur = (0.0_f32, 0.0_f32);
    for op in &set.ops {
        match *op {
            Op::Move(x, y) | Op::LineTo(x, y) => {
                cur = (f(x), f(y));
                add(cur.0, cur.1);
            }
            Op::Curve(c) => {
                let p = [
                    cur,
                    (f(c[0]), f(c[1])),
                    (f(c[2]), f(c[3])),
                    (f(c[4]), f(c[5])),
                ];
                add(p[3].0, p[3].1);
                for t in cubic_extrema(p.map(|q| q.0))
                    .into_iter()
                    .chain(cubic_extrema(p.map(|q| q.1)))
                {
                    // `SkCubicCoeff::eval`, in single precision.
                    let eval = |v: [f32; 4]| {
                        let a = v[3] + 3.0 * (v[1] - v[2]) - v[0];
                        let b = 3.0 * (v[2] - 2.0 * v[1] + v[0]);
                        let c = 3.0 * (v[1] - v[0]);
                        ((a * t + b) * t + c) * t + v[0]
                    };
                    add(eval(p.map(|q| q.0)), eval(p.map(|q| q.1)));
                }
                cur = p[3];
            }
        }
    }
    b
}

/// Skia's `SkFindCubicExtrema`: the parameters in (0, 1) where one
/// coordinate of a cubic has a zero derivative.
fn cubic_extrema(v: [f32; 4]) -> Vec<f32> {
    let a = v[3] - v[0] + 3.0 * (v[1] - v[2]);
    let b = 2.0 * (v[0] - v[1] - v[1] + v[2]);
    let c = v[1] - v[0];
    unit_quad_roots(a, b, c)
}

/// Skia's `SkFindUnitQuadRoots`.
fn unit_quad_roots(a: f32, b: f32, c: f32) -> Vec<f32> {
    let unit_divide = |mut numer: f32, mut denom: f32| -> Option<f32> {
        if numer < 0.0 {
            numer = -numer;
            denom = -denom;
        }
        if denom == 0.0 || numer == 0.0 || numer >= denom {
            return None;
        }
        let r = numer / denom;
        (r != 0.0 && !r.is_nan()).then_some(r)
    };
    if a == 0.0 {
        return unit_divide(-c, b).into_iter().collect();
    }
    let dr = f64::from(b) * f64::from(b) - 4.0 * f64::from(a) * f64::from(c);
    if dr < 0.0 {
        return Vec::new();
    }
    let r = dr.sqrt() as f32;
    if !r.is_finite() {
        return Vec::new();
    }
    let q = if b < 0.0 {
        -(b - r) / 2.0
    } else {
        -(b + r) / 2.0
    };
    let mut roots: Vec<f32> = unit_divide(q, a)
        .into_iter()
        .chain(unit_divide(c, q))
        .collect();
    if roots.len() == 2 {
        if roots[0] > roots[1] {
            roots.swap(0, 1);
        } else if roots[0] == roots[1] {
            roots.pop();
        }
    }
    roots
}

/// Mermaid's `rc.path(createPathFromPoints(points), options)` in the classic
/// look (roughness 0, solid fill): the `d` of the fill and of the outline.
pub(crate) fn classic_polygon_path(points: &[(f64, f64)], seed: i32) -> (String, String) {
    use std::fmt::Write;
    let mut d = String::new();
    for (i, p) in points.iter().enumerate() {
        let _ = write!(
            d,
            "{}{},{} ",
            if i == 0 { 'M' } else { 'L' },
            crate::dom::js_num(p.0),
            crate::dom::js_num(p.1)
        );
    }
    d.push('Z');
    let shape = path(&d, &Options::mermaid_classic(1.3, seed));
    (
        shape.d(SetKind::FillPath).unwrap_or_default(),
        shape.d(SetKind::Path).unwrap_or_default(),
    )
}

// ---------------------------------------------------------------------------
// Generator (RoughGenerator)

/// `generator.line`.
pub(crate) fn line(x1: f64, y1: f64, x2: f64, y2: f64, options: &Options) -> Drawable {
    let mut o = options.fresh_copy();
    Drawable {
        sets: vec![OpSet::path(double_line(x1, y1, x2, y2, &mut o, false))],
    }
}

/// `generator.rectangle`.
pub(crate) fn rectangle(x: f64, y: f64, width: f64, height: f64, options: &Options) -> Drawable {
    let mut o = options.fresh_copy();
    let points = vec![
        [x, y],
        [x + width, y],
        [x + width, y + height],
        [x, y + height],
    ];
    let outline = linear_path(&points, true, &mut o);
    let mut sets = Vec::new();
    if o.fill {
        if o.fill_style == FillStyle::Solid {
            sets.push(solid_fill_polygon(&[points], &mut o));
        } else {
            sets.push(fill::pattern_fill_polygons(vec![points], &mut o));
        }
    }
    if o.stroke {
        sets.push(outline);
    }
    Drawable { sets }
}

/// `generator.polygon`.
pub(crate) fn polygon(points: &[Point], options: &Options) -> Drawable {
    let mut o = options.fresh_copy();
    let outline = linear_path(points, true, &mut o);
    let mut sets = Vec::new();
    if o.fill {
        if o.fill_style == FillStyle::Solid {
            sets.push(solid_fill_polygon(&[points.to_vec()], &mut o));
        } else {
            sets.push(fill::pattern_fill_polygons(vec![points.to_vec()], &mut o));
        }
    }
    if o.stroke {
        sets.push(outline);
    }
    Drawable { sets }
}

/// `generator.linearPath`.
pub(crate) fn linear_path_shape(points: &[Point], options: &Options) -> Drawable {
    let mut o = options.fresh_copy();
    Drawable {
        sets: vec![linear_path(points, false, &mut o)],
    }
}

/// `generator.ellipse`.
pub(crate) fn ellipse(x: f64, y: f64, width: f64, height: f64, options: &Options) -> Drawable {
    let mut o = options.fresh_copy();
    let params = ellipse_params(width, height, &mut o);
    let (estimated, outline) = ellipse_with_params(x, y, &mut o, params);
    let mut sets = Vec::new();
    if o.fill {
        if o.fill_style == FillStyle::Solid {
            let (_, mut shape) = ellipse_with_params(x, y, &mut o, params);
            shape.kind = SetKind::FillPath;
            sets.push(shape);
        } else {
            sets.push(fill::pattern_fill_polygons(vec![estimated], &mut o));
        }
    }
    if o.stroke {
        sets.push(outline);
    }
    Drawable { sets }
}

/// `generator.circle`.
pub(crate) fn circle(x: f64, y: f64, diameter: f64, options: &Options) -> Drawable {
    ellipse(x, y, diameter, diameter, options)
}

/// `generator.path`.
pub(crate) fn path(d: &str, options: &Options) -> Drawable {
    let mut o = options.fresh_copy();
    let mut sets = Vec::new();
    if d.is_empty() {
        return Drawable { sets };
    }
    let d = normalize_path_string(d);
    let distance = (1.0 + o.roughness) / 2.0;
    let point_sets = points_on_path(&d, 1.0, distance);
    let shape = svg_path(&d, &mut o);
    if o.fill {
        if o.fill_style == FillStyle::Solid {
            if point_sets.len() == 1 {
                let mut fill_o = o.clone();
                fill_o.disable_multi_stroke = true;
                fill_o.roughness = if o.roughness != 0.0 {
                    o.roughness + o.fill_shape_roughness_gain
                } else {
                    0.0
                };
                let fill_shape = svg_path(&d, &mut fill_o);
                sets.push(OpSet {
                    kind: SetKind::FillPath,
                    ops: merged_shape(fill_shape.ops),
                    path: Default::default(),
                });
            } else {
                sets.push(solid_fill_polygon(&point_sets, &mut o));
            }
        } else {
            sets.push(fill::pattern_fill_polygons(point_sets, &mut o));
        }
    }
    if o.stroke {
        sets.push(shape);
    }
    Drawable { sets }
}

/// `generator.curve` for one list of points.
pub(crate) fn curve_shape(points: &[Point], options: &Options) -> Drawable {
    let mut o = options.fresh_copy();
    let outline = curve(&[points.to_vec()], &mut o);
    let mut sets = Vec::new();
    if o.fill {
        if o.fill_style == FillStyle::Solid {
            let mut fill_o = o.clone();
            fill_o.disable_multi_stroke = true;
            fill_o.roughness = if o.roughness != 0.0 {
                o.roughness + o.fill_shape_roughness_gain
            } else {
                0.0
            };
            let fill_shape = curve(&[points.to_vec()], &mut fill_o);
            sets.push(OpSet {
                kind: SetKind::FillPath,
                ops: merged_shape(fill_shape.ops),
                path: Default::default(),
            });
        } else {
            let mut poly = Vec::new();
            if points.len() < 3 {
                poly.extend_from_slice(points);
            } else {
                let bez = if points.len() == 3 {
                    path::curve_to_bezier(&[points[0], points[0], points[1], points[2]], 0.0)
                } else {
                    path::curve_to_bezier(points, 0.0)
                };
                poly.extend(path::points_on_bezier_curves(
                    &bez,
                    10.0,
                    (1.0 + o.roughness) / 2.0,
                ));
            }
            if !poly.is_empty() {
                sets.push(fill::pattern_fill_polygons(vec![poly], &mut o));
            }
        }
    }
    if o.stroke {
        sets.push(outline);
    }
    Drawable { sets }
}

/// `generator.arc`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn arc_shape(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    start: f64,
    stop: f64,
    closed: bool,
    options: &Options,
) -> Drawable {
    let mut o = options.fresh_copy();
    let outline = arc(x, y, width, height, start, stop, closed, true, &mut o);
    let mut sets = Vec::new();
    if closed && o.fill {
        if o.fill_style == FillStyle::Solid {
            let mut fill_o = o.clone();
            fill_o.disable_multi_stroke = true;
            let mut shape = arc(x, y, width, height, start, stop, true, false, &mut fill_o);
            shape.kind = SetKind::FillPath;
            sets.push(shape);
        } else {
            sets.push(fill::pattern_fill_arc(
                x, y, width, height, start, stop, &mut o,
            ));
        }
    }
    if o.stroke {
        sets.push(outline);
    }
    Drawable { sets }
}

/// `_mergedShape`: every move but the first dropped.
fn merged_shape(input: Vec<Op>) -> Vec<Op> {
    input
        .into_iter()
        .enumerate()
        .filter(|(i, op)| *i == 0 || !matches!(op, Op::Move(..)))
        .map(|(_, op)| op)
        .collect()
}

/// `path` cleans `d` before using it.
fn normalize_path_string(d: &str) -> String {
    let d = d.replace('\n', " ");
    // `.replace(/(-\s)/g, '-')`
    let mut out = String::with_capacity(d.len());
    let mut chars = d.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '-' && chars.peek().is_some_and(|n| is_js_space(*n)) {
            chars.next();
        }
    }
    out
}

/// `\s` of a JavaScript regular expression.
fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

// ---------------------------------------------------------------------------
// Renderer

fn linear_path(points: &[Point], close: bool, o: &mut Options) -> OpSet {
    let len = points.len();
    if len > 2 {
        let mut ops = Vec::new();
        for i in 0..len - 1 {
            ops.extend(double_line(
                points[i][0],
                points[i][1],
                points[i + 1][0],
                points[i + 1][1],
                o,
                false,
            ));
        }
        if close {
            ops.extend(double_line(
                points[len - 1][0],
                points[len - 1][1],
                points[0][0],
                points[0][1],
                o,
                false,
            ));
        }
        OpSet::path(ops)
    } else if len == 2 {
        OpSet::path(double_line(
            points[0][0],
            points[0][1],
            points[1][0],
            points[1][1],
            o,
            false,
        ))
    } else {
        OpSet::path(Vec::new())
    }
}

fn curve(points_list: &[Vec<Point>], o: &mut Options) -> OpSet {
    let Some(first) = points_list.first() else {
        return OpSet::path(Vec::new());
    };
    let mut o1 = curve_with_offset(first, 1.0 * (1.0 + o.roughness * 0.2), o);
    let mut o2 = if o.disable_multi_stroke {
        Vec::new()
    } else {
        let mut alt = o.clone_alter_seed();
        curve_with_offset(first, 1.5 * (1.0 + o.roughness * 0.22), &mut alt)
    };
    for points in &points_list[1..] {
        if points.is_empty() {
            continue;
        }
        let underlay = curve_with_offset(points, 1.0 * (1.0 + o.roughness * 0.2), o);
        let overlay = if o.disable_multi_stroke {
            Vec::new()
        } else {
            let mut alt = o.clone_alter_seed();
            curve_with_offset(points, 1.5 * (1.0 + o.roughness * 0.22), &mut alt)
        };
        o1.extend(
            underlay
                .into_iter()
                .filter(|op| !matches!(op, Op::Move(..))),
        );
        o2.extend(overlay.into_iter().filter(|op| !matches!(op, Op::Move(..))));
    }
    o1.extend(o2);
    OpSet::path(o1)
}

#[derive(Clone, Copy)]
struct EllipseParams {
    increment: f64,
    rx: f64,
    ry: f64,
}

fn ellipse_params(width: f64, height: f64, o: &mut Options) -> EllipseParams {
    let psq = (std::f64::consts::PI
        * 2.0
        * (((width / 2.0) * (width / 2.0) + (height / 2.0) * (height / 2.0)) / 2.0).sqrt())
    .sqrt();
    let step_count = o
        .curve_step_count
        .max((o.curve_step_count / 200f64.sqrt()) * psq)
        .ceil();
    let increment = (std::f64::consts::PI * 2.0) / step_count;
    let mut rx = (width / 2.0).abs();
    let mut ry = (height / 2.0).abs();
    let curve_fit_randomness = 1.0 - o.curve_fitting;
    rx += offset_opt(rx * curve_fit_randomness, o, 1.0);
    ry += offset_opt(ry * curve_fit_randomness, o, 1.0);
    EllipseParams { increment, rx, ry }
}

fn ellipse_with_params(x: f64, y: f64, o: &mut Options, p: EllipseParams) -> (Vec<Point>, OpSet) {
    let inner = offset(0.4, 1.0, o, 1.0);
    let overlap = p.increment * offset(0.1, inner, o, 1.0);
    let (ap1, cp1) = compute_ellipse_points(p.increment, x, y, p.rx, p.ry, 1.0, overlap, o);
    let mut o1 = curve_ops(&ap1, o);
    if !o.disable_multi_stroke && o.roughness != 0.0 {
        let (ap2, _) = compute_ellipse_points(p.increment, x, y, p.rx, p.ry, 1.5, 0.0, o);
        o1.extend(curve_ops(&ap2, o));
    }
    (cp1, OpSet::path(o1))
}

/// Normalizes the angles of an arc like rough.js.
fn arc_angles(start: f64, stop: f64) -> (f64, f64) {
    let (mut strt, mut stp) = (start, stop);
    let tau = std::f64::consts::PI * 2.0;
    while strt < 0.0 {
        strt += tau;
        stp += tau;
    }
    if (stp - strt) > tau {
        strt = 0.0;
        stp = tau;
    }
    (strt, stp)
}

#[allow(clippy::too_many_arguments)]
fn arc(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    start: f64,
    stop: f64,
    closed: bool,
    rough_closure: bool,
    o: &mut Options,
) -> OpSet {
    let (cx, cy) = (x, y);
    let mut rx = (width / 2.0).abs();
    let mut ry = (height / 2.0).abs();
    rx += offset_opt(rx * 0.01, o, 1.0);
    ry += offset_opt(ry * 0.01, o, 1.0);
    let (strt, stp) = arc_angles(start, stop);
    let ellipse_inc = (std::f64::consts::PI * 2.0) / o.curve_step_count;
    let arc_inc = (ellipse_inc / 2.0).min((stp - strt) / 2.0);
    let mut ops = arc_ops(arc_inc, cx, cy, rx, ry, strt, stp, 1.0, o);
    if !o.disable_multi_stroke {
        let o2 = arc_ops(arc_inc, cx, cy, rx, ry, strt, stp, 1.5, o);
        ops.extend(o2);
    }
    if closed {
        if rough_closure {
            ops.extend(double_line(
                cx,
                cy,
                cx + rx * jsmath::cos(strt),
                cy + ry * jsmath::sin(strt),
                o,
                false,
            ));
            ops.extend(double_line(
                cx,
                cy,
                cx + rx * jsmath::cos(stp),
                cy + ry * jsmath::sin(stp),
                o,
                false,
            ));
        } else {
            ops.push(Op::LineTo(cx, cy));
            ops.push(Op::LineTo(
                cx + rx * jsmath::cos(strt),
                cy + ry * jsmath::sin(strt),
            ));
        }
    }
    OpSet::path(ops)
}

/// `svgPath`: a rough stroke along SVG path data.
fn svg_path(d: &str, o: &mut Options) -> OpSet {
    let segments = path::normalize(path::absolutize(path::parse_path(d)));
    let mut ops = Vec::new();
    let mut first = [0.0, 0.0];
    let mut current = [0.0, 0.0];
    for seg in segments {
        match seg {
            path::Segment::M(x, y) => {
                current = [x, y];
                first = [x, y];
            }
            path::Segment::L(x, y) => {
                ops.extend(double_line(current[0], current[1], x, y, o, false));
                current = [x, y];
            }
            path::Segment::C([x1, y1, x2, y2, x, y]) => {
                ops.extend(bezier_to(x1, y1, x2, y2, x, y, current, o));
                current = [x, y];
            }
            path::Segment::Z => {
                ops.extend(double_line(
                    current[0], current[1], first[0], first[1], o, false,
                ));
                current = first;
            }
        }
    }
    OpSet::path(ops)
}

/// `solidFillPolygon`.
fn solid_fill_polygon(polygons: &[Vec<Point>], o: &mut Options) -> OpSet {
    let mut ops = Vec::new();
    for points in polygons {
        if points.is_empty() {
            continue;
        }
        let off = o.max_randomness_offset;
        let len = points.len();
        if len > 2 {
            let x = points[0][0] + offset_opt(off, o, 1.0);
            let y = points[0][1] + offset_opt(off, o, 1.0);
            ops.push(Op::Move(x, y));
            for p in &points[1..] {
                let x = p[0] + offset_opt(off, o, 1.0);
                let y = p[1] + offset_opt(off, o, 1.0);
                ops.push(Op::LineTo(x, y));
            }
        }
    }
    OpSet {
        kind: SetKind::FillPath,
        ops,
        path: Default::default(),
    }
}

/// `_offset`.
fn offset(min: f64, max: f64, o: &mut Options, gain: f64) -> f64 {
    let r = o.random();
    o.roughness * gain * ((r * (max - min)) + min)
}

/// `_offsetOpt`.
fn offset_opt(x: f64, o: &mut Options, gain: f64) -> f64 {
    offset(-x, x, o, gain)
}

/// `_doubleLine`.
fn double_line(x1: f64, y1: f64, x2: f64, y2: f64, o: &mut Options, filling: bool) -> Vec<Op> {
    let single = if filling {
        o.disable_multi_stroke_fill
    } else {
        o.disable_multi_stroke
    };
    let mut o1 = line_ops(x1, y1, x2, y2, o, true, false);
    if single {
        return o1;
    }
    o1.extend(line_ops(x1, y1, x2, y2, o, true, true));
    o1
}

/// `_line`.
#[allow(clippy::too_many_arguments)]
fn line_ops(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    o: &mut Options,
    mv: bool,
    overlay: bool,
) -> Vec<Op> {
    let length_sq = (x1 - x2) * (x1 - x2) + (y1 - y2) * (y1 - y2);
    let length = length_sq.sqrt();
    let gain = if length < 200.0 {
        1.0
    } else if length > 500.0 {
        0.4
    } else {
        (-0.0016668) * length + 1.233334
    };
    let mut off = o.max_randomness_offset;
    if (off * off * 100.0) > length_sq {
        off = length / 10.0;
    }
    let half = off / 2.0;
    let diverge = 0.2 + o.random() * 0.2;
    let mut mid_x = o.bowing * o.max_randomness_offset * (y2 - y1) / 200.0;
    let mut mid_y = o.bowing * o.max_randomness_offset * (x1 - x2) / 200.0;
    mid_x = offset_opt(mid_x, o, gain);
    mid_y = offset_opt(mid_y, o, gain);
    let preserve = o.preserve_vertices;
    let spread = if overlay { half } else { off };
    let mut ops = Vec::with_capacity(2);
    if mv {
        let x = x1
            + if preserve {
                0.0
            } else {
                offset_opt(spread, o, gain)
            };
        let y = y1
            + if preserve {
                0.0
            } else {
                offset_opt(spread, o, gain)
            };
        ops.push(Op::Move(x, y));
    }
    let c1x = mid_x + x1 + (x2 - x1) * diverge + offset_opt(spread, o, gain);
    let c1y = mid_y + y1 + (y2 - y1) * diverge + offset_opt(spread, o, gain);
    let c2x = mid_x + x1 + 2.0 * (x2 - x1) * diverge + offset_opt(spread, o, gain);
    let c2y = mid_y + y1 + 2.0 * (y2 - y1) * diverge + offset_opt(spread, o, gain);
    let ex = x2
        + if preserve {
            0.0
        } else {
            offset_opt(spread, o, gain)
        };
    let ey = y2
        + if preserve {
            0.0
        } else {
            offset_opt(spread, o, gain)
        };
    ops.push(Op::Curve([c1x, c1y, c2x, c2y, ex, ey]));
    ops
}

/// `_curveWithOffset`.
fn curve_with_offset(points: &[Point], off: f64, o: &mut Options) -> Vec<Op> {
    if points.is_empty() {
        return Vec::new();
    }
    let mut ps: Vec<Point> = Vec::with_capacity(points.len() + 2);
    for _ in 0..2 {
        let x = points[0][0] + offset_opt(off, o, 1.0);
        let y = points[0][1] + offset_opt(off, o, 1.0);
        ps.push([x, y]);
    }
    for i in 1..points.len() {
        let x = points[i][0] + offset_opt(off, o, 1.0);
        let y = points[i][1] + offset_opt(off, o, 1.0);
        ps.push([x, y]);
        if i == points.len() - 1 {
            let x = points[i][0] + offset_opt(off, o, 1.0);
            let y = points[i][1] + offset_opt(off, o, 1.0);
            ps.push([x, y]);
        }
    }
    curve_ops(&ps, o)
}

/// `_curve` (with no close point).
fn curve_ops(points: &[Point], o: &mut Options) -> Vec<Op> {
    let len = points.len();
    let mut ops = Vec::new();
    if len > 3 {
        let s = 1.0 - o.curve_tightness;
        ops.push(Op::Move(points[1][0], points[1][1]));
        let mut i = 1;
        while i + 2 < len {
            let v = points[i];
            let b1 = [
                v[0] + (s * points[i + 1][0] - s * points[i - 1][0]) / 6.0,
                v[1] + (s * points[i + 1][1] - s * points[i - 1][1]) / 6.0,
            ];
            let b2 = [
                points[i + 1][0] + (s * points[i][0] - s * points[i + 2][0]) / 6.0,
                points[i + 1][1] + (s * points[i][1] - s * points[i + 2][1]) / 6.0,
            ];
            let b3 = points[i + 1];
            ops.push(Op::Curve([b1[0], b1[1], b2[0], b2[1], b3[0], b3[1]]));
            i += 1;
        }
    } else if len == 3 {
        ops.push(Op::Move(points[1][0], points[1][1]));
        ops.push(Op::Curve([
            points[1][0],
            points[1][1],
            points[2][0],
            points[2][1],
            points[2][0],
            points[2][1],
        ]));
    } else if len == 2 {
        ops.extend(line_ops(
            points[0][0],
            points[0][1],
            points[1][0],
            points[1][1],
            o,
            true,
            true,
        ));
    }
    ops
}

/// `_computeEllipsePoints`: all points, then the core points.
#[allow(clippy::too_many_arguments)]
fn compute_ellipse_points(
    increment: f64,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    off: f64,
    overlap: f64,
    o: &mut Options,
) -> (Vec<Point>, Vec<Point>) {
    let (cos, sin) = (jsmath::cos, jsmath::sin);
    let mut core = Vec::new();
    let mut all = Vec::new();
    let tau = std::f64::consts::PI * 2.0;
    if o.roughness == 0.0 {
        let increment = increment / 4.0;
        all.push([cx + rx * cos(-increment), cy + ry * sin(-increment)]);
        let mut angle = 0.0;
        while angle <= tau {
            let p = [cx + rx * cos(angle), cy + ry * sin(angle)];
            core.push(p);
            all.push(p);
            angle += increment;
        }
        all.push([cx + rx * cos(0.0), cy + ry * sin(0.0)]);
        all.push([cx + rx * cos(increment), cy + ry * sin(increment)]);
    } else {
        let rad_offset = offset_opt(0.5, o, 1.0) - std::f64::consts::FRAC_PI_2;
        let x = offset_opt(off, o, 1.0) + cx + 0.9 * rx * cos(rad_offset - increment);
        let y = offset_opt(off, o, 1.0) + cy + 0.9 * ry * sin(rad_offset - increment);
        all.push([x, y]);
        let end_angle = tau + rad_offset - 0.01;
        let mut angle = rad_offset;
        while angle < end_angle {
            let x = offset_opt(off, o, 1.0) + cx + rx * cos(angle);
            let y = offset_opt(off, o, 1.0) + cy + ry * sin(angle);
            core.push([x, y]);
            all.push([x, y]);
            angle += increment;
        }
        let x = offset_opt(off, o, 1.0) + cx + rx * cos(rad_offset + tau + overlap * 0.5);
        let y = offset_opt(off, o, 1.0) + cy + ry * sin(rad_offset + tau + overlap * 0.5);
        all.push([x, y]);
        let x = offset_opt(off, o, 1.0) + cx + 0.98 * rx * cos(rad_offset + overlap);
        let y = offset_opt(off, o, 1.0) + cy + 0.98 * ry * sin(rad_offset + overlap);
        all.push([x, y]);
        let x = offset_opt(off, o, 1.0) + cx + 0.9 * rx * cos(rad_offset + overlap * 0.5);
        let y = offset_opt(off, o, 1.0) + cy + 0.9 * ry * sin(rad_offset + overlap * 0.5);
        all.push([x, y]);
    }
    (all, core)
}

/// `_arc`.
#[allow(clippy::too_many_arguments)]
fn arc_ops(
    increment: f64,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    strt: f64,
    stp: f64,
    off: f64,
    o: &mut Options,
) -> Vec<Op> {
    let (cos, sin) = (jsmath::cos, jsmath::sin);
    let rad_offset = strt + offset_opt(0.1, o, 1.0);
    let mut points = Vec::new();
    let x = offset_opt(off, o, 1.0) + cx + 0.9 * rx * cos(rad_offset - increment);
    let y = offset_opt(off, o, 1.0) + cy + 0.9 * ry * sin(rad_offset - increment);
    points.push([x, y]);
    let mut angle = rad_offset;
    while angle <= stp {
        let x = offset_opt(off, o, 1.0) + cx + rx * cos(angle);
        let y = offset_opt(off, o, 1.0) + cy + ry * sin(angle);
        points.push([x, y]);
        angle += increment;
    }
    points.push([cx + rx * cos(stp), cy + ry * sin(stp)]);
    points.push([cx + rx * cos(stp), cy + ry * sin(stp)]);
    curve_ops(&points, o)
}

/// `_bezierTo`.
#[allow(clippy::too_many_arguments)]
fn bezier_to(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    x: f64,
    y: f64,
    current: Point,
    o: &mut Options,
) -> Vec<Op> {
    let mut ops = Vec::new();
    let mro = if o.max_randomness_offset != 0.0 {
        o.max_randomness_offset
    } else {
        1.0
    };
    let ros = [mro, mro + 0.3];
    let iterations = if o.disable_multi_stroke { 1 } else { 2 };
    let preserve = o.preserve_vertices;
    for (i, &ro) in ros.iter().enumerate().take(iterations) {
        if i == 0 {
            ops.push(Op::Move(current[0], current[1]));
        } else {
            let mx = current[0]
                + if preserve {
                    0.0
                } else {
                    offset_opt(ros[0], o, 1.0)
                };
            let my = current[1]
                + if preserve {
                    0.0
                } else {
                    offset_opt(ros[0], o, 1.0)
                };
            ops.push(Op::Move(mx, my));
        }
        let f = if preserve {
            [x, y]
        } else {
            let fx = x + offset_opt(ro, o, 1.0);
            let fy = y + offset_opt(ro, o, 1.0);
            [fx, fy]
        };
        let a = x1 + offset_opt(ro, o, 1.0);
        let b = y1 + offset_opt(ro, o, 1.0);
        let c = x2 + offset_opt(ro, o, 1.0);
        let d = y2 + offset_opt(ro, o, 1.0);
        ops.push(Op::Curve([a, b, c, d, f[0], f[1]]));
    }
    ops
}

#[cfg(test)]
mod tests;
