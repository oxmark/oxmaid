//! The shapes several diagrams draw (v12's bracket syntax, the lined document and the
//! collapsed-group card): `packages/shared/src/shapes/basic.ts`.

use super::kit::*;
use crate::fdlibm;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{Attr, SvgWriter};

fn rect_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    centred(w, ww, hh, a, None);
}

/// v12 `rect` (`[ ]`).
pub(crate) static RECT: Shape = Shape {
    size: box_size,
    span: Some(flat),
    draw: rect_draw,
    ..BLANK
};

fn rounded_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    ShapeSize::new(js_max(tw, 12.0) + 2.0 * p.pad, th + 2.0 * p.pad, 0.0)
}
fn rounded_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, p: &Pads) {
    centred(w, ww, hh, a, Some(js_min(p.r, hh / 2.0)));
}

/// v12 `roundedRect` (`( )`).
pub(crate) static ROUNDED: Shape = Shape {
    size: rounded_size,
    span: Some(flat),
    draw: rounded_draw,
    ..BLANK
};

fn stadium_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    if side & 1 != 0 {
        bulge(t, h / 2.0, h / 2.0)
    } else {
        bulge(js_max(0.0, t.abs() - (w - h) / 2.0), h / 2.0, h / 2.0)
    }
}
fn stadium_span(w: f64, h: f64, s: bool) -> f64 {
    if s {
        h * 0.6
    } else {
        w - h
    }
}
fn stadium_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    let PadXY { x, y } = p.stadium;
    let h = th + y;
    let cap = js_max(0.0, h * h - th * th).sqrt();
    ShapeSize::new(
        js_max(js_max(tw + h / 4.0 + x, 1.5 * h), tw + x + h - cap),
        h,
        0.0,
    )
}
fn stadium_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    centred(w, ww, hh, a, Some(hh / 2.0));
}

/// v12 `stadium` (`([ ])`).
pub(crate) static STADIUM: Shape = Shape {
    inset: Some(stadium_inset),
    span: Some(stadium_span),
    size: stadium_size,
    draw: stadium_draw,
    ..BLANK
};

fn framed_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    padded(tw, th, p.subroutine, 16.0, 0.0, false)
}
fn framed_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    centred(w, ww, hh, a, None);
    frame_lines(w, ww, hh, line);
}

/// v12 `subroutine` (`[[ ]]`).
pub(crate) static FRAMED_RECT: Shape = Shape {
    span: Some(flat),
    size: framed_size,
    draw: framed_draw,
    ..BLANK
};

/// `drawCylinder`: an upright cylinder `W` × `H` about the origin, with its top rim.
pub(crate) fn draw_cylinder(
    w: &mut SvgWriter,
    ww: f64,
    hh: f64,
    extra: f64,
    a: A<'_, '_>,
    line: A<'_, '_>,
) {
    let rx = ww / 2.0;
    let ry = cap_ry(ww);
    let barrel = Barrel {
        left: -rx,
        right: rx,
        top: -hh / 2.0 + ry,
        bottom: hh / 2.0 - ry,
        rx,
        ry,
    };
    let attrs = spread(vec![("d", Attr::Owned(cylinder_path(&barrel)))], a);
    w.outline(OutlineRole::Node, OutlineTag::Path, &attrs);
    let mut attrs = spread(vec![("d", Attr::Owned(cylinder_rim(&barrel, extra)))], line);
    crate::v13::core::svg::set_attr(&mut attrs, "fill", Attr::Str("none"));
    w.outline(OutlineRole::Divider, OutlineTag::Path, &attrs);
}

fn cylinder_span(w: f64, h: f64, s: bool) -> f64 {
    if s {
        h - 2.0 * CORNER - 12.0
    } else {
        w * 0.6
    }
}
fn cylinder_sz(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    cylinder_size(tw, th, p.cylinder, 0.0, 56.0)
}
fn cylinder_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    draw_cylinder(w, ww, hh, 0.0, a, line);
}

/// v12 `cylinder` (`[( )]`).
pub(crate) static CYLINDER: Shape = Shape {
    inset: Some(cap_inset),
    span: Some(cylinder_span),
    size: cylinder_sz,
    draw: cylinder_draw,
    ..BLANK
};

