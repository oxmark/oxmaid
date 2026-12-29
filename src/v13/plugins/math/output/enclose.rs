//! Notations around a formula: `Notation.ts` and `Wrappers/menclose.ts` of `output/common` and
//! `output/svg`.

use super::layout::{some, Extra, Layout, B, W};
use super::path::{rotate, translate, Cap, Point, Segment};
use super::svg::{fixed, fixed_to, El, Shape};
use crate::fdlibm::{atan2, cos, sin};
use crate::v13::core::svg::arc::ArcSegment;
use crate::v13::core::svg::escape::js_max;
use crate::v13::plugins::jsnum::parse_float;
use crate::v13::plugins::math::mml::{split, Kind};
use crate::v13::plugins::math::Refused;
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Notation {
    /// The top, right, bottom and left sides drawn, and what is removed with them.
    Sides([bool; 4]),
    Strike {
        up: bool,
    },
    Horizontal,
    Vertical,
    Box,
    Rounded,
    Circle,
    Phasor,
    /// The angle, whether it has two heads, and whether it is vertical.
    Arrow(f64, bool, bool),
    /// The direction, the angle, and whether it has two heads.
    Diagonal(f64, f64, bool),
    Division,
    Radical,
}

/// The notations, and those each one removes.
static NOTATIONS: [(&str, Notation, &str); 29] = {
    use Notation::*;
    const fn side(at: usize) -> Notation {
        let mut sides = [false; 4];
        sides[at] = true;
        Sides(sides)
    }
    [
        ("top", side(0), ""),
        ("right", side(1), ""),
        ("bottom", side(2), ""),
        ("left", side(3), ""),
        ("actuarial", Sides([true, true, false, false]), "top right"),
        ("madruwb", Sides([false, true, true, false]), "bottom right"),
        ("updiagonalstrike", Strike { up: true }, ""),
        ("downdiagonalstrike", Strike { up: false }, ""),
        ("horizontalstrike", Horizontal, ""),
        ("verticalstrike", Vertical, ""),
        ("box", Box, "left right top bottom"),
        ("roundedbox", Rounded, ""),
        ("circle", Circle, ""),
        ("phasorangle", Phasor, "bottom"),
        ("uparrow", Arrow(-PI / 2.0, false, true), "verticalstrike"),
        // MathJax misspells the strike this one would remove.
        ("downarrow", Arrow(PI / 2.0, false, true), ""),
        ("leftarrow", Arrow(PI, false, false), "horizontalstrike"),
        ("rightarrow", Arrow(0.0, false, false), "horizontalstrike"),
        (
            "updownarrow",
            Arrow(PI / 2.0, true, true),
            "verticalstrike uparrow downarrow",
        ),
        (
            "leftrightarrow",
            Arrow(0.0, true, false),
            "horizontalstrike leftarrow rightarrow",
        ),
        (
            "updiagonalarrow",
            Diagonal(-1.0, 0.0, false),
            "updiagonalstrike northeastarrow",
        ),
        (
            "northeastarrow",
            Diagonal(-1.0, 0.0, false),
            "updiagonalstrike updiagonalarrow",
        ),
        (
            "southeastarrow",
            Diagonal(1.0, 0.0, false),
            "downdiagonalstrike",
        ),
        (
            "northwestarrow",
            Diagonal(1.0, PI, false),
            "downdiagonalstrike",
        ),
        (
            "southwestarrow",
            Diagonal(-1.0, PI, false),
            "updiagonalstrike",
        ),
        ("longdiv", Division, ""),
        (
            "northeastsouthwestarrow",
            Diagonal(-1.0, 0.0, true),
            "updiagonalstrike northeastarrow updiagonalarrow southwestarrow",
        ),
        (
            "northwestsoutheastarrow",
            Diagonal(1.0, 0.0, true),
            "downdiagonalstrike northwestarrow southeastarrow",
        ),
        ("radical", Radical, ""),
    ]
};

#[derive(Debug, Clone)]
pub(super) struct Enclose {
    notations: Vec<Notation>,
    /// The root drawn in place of the content.
    root: Option<W>,
    padding: f64,
    thickness: f64,
    arrow: [f64; 3],
    /// The space the notations take at the top, right, bottom and left.
    sides: [f64; 4],
}

/// `getArgMod`.
fn polar(w: f64, h: f64) -> (f64, f64) {
    (atan2(h, w), (w * w + h * h).sqrt())
}

