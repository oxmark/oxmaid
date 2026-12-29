//! The five C4 shapes as the layout sees them: which one an element is drawn as, its size round
//! its text, and its outline as rectangles and ellipses, which relations are clipped to.
//!
//! Ports `packages/diagram-c4/src/layout/shapes.ts`. A person is a figure, or, laid out for
//! text output, a box ([`Form::PersonBox`]).

use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::shared::layout::graph::clip_segment;
use crate::v13::shared::shapes::kit::{
    cap_ry, cylinder_size, person_head, person_neck, person_size, queue_rx, PadXY,
};

use super::layout::M;
use super::{kind_parts, Element};

/// The shape an element is drawn as (`C4ShapeId`), and the outline forms the router knows of
/// beside them: a person boxed for text output, a boundary's `frame` and a boundary header
/// (`header`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    Person,
    Rounded,
    Cyl,
    HCyl,
    FrRect,
    PersonBox,
    Frame,
    Header,
}

/// A box by its top-left corner and size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What the router knows of a box (`Outline`). `id` stands for the object's identity, which
/// the TypeScript compares: two outlines are the same box when their ids are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Outline {
    pub id: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub form: Form,
}

impl Outline {
    pub(crate) fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

/// `SHAPE_KEYWORDS`: `$shape`, `$sprite` and `$tags` words, any case.
fn keyword(value: Option<&str>) -> Option<Form> {
    Some(match value?.to_lowercase().as_str() {
        "person" => Form::Person,
        "box" | "rounded" => Form::Rounded,
        "cylinder" | "database" | "db" => Form::Cyl,
        "queue" | "pipe" => Form::HCyl,
        "component" => Form::FrRect,
        _ => return None,
    })
}

/// `shapeOf`: `$shape`, else `$sprite`, else a `$tags` word, else the kind.
pub(crate) fn shape_of(e: &Element) -> Form {
    if let Some(f) = keyword(e.f.shape.as_deref()).or_else(|| keyword(e.f.sprite.as_deref())) {
        return f;
    }
    if let Some(tags) = &e.f.tags {
        for tag in tags.split(',') {
            if let Some(f) = keyword(Some(crate::v13::core::svg::style::js_trim(tag))) {
                return f;
            }
        }
    }
    let (family, store) = kind_parts(e.kind);
    if family == "person" {
        return Form::Person;
    }
    match store {
        Some("db") => Form::Cyl,
        Some("queue") => Form::HCyl,
        _ => Form::Rounded,
    }
}

/// A person's head (a circle: centre and radius) and body.
pub(crate) struct PersonParts {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub body: Rect,
}

impl Form {
    /// `outlineForm`: the outline an element of this shape has.
    pub(crate) fn outline(self, cells: bool) -> Form {
        if cells && self == Form::Person {
            Form::PersonBox
        } else {
            self
        }
    }
}

/// `personParts` of a boxed person.
fn boxed_person_parts(b: &Rect) -> PersonParts {
    PersonParts {
        cx: b.x + b.width / 2.0,
        cy: b.y + M::PERSON_HEAD_CENTRE,
        r: M::PERSON_HEAD_RADIUS,
        body: Rect {
            x: b.x,
            y: b.y + M::PERSON_HEAD,
            width: b.width,
            height: b.height - M::PERSON_HEAD,
        },
    }
}

/// `personParts` (as a figure).
pub(crate) fn person_parts(b: &Rect) -> PersonParts {
    let r = person_head(b.width);
    let top = person_neck(r);
    PersonParts {
        cx: b.x + b.width / 2.0,
        cy: b.y + r,
        r,
        body: Rect {
            x: b.x,
            y: b.y + top,
            width: b.width,
            height: b.height - top,
        },
    }
}

/// `labelBlockers`: a box, or a person's head square and body.
pub(crate) fn label_blockers(o: &Outline, out: &mut Vec<Rect>) {
    if o.form != Form::Person {
        out.push(o.rect());
        return;
    }
    let p = person_parts(&o.rect());
    out.push(Rect {
        x: p.cx - p.r,
        y: p.cy - p.r,
        width: 2.0 * p.r,
        height: 2.0 * p.r,
    });
    out.push(p.body);
}

/// `portBox`: a person's body (as `rounded`), any other shape itself.
pub(crate) fn port_box(o: &Outline) -> Outline {
    if o.form != Form::Person {
        return *o;
    }
    let b = person_parts(&o.rect()).body;
    Outline {
        id: o.id,
        x: b.x,
        y: b.y,
        width: b.width,
        height: b.height,
        form: Form::Rounded,
    }
}

/// `portMiddle`.
pub(crate) fn port_middle(form: Form, w: f64, h: f64) -> f64 {
    let p = port_box(&Outline {
        id: usize::MAX,
        x: 0.0,
        y: 0.0,
        width: w,
        height: h,
        form,
    });
    p.y + p.height / 2.0
}

/// `ShapeSize`: the box, and where the text's centre sits from the box's.
pub(crate) struct Size {
    pub w: f64,
    pub h: f64,
    pub dx: f64,
    pub dy: f64,
}

/// `ShapeRoom`.
pub(crate) struct ShapeRoom {
    pub pad: f64,
    pub least: f64,
    /// A person is drawn as a figure.
    pub figure: bool,
    pub cylinder: PadXY,
    pub queue: PadXY,
    pub subroutine: PadXY,
}

/// `shapeSize`.
pub(crate) fn shape_size(shape: Form, tw: f64, th: f64, room: &ShapeRoom) -> Size {
    let w = js_max(room.least, tw + 2.0 * room.pad);
    let h = th + 2.0 * room.pad;
    match shape {
        Form::Person if !room.figure => Size {
            w,
            h: h + M::PERSON_HEAD,
            dx: 0.0,
            dy: M::PERSON_HEAD / 2.0,
        },
        Form::Person => {
            let (ph, dy) = person_size(w, h);
            Size {
                w,
                h: ph,
                dx: 0.0,
                dy,
            }
        }
        Form::Cyl => {
            let s = cylinder_size(tw, th, room.cylinder, 0.0, room.least);
            Size {
                w: s.w,
                h: s.h,
                dx: 0.0,
                dy: s.dy,
            }
        }
        Form::HCyl => {
            let qh = th + room.queue.y;
            let rx = queue_rx(qh);
            Size {
                w: js_max(room.least, tw + room.queue.x + 2.0 * rx),
                h: qh,
                dx: -rx / 2.0,
                dy: 0.0,
            }
        }
        Form::FrRect => Size {
            w: js_max(room.least, tw + room.subroutine.x + 2.0 * M::FRAME_INSET),
            h: th + room.subroutine.y,
            dx: 0.0,
            dy: 0.0,
        },
        _ => Size {
            w,
            h,
            dx: 0.0,
            dy: 0.0,
        },
    }
}

/// A piece of an outline (`Piece`).
#[derive(Debug, Clone, Copy)]
enum Piece {
    Rect { x0: f64, y0: f64, x1: f64, y1: f64 },
    Ellipse { cx: f64, cy: f64, rx: f64, ry: f64 },
}

/// The pieces of an outline: at most seven (a person).
struct Pieces {
    list: [Piece; 7],
    n: usize,
}

impl Pieces {
    fn new() -> Pieces {
        Pieces {
            list: [Piece::Rect {
                x0: 0.0,
                y0: 0.0,
                x1: 0.0,
                y1: 0.0,
            }; 7],
            n: 0,
        }
    }
    fn push(&mut self, p: Piece) {
        self.list[self.n] = p;
        self.n += 1;
    }
    fn iter(&self) -> impl Iterator<Item = &Piece> {
        self.list[..self.n].iter()
    }
}

fn rounded_pieces(out: &mut Pieces, x: f64, y: f64, w: f64, h: f64, radius: f64) {
    let r = js_min(js_min(radius, w / 2.0), h / 2.0);
    if r <= 0.0 || r.is_nan() {
        out.push(Piece::Rect {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
        });
        return;
    }
    out.push(Piece::Rect {
        x0: x + r,
        y0: y,
        x1: x + w - r,
        y1: y + h,
    });
    out.push(Piece::Rect {
        x0: x,
        y0: y + r,
        x1: x + w,
        y1: y + h - r,
    });
    for (cx, cy) in [
        (x + r, y + r),
        (x + w - r, y + r),
        (x + r, y + h - r),
        (x + w - r, y + h - r),
    ] {
        out.push(Piece::Ellipse {
            cx,
            cy,
            rx: r,
            ry: r,
        });
    }
}

/// `piecesOf`.
fn pieces_of(o: &Outline) -> Pieces {
    let (x, y, w, h) = (o.x, o.y, o.width, o.height);
    let mut out = Pieces::new();
    match o.form {
        Form::Person | Form::PersonBox => {
            let p = if o.form == Form::Person {
                person_parts(&o.rect())
            } else {
                boxed_person_parts(&o.rect())
            };
            let b = p.body;
            rounded_pieces(&mut out, b.x, b.y, b.width, b.height, M::SHAPE_RADIUS);
            out.push(Piece::Ellipse {
                cx: p.cx,
                cy: p.cy,
                rx: p.r,
                ry: p.r,
            });
        }
        Form::Cyl => {
            let ry = cap_ry(w);
            out.push(Piece::Rect {
                x0: x,
                y0: y + ry,
                x1: x + w,
                y1: y + h - ry,
            });
            out.push(Piece::Ellipse {
                cx: x + w / 2.0,
                cy: y + ry,
                rx: w / 2.0,
                ry,
            });
            out.push(Piece::Ellipse {
                cx: x + w / 2.0,
                cy: y + h - ry,
                rx: w / 2.0,
                ry,
            });
        }
        Form::HCyl => {
            let rx = queue_rx(h);
            out.push(Piece::Rect {
                x0: x + rx,
                y0: y,
                x1: x + w - rx,
                y1: y + h,
            });
            out.push(Piece::Ellipse {
                cx: x + rx,
                cy: y + h / 2.0,
                rx,
                ry: h / 2.0,
            });
            out.push(Piece::Ellipse {
                cx: x + w - rx,
                cy: y + h / 2.0,
                rx,
                ry: h / 2.0,
            });
        }
        Form::Frame => rounded_pieces(&mut out, x, y, w, h, M::BOUNDARY_RADIUS),
        Form::Header | Form::FrRect => out.push(Piece::Rect {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
        }),
        Form::Rounded => rounded_pieces(&mut out, x, y, w, h, M::SHAPE_RADIUS),
    }
    out
}

/// A rectangle by its sides (`Sides`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sides {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// `sidesOf`.
pub(crate) fn sides_of(o: &Outline) -> Sides {
    Sides {
        x0: o.x,
        y0: o.y,
        x1: o.x + o.width,
        y1: o.y + o.height,
    }
}

/// `hitRect`: how far along the segment from `p` by `d` it first meets the box.
pub(crate) fn hit_rect(b: &Sides, p: (f64, f64), d: (f64, f64)) -> f64 {
    clip_segment(p, d, (b.x0, b.y0, b.x1, b.y1)).map_or(f64::INFINITY, |c| c.0)
}

fn hit_ellipse(cx: f64, cy: f64, rx: f64, ry: f64, p: (f64, f64), d: (f64, f64)) -> f64 {
    let ux = d.0 / rx;
    let uy = d.1 / ry;
    let vx = (p.0 - cx) / rx;
    let vy = (p.1 - cy) / ry;
    let a = ux * ux + uy * uy;
    let b = 2.0 * (ux * vx + uy * vy);
    let c = vx * vx + vy * vy - 1.0;
    let disc = b * b - 4.0 * a * c;
    if a == 0.0 || disc < 0.0 {
        return f64::INFINITY;
    }
    let t = (-b - disc.sqrt()) / (2.0 * a);
    if (0.0..=1.0).contains(&t) {
        return t;
    }
    if c <= 0.0 {
        0.0
    } else {
        f64::INFINITY
    }
}

/// `hit`: where the segment from `p` to `q` first meets the outline, as a fraction of it.
pub(crate) fn hit(o: &Outline, p: (f64, f64), q: (f64, f64)) -> f64 {
    let d = (q.0 - p.0, q.1 - p.1);
    let mut t = f64::INFINITY;
    for piece in pieces_of(o).iter() {
        let at = match *piece {
            Piece::Rect { x0, y0, x1, y1 } => hit_rect(&Sides { x0, y0, x1, y1 }, p, d),
            Piece::Ellipse { cx, cy, rx, ry } => hit_ellipse(cx, cy, rx, ry, p, d),
        };
        if at < t {
            t = at;
        }
    }
    t
}

fn axis_span(lo: f64, hi: f64, at: f64, d: f64) -> Option<(f64, f64)> {
    if d == 0.0 {
        return (at >= lo && at <= hi).then_some((f64::NEG_INFINITY, f64::INFINITY));
    }
    let u = (lo - at) / d;
    let v = (hi - at) / d;
    Some((js_min(u, v), js_max(u, v)))
}

fn span_in(piece: &Piece, p: (f64, f64), n: (f64, f64)) -> Option<(f64, f64)> {
    match *piece {
        Piece::Rect { x0, y0, x1, y1 } => {
            let x = axis_span(x0, x1, p.0, n.0)?;
            let y = axis_span(y0, y1, p.1, n.1)?;
            let lo = js_max(x.0, y.0);
            let hi = js_min(x.1, y.1);
            (lo <= hi).then_some((lo, hi))
        }
        Piece::Ellipse { cx, cy, rx, ry } => {
            let (ux, uy) = (n.0 / rx, n.1 / ry);
            let (vx, vy) = ((p.0 - cx) / rx, (p.1 - cy) / ry);
            let a = ux * ux + uy * uy;
            let b = 2.0 * (ux * vx + uy * vy);
            let disc = b * b - 4.0 * a * (vx * vx + vy * vy - 1.0);
            if a == 0.0 || disc < 0.0 {
                return None;
            }
            Some((
                (-b - disc.sqrt()) / (2.0 * a),
                (-b + disc.sqrt()) / (2.0 * a),
            ))
        }
    }
}

fn reach(spans: &[(f64, f64)]) -> f64 {
    let mut far = 0.0;
    let mut grown = true;
    while grown {
        grown = false;
        for &(lo, hi) in spans {
            if lo <= far && hi > far {
                far = hi;
                grown = true;
            }
        }
    }
    far
}

/// `insideAlong`: how far `p` can move along `n` and stay inside the outline: against `n`,
/// then along it.
pub(crate) fn inside_along(o: &Outline, p: (f64, f64), n: (f64, f64)) -> (f64, f64) {
    let mut spans = Vec::with_capacity(6);
    for piece in pieces_of(o).iter() {
        if let Some(s) = span_in(piece, p, n) {
            spans.push(s);
        }
    }
    let back: Vec<(f64, f64)> = spans.iter().map(|&(lo, hi)| (-hi, -lo)).collect();
    (reach(&back), reach(&spans))
}