fn circle_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    let d = js_max(fdlibm::hypot(tw, th) + p.circle_pad, p.circle_min);
    ShapeSize::new(d, d, 0.0)
}
fn circle_draw(w: &mut SvgWriter, ww: f64, _hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    draw_circle(w, ww / 2.0, a, OutlineRole::Node, None, None);
}

/// v12 `circle` (`(( ))`).
pub(crate) static CIRCLE: Shape = Shape {
    inset: Some(round_inset),
    span: Some(round_span),
    size: circle_size,
    draw: circle_draw,
    ..BLANK
};

fn double_circle_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    let d = fdlibm::hypot(tw, th) + 2.0 * (p.ring_pad + p.ring_gap);
    ShapeSize::new(d, d, 0.0)
}
fn double_circle_draw(
    w: &mut SvgWriter,
    ww: f64,
    _hh: f64,
    a: A<'_, '_>,
    line: A<'_, '_>,
    p: &Pads,
) {
    draw_circle(w, ww / 2.0, a, OutlineRole::Node, None, None);
    ring(w, js_max(0.0, ww / 2.0 - p.ring_gap), line);
}

/// v12 `doublecircle` (`((( )))`).
pub(crate) static DOUBLE_CIRCLE: Shape = Shape {
    inset: Some(round_inset),
    span: Some(round_span),
    size: double_circle_size,
    draw: double_circle_draw,
    ..BLANK
};

/// `rhombusPoints`: a diamond with its points at the middle of each side.
pub(crate) fn rhombus_points(w: f64, h: f64, _p: &Pads) -> Vec<f64> {
    vec![0.0, -h / 2.0, w / 2.0, 0.0, 0.0, h / 2.0, -w / 2.0, 0.0]
}

/// `rhombusInset`.
pub(crate) fn rhombus_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    if side & 1 != 0 {
        (t.abs() * w) / h
    } else {
        (t.abs() * h) / w
    }
}

fn rounds(p: &Pads) -> bool {
    p.diamond_r.is_some_and(|r| r > 0.0)
}

fn diamond_outline(w: f64, h: f64, p: &Pads) -> Vec<Vec<f64>> {
    let pts = rhombus_points(w, h, p);
    if rounds(p) {
        vec![rounded_polygon(&pts, p.diamond_r.unwrap_or(0.0), TIP_STEPS)]
    } else {
        vec![pts]
    }
}

fn rounded_rhombus_inset(w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    let (along, deep) = if side & 1 != 0 {
        (h / 2.0, w / 2.0)
    } else {
        (w / 2.0, h / 2.0)
    };
    let k = js_min(
        p.diamond_r.unwrap_or(f64::NAN) / fdlibm::hypot(along, deep),
        0.5,
    );
    let at = t.abs();
    if at > along * (1.0 - k) {
        return outline_inset(&diamond_outline(w, h, p), w, h, side, t);
    }
    if at >= along * k {
        return (at * deep) / along;
    }
    let steps = TIP_STEPS as f64;
    let u = (t / (along * k) + 1.0) / 2.0;
    let i = js_min(steps - 1.0, (u * steps).floor());
    let depth = |v: f64| deep * k * (1.0 - 2.0 * v + 2.0 * v * v);
    let (d0, d1) = (depth(i / steps), depth((i + 1.0) / steps));
    d0 + (d1 - d0) * (u * steps - i)
}

fn diamond_inset(w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    if rounds(p) {
        rounded_rhombus_inset(w, h, side, t, p)
    } else {
        rhombus_inset(w, h, side, t, p)
    }
}
fn diamond_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    let s = tw + th + 2.0 * p.pad;
    ShapeSize::new(s, s, 0.0)
}
fn diamond_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, p: &Pads) {
    draw_poly(
        w,
        OutlineRole::Node,
        rhombus_points(ww, hh, p),
        p.diamond_r,
        a,
    );
}

/// v12 `question` (`{ }`).
pub(crate) static DIAMOND: Shape = Shape {
    inset: Some(diamond_inset),
    span: Some(round_span),
    size: diamond_size,
    points: Some(rhombus_points),
    outline: Some(diamond_outline),
    draw: diamond_draw,
    ..BLANK
};