impl Layout<'_> {
    fn enclose(&self, w: W) -> Result<&Enclose, Refused> {
        match &self.wraps[w].extra {
            Extra::Enclose(data) => Ok(data),
            _ => Err(Refused),
        }
    }

    pub(super) fn make_enclose(&mut self, w: W) -> Result<(), Refused> {
        let length = |name: &str, default: f64| {
            if self.tree[self.wraps[w].node].attrs.get(name).is_some() {
                self.attr_length(w, name, default)
            } else {
                default
            }
        };
        let padding = length("data-padding", 0.2);
        let thickness = length("data-thickness", 0.067);
        let mut arrow = [4.0, 2.0, 1.0];
        for (value, text) in arrow.iter_mut().zip(split(&self.attr(w, "data-arrowhead"))) {
            if !text.is_empty() {
                *value = parse_float(text);
            }
        }
        let mut found: Vec<&(&str, Notation, &str)> = Vec::new();
        for name in split(&self.attr(w, "notation")) {
            let known = NOTATIONS.iter().find(|n| n.0 == name);
            if let Some(known) = known {
                if !found.iter().any(|n| n.0 == name) {
                    found.push(known);
                }
            }
        }
        for name in found.iter().map(|n| n.0).collect::<Vec<_>>() {
            if let Some(remove) = found.iter().find(|n| n.0 == name).map(|n| n.2) {
                found.retain(|n| !remove.split(' ').any(|name| name == n.0));
            }
        }
        let notations: Vec<Notation> = found.iter().map(|n| n.1).collect();
        let mut root = None;
        if notations.contains(&Notation::Radical) {
            // `createMsqrt`.
            let node = self.wraps[w].node;
            let inner = self.wraps[self.kid(w, 0)].node;
            let sqrt = self.tree.bare(Kind::Msqrt);
            self.tree.inherit_from(sqrt, node)?;
            self.tree[sqrt].children = vec![Some(inner)];
            root = Some(self.wrap(sqrt, Some(w))?);
        }
        self.wraps[w].extra = Extra::Enclose(Box::new(Enclose {
            notations,
            root,
            padding,
            thickness,
            arrow,
            sides: [0.0; 4],
        }));
        let sides = self.notation_sides(w)?;
        if let Extra::Enclose(data) = &mut self.wraps[w].extra {
            data.sides = sides;
        }
        Ok(())
    }

    /// `getBBoxExtenders`.
    fn notation_sides(&mut self, w: W) -> Result<[f64; 4], Refused> {
        let mut sides = [0.0; 4];
        for notation in self.enclose(w)?.notations.clone() {
            let own = self.notation_size(w, notation)?;
            for (side, own) in sides.iter_mut().zip(own) {
                if *side < own {
                    *side = own;
                }
            }
        }
        Ok(sides)
    }

    /// The size of the content.
    fn content(&mut self, w: W) -> super::bbox::BBox {
        let inner = self.kid(w, 0);
        let b = self.bbox(inner);
        self.sizes[b]
    }

    /// `sqrtTRBL`.
    fn root_sides(&mut self, w: W) -> Result<[f64; 4], Refused> {
        let root = self.enclose(w)?.root.ok_or(Refused)?;
        let b = self.bbox(root);
        let inner = self.kid(root, 0);
        let c = self.bbox(inner);
        let (b, c) = (self.sizes[b], self.sizes[c]);
        Ok([b.h - c.h, 0.0, b.d - c.d, b.w - c.w])
    }

    /// The `bbox` of a notation.
    fn notation_size(&mut self, w: W, notation: Notation) -> Result<[f64; 4], Refused> {
        let &Enclose {
            padding: p,
            thickness: t,
            arrow: [ax, ay, adx],
            ..
        } = self.enclose(w)?;
        Ok(match notation {
            Notation::Sides(sides) => sides.map(|side| if side { t + p } else { 0.0 }),
            Notation::Strike { .. } | Notation::Box | Notation::Rounded | Notation::Circle => {
                [t + p; 4]
            }
            Notation::Horizontal => [0.0, p, 0.0, p],
            Notation::Vertical => [p, 0.0, p, 0.0],
            Notation::Phasor => {
                let p = p / 2.0;
                [2.0 * p, p, p + t, 3.0 * p + t]
            }
            Notation::Arrow(angle, double, vertical) => {
                let head = js_max(p, t * (ax + adx + 1.0));
                let c = self.content(w);
                let across = if vertical { c.w } else { c.h + c.d };
                let across = js_max(0.0, t * ay - across / 2.0);
                // Up and left are where the arrow points without its other head.
                let first = if double || angle < 0.0 || angle == PI {
                    head
                } else {
                    p
                };
                let last = if double || angle == 0.0 || angle == PI / 2.0 {
                    head
                } else {
                    p
                };
                if vertical {
                    [first, across, last, across]
                } else {
                    [across, last, across, first]
                }
            }
            Notation::Diagonal(..) => {
                // `arrowData`.
                let r = t * (ax + js_max(1.0, adx));
                let c = self.content(w);
                let h = c.h + c.d;
                let size = (h * h + c.w * c.w).sqrt();
                let x = js_max(p, (r * c.w) / size);
                let y = js_max(p, (r * h) / size);
                let (a, _) = polar(c.w + 2.0 * x, h + 2.0 * y);
                let (b, ar) = polar(ax + adx, ay);
                let up = if b > a { t * ar * sin(b - a) } else { 0.0 };
                let side = if b > PI / 2.0 - a {
                    t * ar * sin(b + a - PI / 2.0)
                } else {
                    0.0
                };
                [y + up, x + side, y + up, x + side]
            }
            Notation::Division => [p + t, p, p, 2.0 * p + t / 2.0],
            Notation::Radical => self.root_sides(w)?,
        })
    }

    pub(super) fn compute_enclose(&mut self, w: W, b: B, recompute: bool) {
        let c = self.content(w);
        let Ok([top, right, bottom, left]) = self.enclose(w).map(|data| data.sides) else {
            return;
        };
        // MathJax starts from what the size was.
        let b = &mut self.sizes[b];
        b.combine(&c, left, 0.0);
        b.h += top;
        b.d += bottom;
        b.w += right;
        self.set_percent(w, recompute, None, true);
    }

    // Drawing.

    pub(super) fn draw_enclose(&mut self, w: W, parents: &[El]) -> Result<(), Refused> {
        let svg = self.standard_nodes(w, parents)?;
        let left = self.notation_sides(w)?[3];
        let block = self.svg.append(svg[0], Shape::Group);
        if left > 0.0 {
            self.svg[block].transform.push(translate(fixed(left), 0.0));
        }
        if let Some(root) = self.enclose(w)?.root {
            self.draw(root, &[block])?;
            let left = self.root_sides(w)?[3];
            self.svg.place(block, -left, 0.0);
        } else {
            let inner = self.kid(w, 0);
            self.draw(inner, &[block])?;
            self.place(inner, 0.0, 0.0)?;
        }
        for notation in self.enclose(w)?.notations.clone() {
            self.draw_notation(w, svg[0], notation)?;
        }
        Ok(())
    }

    fn hollow(&mut self, parent: El, shape: Shape, width: f64) -> El {
        let line = self.svg.append(parent, shape);
        self.svg[line].hollow = true;
        self.svg[line].width = fixed(width);
        line
    }

    fn draw_notation(&mut self, w: W, to: El, notation: Notation) -> Result<(), Refused> {
        let data = self.enclose(w)?.clone();
        let b = self.bbox(w);
        let b = self.sizes[b];
        let (h, d, width) = (b.h, b.d, b.w);
        let thick = data.thickness;
        let t = thick / 2.0;
        // `getOffset`.
        let offset = |vertical: bool| {
            let [top, right, bottom, left] = data.sides;
            let d = if vertical { right - left } else { bottom - top } / 2.0;
            if d.abs() > 0.001 {
                d
            } else {
                0.0
            }
        };
        let line = |layout: &mut Self, [x1, y1, x2, y2]: [f64; 4]| {
            let shape = Shape::Line((fixed(x1), fixed(y1)), (fixed(x2), fixed(y2)));
            layout.hollow(to, shape, thick);
        };
        match notation {
            Notation::Sides(sides) => {
                let lines = [
                    [0.0, h - t, width, h - t],
                    [width - t, -d, width - t, h],
                    [0.0, t - d, width, t - d],
                    [t, -d, t, h],
                ];
                // The bottom of `madruwb` is before its right side.
                for side in if sides[2] { [2, 1, 0, 3] } else { [0, 1, 2, 3] } {
                    if sides[side] {
                        line(self, lines[side]);
                    }
                }
            }
            Notation::Strike { up: true } => line(self, [t, t - d, width - t, h - t]),
            Notation::Strike { up: false } => line(self, [t, h - t, width - t, t - d]),
            Notation::Horizontal => {
                let y = (h - d) / 2.0 - offset(false);
                line(self, [0.0, y, width, y]);
            }
            Notation::Vertical => {
                let x = width / 2.0 - offset(true);
                line(self, [x, h, x, -d]);
            }
            Notation::Box | Notation::Rounded => {
                // Mermaid draws no rounded corner.
                let place = [t, t - d, width - thick, h + d - thick].map(fixed);
                self.hollow(to, Shape::Rect(place), thick);
            }
            Notation::Circle => {
                let place = [
                    width / 2.0,
                    (h - d) / 2.0,
                    (width - thick) / 2.0,
                    (h + d - thick) / 2.0,
                ];
                self.hollow(to, Shape::Ellipse(place.map(fixed)), thick);
            }
            Notation::Phasor => {
                let (a, _) = polar(1.75 * data.padding, h + d);
                let hd = h + d;
                let cos = cos(a);
                let path = vec![
                    Segment::Move((fixed(width), fixed(t - d))),
                    Segment::Line((fixed(t + cos * t), fixed(t - d))),
                    Segment::Line((fixed(cos * hd + t), fixed(hd - d - t))),
                ];
                let path = self.hollow(to, Shape::Path(path), thick);
                self.svg[path].cap = Cap::Round;
            }
            Notation::Division => {
                let p = data.padding;
                let start = (fixed(t), fixed(t - d));
                let arc = ArcSegment {
                    rx: fixed(p - t / 2.0),
                    ry: fixed((h + d) / 2.0 - 4.0 * t),
                    rotation: 0.0,
                    large: false,
                    sweep: true,
                    x: start.0,
                    y: start.1 + fixed(h + d - 2.0 * t),
                };
                let path = vec![
                    Segment::Move(start),
                    Segment::Arc(arc),
                    Segment::Line((fixed(width - t), fixed(h - t))),
                ];
                let path = self.hollow(to, Shape::Path(path), thick);
                self.svg[path].cap = Cap::Round;
            }
            Notation::Arrow(angle, double, vertical) => {
                let length = if vertical { h + d } else { width };
                let dist = offset(vertical);
                let shift = (dist != 0.0).then(|| {
                    if vertical {
                        translate(fixed(-dist), 0.0)
                    } else {
                        translate(0.0, fixed(dist))
                    }
                });
                self.draw_arrow(to, &data, &b, (length, angle, double), shift);
            }
            Notation::Diagonal(c, pi, double) => {
                // `arrowAW`.
                let inner = self.content(w);
                let [top, right, bottom, left] = data.sides;
                let (a, length) = polar(left + inner.w + right, top + inner.h + inner.d + bottom);
                self.draw_arrow(to, &data, &b, (length, c * (a - pi), double), None);
            }
            Notation::Radical => {}
        }
        Ok(())
    }

    fn draw_arrow(
        &mut self,
        to: El,
        data: &Enclose,
        b: &super::bbox::BBox,
        (length, a, double): (f64, f64, bool),
        shift: Option<super::path::Matrix>,
    ) {
        let w = b.w;
        let dw = (length - w) / 2.0;
        let m = (b.h - b.d) / 2.0;
        let t = data.thickness;
        let t2 = t / 2.0;
        let [x, y, dx] = data.arrow.map(|v| t * v);
        let mut pen = Pen::default();
        pen.to(Segment::Move, w + dw, m);
        pen.by(-(x + dx), y);
        pen.by(dx, t2 - y);
        if double {
            pen.to(Segment::Line, x - dw, m + t2);
            pen.by(dx, y - t2);
            pen.by(-(x + dx), -y);
            pen.by(x + dx, -y);
            pen.by(-dx, y - t2);
        } else {
            pen.to(Segment::Line, -dw, m + t2);
            pen.by(0.0, -t);
        }
        pen.to(Segment::Line, w + dw - x, m - t2);
        pen.by(-dx, t2 - y);
        pen.path.push(Segment::Close);
        let arrow = self.svg.append(to, Shape::Path(pen.path));
        let transform = &mut self.svg[arrow].transform;
        transform.extend(shift);
        if some(a) {
            let degrees = fixed_to(-a * 180.0 / PI, 3);
            transform.push(rotate(degrees, fixed(w / 2.0), fixed(m)));
        }
    }
}

/// Path data being written: numbers are rounded before they add up.
#[derive(Default)]
struct Pen {
    path: Vec<Segment>,
    at: Point,
}

impl Pen {
    fn to(&mut self, segment: fn(Point) -> Segment, x: f64, y: f64) {
        self.at = (fixed(x), fixed(y));
        self.path.push(segment(self.at));
    }

    fn by(&mut self, x: f64, y: f64) {
        self.at = (self.at.0 + fixed(x), self.at.1 + fixed(y));
        self.path.push(Segment::Line(self.at));
    }
}