fn hexagon_inset(_w: f64, _h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    if side & 1 != 0 {
        (2.0 * t.abs()) / p.hexagon_slant
    } else {
        0.0
    }
}
fn hexagon_span(w: f64, h: f64, s: bool) -> f64 {
    if s {
        h * 0.5
    } else {
        w - h / 2.0 - CORNER
    }
}
fn hexagon_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    let h = th + p.hexagon.y;
    ShapeSize::new(tw + 2.0 * (h / p.hexagon_slant) + p.hexagon.x, h, 0.0)
}
fn hexagon_points(w: f64, h: f64, p: &Pads) -> Vec<f64> {
    let m = h / p.hexagon_slant;
    let x = w / 2.0;
    let y = h / 2.0;
    vec![-x + m, -y, x - m, -y, x, 0.0, x - m, y, -x + m, y, -x, 0.0]
}
fn hexagon_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, p: &Pads) {
    poly(w, hexagon_points(ww, hh, p), a);
}

/// v12 `hexagon` (`{{ }}`).
pub(crate) static HEXAGON: Shape = Shape {
    inset: Some(hexagon_inset),
    span: Some(hexagon_span),
    size: hexagon_size,
    points: Some(hexagon_points),
    draw: hexagon_draw,
    ..BLANK
};

fn odd_inset(_w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    if side == 3 {
        (h / 4.0) * (1.0 - js_min(1.0, (2.0 * t.abs()) / h))
    } else {
        0.0
    }
}
fn odd_span(w: f64, h: f64, s: bool) -> f64 {
    flat_across(w, h, s, 0.0)
}
fn odd_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    padded(tw, th, p.odd, 0.0, 0.25, false)
}
fn odd_points(w: f64, h: f64, _p: &Pads) -> Vec<f64> {
    let x = w / 2.0;
    let y = h / 2.0;
    vec![-x, -y, x, -y, x, y, -x, y, -x + h / 4.0, 0.0]
}
fn odd_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, p: &Pads) {
    poly(w, odd_points(ww, hh, p), a);
}

/// v12 `rect_left_inv_arrow` (`> ]`).
pub(crate) static ODD: Shape = Shape {
    inset: Some(odd_inset),
    span: Some(odd_span),
    size: odd_size,
    points: Some(odd_points),
    draw: odd_draw,
    ..BLANK
};

fn lean_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    padded(tw, th, p.lean, 0.0, 0.5, false)
}
fn lean_each_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    padded(tw, th, p.lean, 0.0, 0.5, true)
}

/// Which corners are cut in, clockwise from the top left.
type Cuts = [bool; 4];

fn lean_inset_of(cuts: Cuts, h: f64, side: u8, t: f64) -> f64 {
    let [tl, tr, br, bl] = cuts;
    if side & 1 == 0 {
        return 0.0;
    }
    let down = js_min(1.0, js_max(0.0, t / h + 0.5));
    let (top, bottom) = if side == 1 { (tr, br) } else { (tl, bl) };
    (h / 4.0) * ((if top { 1.0 - down } else { 0.0 }) + (if bottom { down } else { 0.0 }))
}

fn slanted_points(cuts: Cuts, w: f64, h: f64) -> Vec<f64> {
    let [tl, tr, br, bl] = cuts;
    let s = h / 4.0;
    let l = -w / 2.0;
    let r = w / 2.0;
    vec![
        if tl { l + s } else { l },
        -h / 2.0,
        if tr { r - s } else { r },
        -h / 2.0,
        if br { r - s } else { r },
        h / 2.0,
        if bl { l + s } else { l },
        h / 2.0,
    ]
}

fn slanted_span(w: f64, h: f64, s: bool) -> f64 {
    flat_across(w, h, s, h / 4.0)
}

macro_rules! slanted {
    ($name:ident, $doc:literal, $cuts:expr, $size:expr) => {
        #[doc = $doc]
        pub(crate) static $name: Shape = {
            const CUTS: Cuts = $cuts;
            fn inset(_w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
                lean_inset_of(CUTS, h, side, t)
            }
            fn points(w: f64, h: f64, _p: &Pads) -> Vec<f64> {
                slanted_points(CUTS, w, h)
            }
            fn draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
                poly(w, slanted_points(CUTS, ww, hh), a);
            }
            Shape {
                inset: Some(inset),
                span: Some(slanted_span),
                size: $size,
                points: Some(points),
                draw,
                ..BLANK
            }
        };
    };
}

slanted!(
    LEAN_RIGHT,
    "v12 `lean_right` (`[/ /]`).",
    [true, false, true, false],
    lean_size
);
slanted!(
    LEAN_LEFT,
    "v12 `lean_left` (`[\\ \\]`).",
    [false, true, false, true],
    lean_size
);
slanted!(
    TRAPEZOID_BOTTOM,
    "v12 `trapezoid` (`[/ \\]`).",
    [true, true, false, false],
    lean_size
);
slanted!(
    TRAPEZOID_TOP,
    "v12 `inv_trapezoid` (`[\\ /]`), which pads each side.",
    [false, false, true, true],
    lean_each_size
);

/// `waveInset`: a document's wave.
pub(crate) fn wave_inset(w: f64, _h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    if side == 2 {
        WAVE_DEPTH - wave_dip(t, w / 2.0)
    } else {
        0.0
    }
}

fn corner_inset(len: f64, t: f64, r: f64) -> f64 {
    let k = t.abs() - (len / 2.0 - r);
    if r > 0.0 && k > 0.0 {
        let m = js_min(k, r);
        r - js_max(0.0, r * r - m * m).sqrt()
    } else {
        0.0
    }
}

const CARD_PAD: f64 = 8.0;
const CARD_GAP: f64 = 8.0;
const CARD_ROW: f64 = 20.0;
const CARD_MIN_W: f64 = 80.0;

fn card_radius(w: f64, h: f64, p: &Pads) -> f64 {
    js_min(js_min(p.r, w / 2.0), h / 2.0)
}

fn lined_doc_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, RULE, WAVE_DEPTH, -WAVE_DEPTH / 2.0, 0.0)
}
fn lined_doc_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    wave(w, ww, hh, a);
    lines(
        w,
        &[
            -ww / 2.0 + RULE,
            -hh / 2.0,
            -ww / 2.0 + RULE,
            hh / 2.0 - 6.0,
        ],
        line,
    );
}

/// v12 `lin-doc`: a document with a rule down its left side.
pub(crate) static LINED_DOCUMENT: Shape = Shape {
    plain: true,
    inset: Some(wave_inset),
    span: Some(flat),
    size: lined_doc_size,
    draw: lined_doc_draw,
    ..BLANK
};

fn card_inset(w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    corner_inset(if side & 1 != 0 { h } else { w }, t, card_radius(w, h, p))
}
fn card_size(tw: f64, th: f64, _p: &Pads) -> ShapeSize {
    ShapeSize::new(
        js_max(tw + 2.0 * CARD_PAD, CARD_MIN_W),
        th + CARD_GAP + CARD_ROW + 2.0 * CARD_PAD,
        -(CARD_GAP + CARD_ROW) / 2.0,
    )
}
fn card_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, p: &Pads) {
    let x = -ww / 2.0;
    let y = -hh / 2.0;
    draw_rect(
        w,
        RectAt {
            x,
            y,
            width: ww,
            height: hh,
            rx: Some(card_radius(ww, hh, p)),
        },
        a,
    );
    let th = hh - CARD_GAP - CARD_ROW - 2.0 * CARD_PAD;
    let sy = y + CARD_PAD + th + CARD_GAP;
    let stroke = attr(line, "stroke");
    w.outline(
        OutlineRole::Divider,
        OutlineTag::Line,
        &[
            ("class", Attr::Str("collapsed-separator")),
            ("x1", Attr::Num(x + CARD_PAD)),
            ("y1", Attr::Num(sy)),
            ("x2", Attr::Num(x + ww - CARD_PAD)),
            ("y2", Attr::Num(sy)),
            ("stroke", stroke.clone()),
            ("stroke-width", Attr::Num(0.75)),
            ("stroke-dasharray", Attr::Str("3,3")),
        ],
    );
    for i in -1i32..=1 {
        w.outline(
            OutlineRole::Mark,
            OutlineTag::Circle,
            &[
                ("class", Attr::Str("collapsed-indicator")),
                ("cx", Attr::Num(f64::from(i) * 10.0)),
                ("cy", Attr::Num(sy + CARD_ROW / 2.0)),
                ("r", Attr::Num(2.5)),
                ("fill", stroke.clone()),
                ("opacity", Attr::Num(0.6)),
            ],
        );
    }
}

/// v12's collapsedGroup: a rounded card with an indicator row of three dots.
pub(crate) static COLLAPSED_GROUP: Shape = Shape {
    span: Some(flat),
    inset: Some(card_inset),
    size: card_size,
    draw: card_draw,
    ..BLANK
};
