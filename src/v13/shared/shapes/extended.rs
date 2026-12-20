//! The shapes v12.2 added by name (`@{ shape: … }`) and the symbols other diagrams' nodes
//! draw: `packages/shared/src/shapes/extended.ts`.

use super::basic::{draw_cylinder, rhombus_inset, rhombus_points, wave_inset};
use super::kit::*;
use super::outline::{cloud_outline, outline_box, outline_points, OBox, Outline};
use crate::fdlibm;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{set_attr, translate, Attr, PathBuilder, SvgWriter};

fn path_outline(w: &mut SvgWriter, d: String, a: A<'_, '_>) {
    let attrs = spread(vec![("d", Attr::Owned(d))], a);
    w.outline(OutlineRole::Node, OutlineTag::Path, &attrs);
}

fn brace(w: &mut SvgWriter, x: f64, hh: f64, dir: f64, line: A<'_, '_>) {
    let y = hh / 2.0;
    let k = 6.0 * dir;
    let d = PathBuilder::new()
        .move_to(x, -y)
        .quad_to(x + k, -y, x + k, -y + 6.0)
        .line_to(x + k, -6.0)
        .quad_to(x + k, 0.0, x + 2.0 * k, 0.0)
        .quad_to(x + k, 0.0, x + k, 6.0)
        .line_to(x + k, y - 6.0)
        .quad_to(x + k, y, x, y)
        .done();
    let mut attrs = spread(vec![("d", Attr::Owned(d))], line);
    set_attr(&mut attrs, "fill", Attr::Str("none"));
    w.outline(OutlineRole::Node, OutlineTag::Path, &attrs);
}

fn tri_size(tw: f64, th: f64, flip: bool, pad: f64) -> ShapeSize {
    let h = tw + pad + th;
    let dy = h / 2.0 - th / 2.0 - pad / 2.0;
    ShapeSize::new(h, h, if flip { -dy } else { dy })
}

fn tri_inset(flip: bool, w: f64, h: f64, side: u8, t: f64) -> f64 {
    if side & 1 != 0 {
        let from_apex = js_min(h, js_max(0.0, if flip { h / 2.0 + t } else { h / 2.0 - t }));
        return (w / 2.0) * (from_apex / h);
    }
    if side == (if flip { 2 } else { 0 }) {
        js_min(h, (2.0 * h * t.abs()) / w)
    } else {
        0.0
    }
}

const STACK_RECT: f64 = 5.0;
const STACK_DOC: f64 = 10.0;

fn stack_inset(s: f64, drop: f64, w: f64, h: f64, side: u8, t: f64) -> f64 {
    let sideways = side & 1 == 1;
    let half = (if sideways { h } else { w }) / 2.0;
    let at = js_min(half, js_max(-half, t));
    let lo = |i: f64| {
        if sideways {
            -h / 2.0 + i * s
        } else {
            -w / 2.0 + (2.0 - i) * s
        }
    };
    let hi = |i: f64| {
        if sideways {
            h / 2.0 - (2.0 - i) * s - drop
        } else {
            w / 2.0 - i * s
        }
    };
    let back = side == 0 || side == 1;
    let mut best = if back { 0.0 } else { 2.0 };
    let mut gap = f64::INFINITY;
    for k in 0..3 {
        let i = if back { k as f64 } else { 2.0 - k as f64 };
        let g = js_max(js_max(lo(i) - at, at - hi(i)), 0.0);
        if g < gap {
            gap = g;
            best = i;
        }
    }
    if back {
        best * s
    } else {
        (2.0 - best) * s
    }
}

fn stacked_document_bottom(s: f64, w: f64, h: f64, t: f64) -> f64 {
    let half = (w - 2.0 * s) / 2.0;
    let at = js_min(w / 2.0, js_max(-w / 2.0, t));
    let mut lowest = f64::NEG_INFINITY;
    for i in 0..3 {
        let i = i as f64;
        let x = at - (1.0 - i) * s;
        if x.abs() > half {
            continue;
        }
        lowest = js_max(
            lowest,
            h / 2.0 - WAVE_DEPTH - (2.0 - i) * s + wave_dip(x, half),
        );
    }
    h / 2.0 - lowest
}

fn lined_cyl_span(w: f64, h: f64, s: bool) -> f64 {
    if s {
        h - 2.0 * CORNER - 20.0
    } else {
        w * 0.6
    }
}
fn lined_cyl_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    cylinder_size(tw, th, p.cylinder, 8.0, 56.0)
}
fn lined_cyl_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    draw_cylinder(w, ww, hh, 8.0, a, line);
}

/// v12 `lin-cyl`: a cylinder with a second rim.
pub(crate) static LINED_CYLINDER: Shape = Shape {
    inset: Some(cap_inset),
    span: Some(lined_cyl_span),
    size: lined_cyl_size,
    draw: lined_cyl_draw,
    ..BLANK
};

fn ellipse_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    ShapeSize::new(tw * 1.3 + 2.0 * p.node.x, th * 1.2 + 2.0 * p.node.y, 0.0)
}
fn ellipse_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    let attrs = spread(
        vec![("rx", Attr::Num(ww / 2.0)), ("ry", Attr::Num(hh / 2.0))],
        a,
    );
    w.outline(OutlineRole::Node, OutlineTag::Ellipse, &attrs);
}

/// `ellipse`.
pub(crate) static ELLIPSE: Shape = Shape {
    inset: Some(round_inset),
    span: Some(round_span),
    size: ellipse_size,
    draw: ellipse_draw,
    ..BLANK
};

fn text_size(tw: f64, th: f64, _p: &Pads) -> ShapeSize {
    ShapeSize::new(tw + 8.0, th + 8.0, 0.0)
}
fn text_draw(w: &mut SvgWriter, ww: f64, hh: f64, _a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    centred(w, ww, hh, &none_paint(), None);
}

/// `text`.
pub(crate) static TEXT: Shape = Shape {
    bare: true,
    span: Some(flat),
    size: text_size,
    draw: text_draw,
    ..BLANK
};

fn fixed14(_: f64, _: f64, _: &Pads) -> ShapeSize {
    ShapeSize::new(14.0, 14.0, 0.0)
}
fn fixed18(_: f64, _: f64, _: &Pads) -> ShapeSize {
    ShapeSize::new(18.0, 18.0, 0.0)
}
fn circle_draw(w: &mut SvgWriter, ww: f64, _hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    draw_circle(w, ww / 2.0, a, OutlineRole::Node, None, None);
}

/// `smallCircle`.
pub(crate) static SMALL_CIRCLE: Shape = Shape {
    no_label: true,
    symbol: true,
    outline: Some(circle_outline),
    inset: Some(round_inset),
    span: Some(round_span),
    size: fixed14,
    draw: circle_draw,
    ..BLANK
};

fn filled_circle_draw(
    w: &mut SvgWriter,
    ww: f64,
    _hh: f64,
    a: A<'_, '_>,
    line: A<'_, '_>,
    _p: &Pads,
) {
    let paint = [
        ("stroke", attr(a, "stroke")),
        ("stroke-width", attr(line, "stroke-width")),
        ("fill", attr(line, "stroke")),
        ("filter", attr(a, "filter")),
    ];
    draw_circle(w, ww / 2.0, &paint, OutlineRole::Node, None, None);
}

/// `filledCircle`.
pub(crate) static FILLED_CIRCLE: Shape = Shape {
    no_label: true,
    symbol: true,
    outline: Some(circle_outline),
    plain: true,
    solid: true,
    inset: Some(round_inset),
    span: Some(round_span),
    size: fixed14,
    draw: filled_circle_draw,
    ..BLANK
};

fn framed_circle_draw(
    w: &mut SvgWriter,
    ww: f64,
    _hh: f64,
    a: A<'_, '_>,
    line: A<'_, '_>,
    _p: &Pads,
) {
    draw_circle(w, ww / 2.0, a, OutlineRole::Node, None, None);
    let inner = with(line, "fill", attr(line, "stroke"));
    draw_circle(w, ww / 2.0 - 4.0, &inner, OutlineRole::Part, None, None);
}

/// `framedCircle`.
pub(crate) static FRAMED_CIRCLE: Shape = Shape {
    no_label: true,
    symbol: true,
    outline: Some(circle_outline),
    plain: true,
    solid: true,
    inset: Some(round_inset),
    span: Some(round_span),
    size: fixed18,
    draw: framed_circle_draw,
    ..BLANK
};

fn narrow(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w }) - 8.0
}

fn fork_outline(w: f64, h: f64, _p: &Pads) -> Vec<Vec<f64>> {
    vec![vec![
        -w / 2.0,
        -h / 2.0,
        w / 2.0,
        -h / 2.0,
        w / 2.0,
        h / 2.0,
        -w / 2.0,
        h / 2.0,
    ]]
}
fn fork_size(_: f64, _: f64, _: &Pads) -> ShapeSize {
    ShapeSize::new(70.0, 10.0, 0.0)
}
fn fork_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    let mut paint = line.to_vec();
    set_attr(&mut paint, "stroke", attr(a, "stroke"));
    set_attr(&mut paint, "fill", attr(line, "stroke"));
    set_attr(&mut paint, "filter", attr(a, "filter"));
    centred(w, ww, hh, &paint, Some(2.0));
}

/// `fork`: v12 forkJoin.
pub(crate) static FORK: Shape = Shape {
    no_label: true,
    symbol: true,
    outline: Some(fork_outline),
    plain: true,
    solid: true,
    span: Some(narrow),
    size: fork_size,
    draw: fork_draw,
    ..BLANK
};

fn hourglass_points(w: f64, h: f64, _p: &Pads) -> Vec<f64> {
    vec![
        -w / 2.0,
        -h / 2.0,
        w / 2.0,
        -h / 2.0,
        -w / 2.0,
        h / 2.0,
        w / 2.0,
        h / 2.0,
    ]
}
fn hourglass_inset(w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    polygon_inset(&hourglass_points(w, h, p), w, h, side, t)
}
fn hourglass_size(_: f64, _: f64, _: &Pads) -> ShapeSize {
    ShapeSize::new(32.0, 40.0, 0.0)
}
fn hourglass_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, p: &Pads) {
    poly(w, hourglass_points(ww, hh, p), a);
}

/// `hourglass`.
pub(crate) static HOURGLASS: Shape = Shape {
    no_label: true,
    symbol: true,
    points: Some(hourglass_points),
    inset: Some(hourglass_inset),
    span: Some(narrow),
    size: hourglass_size,
    draw: hourglass_draw,
    ..BLANK
};

fn bolt_points(w: f64, h: f64, _p: &Pads) -> Vec<f64> {
    vec![
        w * 0.15,
        -h / 2.0,
        -w / 2.0,
        h * 0.08,
        -w * 0.05,
        h * 0.08,
        -w * 0.15,
        h / 2.0,
        w / 2.0,
        -h * 0.08,
        w * 0.05,
        -h * 0.08,
    ]
}
fn bolt_inset(w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    polygon_inset(&bolt_points(w, h, p), w, h, side, t)
}
fn bolt_size(_: f64, _: f64, _: &Pads) -> ShapeSize {
    ShapeSize::new(36.0, 56.0, 0.0)
}
fn bolt_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, p: &Pads) {
    poly(w, bolt_points(ww, hh, p), a);
}

/// `bolt`.
pub(crate) static BOLT: Shape = Shape {
    no_label: true,
    symbol: true,
    points: Some(bolt_points),
    size: bolt_size,
    inset: Some(bolt_inset),
    span: Some(round_span),
    draw: bolt_draw,
    ..BLANK
};

fn fixed44(_: f64, _: f64, _: &Pads) -> ShapeSize {
    ShapeSize::new(44.0, 44.0, 0.0)
}
fn crossed_circle_draw(
    w: &mut SvgWriter,
    ww: f64,
    _hh: f64,
    a: A<'_, '_>,
    line: A<'_, '_>,
    _p: &Pads,
) {
    let k = (ww / 2.0) * std::f64::consts::FRAC_1_SQRT_2;
    draw_circle(w, ww / 2.0, a, OutlineRole::Node, None, None);
    lines(w, &[-k, -k, k, k, k, -k, -k, k], line);
}

/// `crossedCircle`.
pub(crate) static CROSSED_CIRCLE: Shape = Shape {
    no_label: true,
    symbol: true,
    outline: Some(circle_outline),
    inset: Some(round_inset),
    span: Some(round_span),
    size: fixed44,
    draw: crossed_circle_draw,
    ..BLANK
};

fn fixed28(_: f64, _: f64, _: &Pads) -> ShapeSize {
    ShapeSize::new(28.0, 28.0, 0.0)
}
fn choice_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, p: &Pads) {
    poly(w, rhombus_points(ww, hh, p), a);
}

/// v12's `choice` (state diagrams): a small diamond without a label.
pub(crate) static CHOICE: Shape = Shape {
    no_label: true,
    symbol: true,
    inset: Some(rhombus_inset),
    span: Some(round_span),
    size: fixed28,
    points: Some(rhombus_points),
    draw: choice_draw,
    ..BLANK
};

fn fixed2(_: f64, _: f64, _: &Pads) -> ShapeSize {
    ShapeSize::new(2.0, 2.0, 0.0)
}
fn nothing(_: &mut SvgWriter, _: f64, _: f64, _: A<'_, '_>, _: A<'_, '_>, _: &Pads) {}

/// v12's `anchor`: a point edges can meet, drawn as nothing.
pub(crate) static ANCHOR: Shape = Shape {
    no_label: true,
    symbol: true,
    bare: true,
    size: fixed2,
    draw: nothing,
    ..BLANK
};

fn notched_rect_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    let x = ww / 2.0;
    let y = hh / 2.0;
    poly(w, vec![-x + 10.0, -y, x, -y, x, y, -x, y, -x, -y + 10.0], a);
}

/// `notchedRect`.
pub(crate) static NOTCHED_RECT: Shape = Shape {
    size: box_size,
    span: Some(flat),
    draw: notched_rect_draw,
    ..BLANK
};

fn notched_pentagon_draw(
    w: &mut SvgWriter,
    ww: f64,
    hh: f64,
    a: A<'_, '_>,
    _l: A<'_, '_>,
    _p: &Pads,
) {
    let x = ww / 2.0;
    let y = hh / 2.0;
    poly(
        w,
        vec![
            -x + 10.0,
            -y,
            x - 10.0,
            -y,
            x,
            -y + 10.0,
            x,
            y,
            -x,
            y,
            -x,
            -y + 10.0,
        ],
        a,
    );
}

/// `notchedPentagon`.
pub(crate) static NOTCHED_PENTAGON: Shape = Shape {
    span: Some(flat),
    size: box_size,
    draw: notched_pentagon_draw,
    ..BLANK
};

fn lined_rect_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 8.0, 0.0, 0.0, 0.0)
}
fn lined_rect_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    centred(w, ww, hh, a, None);
    lines(
        w,
        &[-ww / 2.0 + 8.0, -hh / 2.0, -ww / 2.0 + 8.0, hh / 2.0],
        line,
    );
}

/// `linedRect`.
pub(crate) static LINED_RECT: Shape = Shape {
    plain: true,
    span: Some(flat),
    size: lined_rect_size,
    draw: lined_rect_draw,
    ..BLANK
};

fn divided_rect_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 0.0, 8.0, 4.0, 0.0)
}
fn divided_rect_draw(
    w: &mut SvgWriter,
    ww: f64,
    hh: f64,
    a: A<'_, '_>,
    line: A<'_, '_>,
    _p: &Pads,
) {
    centred(w, ww, hh, a, None);
    lines(
        w,
        &[-ww / 2.0, -hh / 2.0 + 8.0, ww / 2.0, -hh / 2.0 + 8.0],
        line,
    );
}

/// `dividedRect`.
pub(crate) static DIVIDED_RECT: Shape = Shape {
    plain: true,
    span: Some(flat),
    size: divided_rect_size,
    draw: divided_rect_draw,
    ..BLANK
};

fn window_pane_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 8.0, 8.0, 4.0, 0.0)
}
fn window_pane_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    centred(w, ww, hh, a, None);
    lines(
        w,
        &[
            -ww / 2.0 + 8.0,
            -hh / 2.0,
            -ww / 2.0 + 8.0,
            hh / 2.0,
            -ww / 2.0,
            -hh / 2.0 + 8.0,
            ww / 2.0,
            -hh / 2.0 + 8.0,
        ],
        line,
    );
}

/// `windowPane`.
pub(crate) static WINDOW_PANE: Shape = Shape {
    span: Some(flat),
    size: window_pane_size,
    draw: window_pane_draw,
    ..BLANK
};

fn tagged_rect_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    centred(w, ww, hh, a, None);
    lines(
        w,
        &[ww / 2.0 - 12.0, hh / 2.0, ww / 2.0, hh / 2.0 - 12.0],
        line,
    );
}

/// `taggedRect`.
pub(crate) static TAGGED_RECT: Shape = Shape {
    size: box_size,
    span: Some(flat),
    draw: tagged_rect_draw,
    ..BLANK
};

fn stacked_rect_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    stack_inset(STACK_RECT, 0.0, w, h, side, t)
}
fn stacked_rect_span(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w }) - 2.0 * CORNER - 2.0 * STACK_RECT
}
fn stacked_rect_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    ShapeSize {
        dx: Some(-STACK_RECT),
        ..grown(
            tw,
            th,
            p,
            2.0 * STACK_RECT,
            2.0 * STACK_RECT,
            STACK_RECT,
            0.0,
        )
    }
}
fn stacked_rect_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    let s = STACK_RECT;
    for i in 0..3 {
        let i = f64::from(i);
        draw_rect(
            w,
            RectAt {
                x: -ww / 2.0 + (2.0 - i) * s,
                y: -hh / 2.0 + i * s,
                width: ww - 2.0 * s,
                height: hh - 2.0 * s,
                rx: None,
            },
            a,
        );
    }
}

/// `stackedRect`.
pub(crate) static STACKED_RECT: Shape = Shape {
    inset: Some(stacked_rect_inset),
    span: Some(stacked_rect_span),
    size: stacked_rect_size,
    draw: stacked_rect_draw,
    ..BLANK
};

fn triangle_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    tri_inset(false, w, h, side, t)
}
fn triangle_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    tri_size(tw, th, false, p.pad)
}
fn triangle_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    poly(
        w,
        vec![0.0, -hh / 2.0, ww / 2.0, hh / 2.0, -ww / 2.0, hh / 2.0],
        a,
    );
}

/// `triangle`.
pub(crate) static TRIANGLE: Shape = Shape {
    inset: Some(triangle_inset),
    span: Some(flat),
    size: triangle_size,
    draw: triangle_draw,
    ..BLANK
};

fn flipped_triangle_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    tri_inset(true, w, h, side, t)
}
fn flipped_triangle_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    tri_size(tw, th, true, p.pad)
}
fn flipped_triangle_draw(
    w: &mut SvgWriter,
    ww: f64,
    hh: f64,
    a: A<'_, '_>,
    _l: A<'_, '_>,
    _p: &Pads,
) {
    poly(
        w,
        vec![-ww / 2.0, -hh / 2.0, ww / 2.0, -hh / 2.0, 0.0, hh / 2.0],
        a,
    );
}

/// `flippedTriangle`.
pub(crate) static FLIPPED_TRIANGLE: Shape = Shape {
    inset: Some(flipped_triangle_inset),
    span: Some(flat),
    size: flipped_triangle_size,
    draw: flipped_triangle_draw,
    ..BLANK
};

fn sloped_rect_inset(w: f64, _h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    if side != 0 {
        0.0
    } else {
        5.0 - (10.0 * js_max(-w / 2.0, js_min(w / 2.0, t))) / w
    }
}
fn sloped_rect_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 0.0, 10.0, 5.0, 0.0)
}
fn sloped_rect_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    poly(
        w,
        vec![
            -ww / 2.0,
            -hh / 2.0 + 10.0,
            ww / 2.0,
            -hh / 2.0,
            ww / 2.0,
            hh / 2.0,
            -ww / 2.0,
            hh / 2.0,
        ],
        a,
    );
}

/// `slopedRect`.
pub(crate) static SLOPED_RECT: Shape = Shape {
    inset: Some(sloped_rect_inset),
    span: Some(flat),
    size: sloped_rect_size,
    draw: sloped_rect_draw,
    ..BLANK
};

fn delay_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    let r = h / 2.0;
    if side == 3 {
        return 0.0;
    }
    if side == 1 {
        bulge(t, r, r)
    } else {
        bulge(js_max(0.0, t - w / 2.0 + r), r, r)
    }
}
fn delay_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 0.0, 0.0, 0.0, 0.25)
}
fn delay_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    let r = hh / 2.0;
    let d = PathBuilder::new()
        .move_to(-ww / 2.0, -r)
        .line_to(ww / 2.0 - r, -r)
        .arc_to(r, r, 0.0, false, true, ww / 2.0 - r, r)
        .line_to(-ww / 2.0, r)
        .close()
        .done();
    path_outline(w, d, a);
}

/// `delay`.
pub(crate) static DELAY: Shape = Shape {
    inset: Some(delay_inset),
    span: Some(flat),
    size: delay_size,
    draw: delay_draw,
    ..BLANK
};

fn h_cyl_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    let rx = queue_rx(h);
    if side & 1 != 0 {
        bulge(t, h / 2.0, rx)
    } else {
        bulge(js_max(0.0, t.abs() - w / 2.0 + rx), rx, h / 2.0)
    }
}
fn h_cyl_span(w: f64, h: f64, s: bool) -> f64 {
    if s {
        h * 0.6
    } else {
        w - 2.0 * CORNER
    }
}
fn h_cyl_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    let h = th + 2.0 * p.node.y;
    ShapeSize::new(tw + 2.0 * p.node.x + 2.0 * queue_rx(h), h, 0.0)
}
fn h_cyl_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    let ry = hh / 2.0;
    let rx = queue_rx(hh);
    let barrel = Barrel {
        left: -ww / 2.0 + rx,
        right: ww / 2.0 - rx,
        top: -ry,
        bottom: ry,
        rx,
        ry,
    };
    path_outline(w, queue_path(&barrel), a);
    let mut attrs = spread(vec![("d", Attr::Owned(queue_rim(&barrel)))], line);
    set_attr(&mut attrs, "fill", Attr::Str("none"));
    w.outline(OutlineRole::Divider, OutlineTag::Path, &attrs);
}

/// v12 `h-cyl`: a cylinder on its side.
pub(crate) static HORIZONTAL_CYLINDER: Shape = Shape {
    inset: Some(h_cyl_inset),
    span: Some(h_cyl_span),
    size: h_cyl_size,
    draw: h_cyl_draw,
    ..BLANK
};

fn curved_trapezoid_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    let k = h * 0.3;
    let x = w / 2.0;
    let y = h / 2.0;
    if side & 1 != 0 {
        return if side == 1 {
            bulge(t, y, k)
        } else {
            k * js_min(1.0, t.abs() / y)
        };
    }
    if t < k - x {
        js_min(y, (y * (k - x - t)) / k)
    } else {
        bulge(js_max(0.0, t - x + k), k, y)
    }
}
fn curved_trapezoid_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 0.0, 0.0, 0.0, 0.6)
}
fn curved_trapezoid_draw(
    w: &mut SvgWriter,
    ww: f64,
    hh: f64,
    a: A<'_, '_>,
    _l: A<'_, '_>,
    _p: &Pads,
) {
    let x = ww / 2.0;
    let y = hh / 2.0;
    let k = hh * 0.3;
    let d = PathBuilder::new()
        .move_to(-x + k, -y)
        .line_to(x - k, -y)
        .arc_to(k, y, 0.0, false, true, x - k, y)
        .line_to(-x + k, y)
        .line_to(-x, 0.0)
        .close()
        .done();
    path_outline(w, d, a);
}

/// `curvedTrapezoid`.
pub(crate) static CURVED_TRAPEZOID: Shape = Shape {
    inset: Some(curved_trapezoid_inset),
    span: Some(flat),
    size: curved_trapezoid_size,
    draw: curved_trapezoid_draw,
    ..BLANK
};

fn bow_rect_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 0.0, 0.0, 0.0, 0.4)
}
fn bow_rect_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    let k = h * 0.2;
    if side & 1 != 0 {
        return if side == 1 {
            k - bulge(t, h / 2.0, k)
        } else {
            bulge(t, h / 2.0, k)
        };
    }
    bulge(js_min(0.0, t + w / 2.0 - k), k, h / 2.0)
}
fn bow_rect_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    let x = ww / 2.0;
    let y = hh / 2.0;
    let k = hh * 0.2;
    let d = PathBuilder::new()
        .move_to(-x + k, -y)
        .line_to(x, -y)
        .arc_to(k, y, 0.0, false, false, x, y)
        .line_to(-x + k, y)
        .arc_to(k, y, 0.0, false, true, -x + k, -y)
        .close()
        .done();
    path_outline(w, d, a);
}

/// `bowRect`.
pub(crate) static BOW_RECT: Shape = Shape {
    size: bow_rect_size,
    inset: Some(bow_rect_inset),
    span: Some(flat),
    draw: bow_rect_draw,
    ..BLANK
};

fn doc_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 0.0, 10.0, -5.0, 0.0)
}
fn doc_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    wave(w, ww, hh, a);
}

/// v12 `doc`: a box whose bottom is a wave.
pub(crate) static DOC: Shape = Shape {
    inset: Some(wave_inset),
    span: Some(flat),
    size: doc_size,
    draw: doc_draw,
    ..BLANK
};

fn tagged_doc_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    wave(w, ww, hh, a);
    lines(
        w,
        &[ww / 2.0 - 12.0, hh / 2.0 - 14.0, ww / 2.0, hh / 2.0 - 26.0],
        line,
    );
}

/// `taggedDocument`.
pub(crate) static TAGGED_DOCUMENT: Shape = Shape {
    inset: Some(wave_inset),
    span: Some(flat),
    size: doc_size,
    draw: tagged_doc_draw,
    ..BLANK
};

fn stacked_doc_span(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w }) - 2.0 * CORNER - 2.0 * STACK_DOC
}
fn stacked_doc_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    if side == 2 {
        stacked_document_bottom(STACK_DOC, w, h, t)
    } else {
        stack_inset(STACK_DOC, WAVE_DEPTH, w, h, side, t)
    }
}
fn stacked_doc_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    ShapeSize {
        dx: Some(-STACK_DOC),
        ..grown(
            tw,
            th,
            p,
            2.0 * STACK_DOC,
            2.0 * STACK_DOC + WAVE_DEPTH,
            STACK_DOC - WAVE_DEPTH / 2.0,
            0.0,
        )
    }
}
fn stacked_doc_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    let s = STACK_DOC;
    for i in 0..3 {
        let i = f64::from(i);
        w.open(
            "g",
            &[(
                "transform",
                Attr::Owned(translate((1.0 - i) * s, (i - 1.0) * s)),
            )],
        );
        wave(w, ww - 2.0 * s, hh - 2.0 * s, a);
        w.close();
    }
}

/// `stackedDocument`.
pub(crate) static STACKED_DOCUMENT: Shape = Shape {
    span: Some(stacked_doc_span),
    inset: Some(stacked_doc_inset),
    size: stacked_doc_size,
    draw: stacked_doc_draw,
    ..BLANK
};

fn flag_inset(w: f64, _h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    let u = js_min(1.0, (2.0 * t.abs()) / w);
    if side & 1 != 0 {
        0.0
    } else {
        8.0 + 20.0 * u * (1.0 - u) * (if (side == 0) == (t < 0.0) { -1.0 } else { 1.0 })
    }
}
fn flag_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 0.0, 16.0, 0.0, 0.0)
}
fn flag_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    let x = ww / 2.0;
    let y = hh / 2.0 - 8.0;
    let q = ww / 4.0;
    let d = PathBuilder::new()
        .move_to(-x, -y)
        .quad_to(-x + q, -y - 10.0, 0.0, -y)
        .quad_to(x - q, -y + 10.0, x, -y)
        .line_to(x, y)
        .quad_to(x - q, y + 10.0, 0.0, y)
        .quad_to(-x + q, y - 10.0, -x, y)
        .close()
        .done();
    path_outline(w, d, a);
}

/// `flag`.
pub(crate) static FLAG: Shape = Shape {
    inset: Some(flag_inset),
    span: Some(flat),
    size: flag_size,
    draw: flag_draw,
    ..BLANK
};

fn brace_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 12.0, 0.0, 0.0, 0.0)
}
fn braces_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 24.0, 0.0, 0.0, 0.0)
}
fn brace_left_draw(w: &mut SvgWriter, ww: f64, hh: f64, _a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    centred(w, ww, hh, &none_paint(), None);
    brace(w, -ww / 2.0 + 12.0, hh, -1.0, line);
}
fn brace_right_draw(
    w: &mut SvgWriter,
    ww: f64,
    hh: f64,
    _a: A<'_, '_>,
    line: A<'_, '_>,
    _p: &Pads,
) {
    centred(w, ww, hh, &none_paint(), None);
    brace(w, ww / 2.0 - 12.0, hh, 1.0, line);
}
fn braces_draw(w: &mut SvgWriter, ww: f64, hh: f64, _a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    centred(w, ww, hh, &none_paint(), None);
    brace(w, -ww / 2.0 + 12.0, hh, -1.0, line);
    brace(w, ww / 2.0 - 12.0, hh, 1.0, line);
}

/// `braceLeft`.
pub(crate) static BRACE_LEFT: Shape = Shape {
    bare: true,
    span: Some(flat),
    size: brace_size,
    draw: brace_left_draw,
    ..BLANK
};

/// `braceRight`.
pub(crate) static BRACE_RIGHT: Shape = Shape {
    bare: true,
    span: Some(flat),
    size: brace_size,
    draw: brace_right_draw,
    ..BLANK
};

/// `braces`.
pub(crate) static BRACES: Shape = Shape {
    bare: true,
    span: Some(flat),
    size: braces_size,
    draw: braces_draw,
    ..BLANK
};

fn datastore_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    let fill = with(a, "stroke", Attr::Str("none"));
    centred(w, ww, hh, &fill, None);
    lines(
        w,
        &[
            -ww / 2.0,
            -hh / 2.0,
            ww / 2.0,
            -hh / 2.0,
            -ww / 2.0,
            hh / 2.0,
            ww / 2.0,
            hh / 2.0,
        ],
        line,
    );
}

/// `datastore`.
pub(crate) static DATASTORE: Shape = Shape {
    size: box_size,
    span: Some(flat),
    draw: datastore_draw,
    ..BLANK
};

fn folder_points(w: f64, h: f64, _p: &Pads) -> Vec<f64> {
    let x = w / 2.0;
    let y = h / 2.0;
    let tab = js_min(w * 0.4, 48.0);
    vec![
        -x,
        -y,
        -x + tab,
        -y,
        -x + tab + 8.0,
        -y + 8.0,
        x,
        -y + 8.0,
        x,
        y,
        -x,
        y,
    ]
}
fn folder_inset(w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    polygon_inset(&folder_points(w, h, p), w, h, side, t)
}
fn folder_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    ShapeSize::new(
        js_max(tw + 2.0 * p.node.x, 64.0),
        th + 2.0 * p.node.y + 8.0,
        4.0,
    )
}
fn folder_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, p: &Pads) {
    poly(w, folder_points(ww, hh, p), a);
}

/// `folder`.
pub(crate) static FOLDER: Shape = Shape {
    inset: Some(folder_inset),
    span: Some(flat),
    size: folder_size,
    draw: folder_draw,
    ..BLANK
};

fn bucket_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 20.0, 10.0, 3.0, 0.0)
}
fn bucket_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    if side & 1 != 0 {
        return (js_min(1.0, js_max(0.0, (t + h / 2.0 - 5.0) / (h - 10.0))) * h) / 6.0;
    }
    bulge(
        t,
        if side != 0 {
            w / 2.0 - h / 6.0
        } else {
            w / 2.0
        },
        5.0,
    )
}
fn bucket_span(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w - h / 3.0 }) - 2.0 * CORNER
}
fn bucket_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    let x = ww / 2.0;
    let y = hh / 2.0;
    let t = hh / 6.0;
    let d = PathBuilder::new()
        .move_to(-x, -y + 5.0)
        .arc_to(x, 5.0, 0.0, false, true, x, -y + 5.0)
        .line_to(x - t, y - 5.0)
        .arc_to(x - t, 5.0, 0.0, false, true, -x + t, y - 5.0)
        .close()
        .done();
    path_outline(w, d, a);
    let e = PathBuilder::new()
        .move_to(-x, -y + 5.0)
        .arc_to(x, 5.0, 0.0, false, false, x, -y + 5.0)
        .done();
    let mut attrs = spread(vec![("d", Attr::Owned(e))], line);
    set_attr(&mut attrs, "fill", Attr::Str("none"));
    w.outline(OutlineRole::Divider, OutlineTag::Path, &attrs);
}

/// `bucket`.
pub(crate) static BUCKET: Shape = Shape {
    size: bucket_size,
    inset: Some(bucket_inset),
    span: Some(bucket_span),
    draw: bucket_draw,
    ..BLANK
};

fn window_size(tw: f64, th: f64, p: &Pads, band: f64) -> ShapeSize {
    ShapeSize::new(
        js_max(tw + 2.0 * p.pad, 90.0),
        th + 2.0 * p.pad + band,
        band / 2.0,
    )
}
fn terminal_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    window_size(tw, th, p, 20.0)
}
fn terminal_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    centred(w, ww, hh, a, Some(12.0));
    w.open(
        "text",
        &[
            ("x", Attr::Num(-ww / 2.0 + 12.0)),
            ("y", Attr::Num(-hh / 2.0 + 16.0)),
            ("font-family", Attr::Str("monospace")),
            ("font-weight", Attr::Str("bold")),
            ("font-size", Attr::Num(14.0)),
            ("fill", attr(line, "stroke")),
        ],
    );
    w.text(">_");
    w.close();
}

/// v12 `consoleWindow`.
pub(crate) static TERMINAL: Shape = Shape {
    plain: true,
    span: Some(flat),
    size: terminal_size,
    draw: terminal_draw,
    ..BLANK
};

fn browser_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    window_size(tw, th, p, 18.0)
}
fn browser_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, line: A<'_, '_>, _p: &Pads) {
    let x = -ww / 2.0;
    let y = -hh / 2.0;
    centred(w, ww, hh, a, Some(12.0));
    lines(w, &[x, y + 18.0, -x, y + 18.0], line);
    let stroke = attr(line, "stroke");
    for i in 0..3 {
        draw_circle(
            w,
            2.5,
            &[("fill", stroke.clone()), ("stroke", Attr::Str("none"))],
            OutlineRole::Mark,
            Some(x + 12.0 + f64::from(i) * 9.0),
            Some(y + 9.0),
        );
    }
    let mut attrs = spread(
        vec![
            ("x", Attr::Num(x + 44.0)),
            ("y", Attr::Num(y + 4.0)),
            ("width", Attr::Num(js_max(ww - 56.0, 10.0))),
            ("height", Attr::Num(10.0)),
            ("rx", Attr::Num(3.0)),
        ],
        line,
    );
    set_attr(&mut attrs, "fill", Attr::Str("none"));
    set_attr(&mut attrs, "opacity", Attr::Num(0.6));
    w.outline(OutlineRole::Divider, OutlineTag::Rect, &attrs);
}

/// v12 `browser`.
pub(crate) static BROWSER: Shape = Shape {
    plain: true,
    span: Some(flat),
    size: browser_size,
    draw: browser_draw,
    ..BLANK
};

fn person_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    let (r, body_top) = person_figure(w, h);
    let k = js_min(CORNER, body_top + CORNER - t);
    if side & 1 != 0 {
        return if k > 0.0 {
            CORNER - (CORNER * CORNER - k * k).sqrt()
        } else {
            0.0
        };
    }
    if side != 0 {
        return 0.0;
    }
    if t.abs() < r {
        bulge(t, r, r)
    } else {
        body_top + h / 2.0
    }
}
fn person_span(w: f64, h: f64, s: bool) -> f64 {
    let (r, body_top) = person_figure(w, h);
    if s {
        -2.0 * body_top - CORNER
    } else {
        1.2 * r
    }
}
fn person_sz(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    let w = js_max(tw + 2.0 * p.node.x, 56.0);
    let (h, dy) = person_size(w, th + 2.0 * p.node.y);
    ShapeSize::new(w, h, dy)
}
fn person_outline(w: f64, h: f64, _p: &Pads) -> Vec<Vec<f64>> {
    let (r, body_top) = person_figure(w, h);
    vec![
        ellipse_polygon(0.0, -h / 2.0 + r, r, r, 64),
        rounded_rect_polygon(-w / 2.0, body_top, w, h / 2.0 - body_top, CORNER),
    ]
}
fn person_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    let (r, body_top) = person_figure(ww, hh);
    draw_rect(
        w,
        RectAt {
            x: -ww / 2.0,
            y: body_top,
            width: ww,
            height: hh / 2.0 - body_top,
            rx: Some(CORNER),
        },
        a,
    );
    draw_circle(w, r, a, OutlineRole::Node, None, Some(-hh / 2.0 + r));
}

/// `person`: a head over a body (#683).
pub(crate) static PERSON: Shape = Shape {
    inset: Some(person_inset),
    span: Some(person_span),
    size: person_sz,
    outline: Some(person_outline),
    draw: person_draw,
    ..BLANK
};

fn bang_points(w: f64, h: f64) -> Vec<f64> {
    let mut pts = Vec::with_capacity(56);
    for i in 0..28 {
        let angle = (std::f64::consts::PI * f64::from(i)) / 14.0 - std::f64::consts::PI / 2.0;
        let k = if i % 2 == 0 { 1.0 } else { 0.82 };
        pts.push(fdlibm::cos(angle) * (w / 2.0) * k);
        pts.push(fdlibm::sin(angle) * (h / 2.0) * k);
    }
    pts
}
fn bang_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    grown(tw, th, p, 28.0, 24.0, 0.0, 0.0)
}
fn bang_inset(w: f64, h: f64, side: u8, t: f64, _p: &Pads) -> f64 {
    let tips: Vec<f64> = bang_points(w, h)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % 4 < 2)
        .map(|(_, v)| v)
        .collect();
    polygon_inset(&tips, w, h, side, t)
}
fn bang_outline(w: f64, h: f64, _p: &Pads) -> Vec<Vec<f64>> {
    vec![bang_points(w, h)]
}
fn bang_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, _p: &Pads) {
    poly(w, bang_points(ww, hh), a);
}

/// `bang`.
pub(crate) static BANG: Shape = Shape {
    size: bang_size,
    inset: Some(bang_inset),
    span: Some(round_span),
    outline: Some(bang_outline),
    draw: bang_draw,
    ..BLANK
};

/// `placedCloud`: v12's cloud round a frame and how far it moves to centre its box at 0.
fn placed_cloud(f: Frame) -> (Outline, OBox, f64, f64) {
    let o = cloud_outline(f.w, f.h);
    let b = outline_box(&o);
    let (dx, dy) = (-(b.x0 + b.x1) / 2.0, -(b.y0 + b.y1) / 2.0);
    (o, b, dx, dy)
}

fn frame_of(w: f64, h: f64, p: &Pads) -> Frame {
    p.frame.unwrap_or(Frame { w, h })
}

fn cloud_size(tw: f64, th: f64, p: &Pads) -> ShapeSize {
    let frame = Frame {
        w: tw + p.pad,
        h: th + p.pad,
    };
    let (_, b, dx, dy) = placed_cloud(frame);
    ShapeSize {
        w: b.x1 - b.x0,
        h: b.y1 - b.y0,
        dx: Some(dx),
        dy,
        frame: Some(frame),
    }
}
fn cloud_inset(w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    let (o, _, dx, dy) = placed_cloud(frame_of(w, h, p));
    polygon_inset(&outline_points(&o, 16, dx, dy), w, h, side, t)
}
fn cloud_outline_of(w: f64, h: f64, p: &Pads) -> Vec<Vec<f64>> {
    let (o, _, dx, dy) = placed_cloud(frame_of(w, h, p));
    vec![outline_points(&o, 64, dx, dy)]
}
fn cloud_draw(w: &mut SvgWriter, ww: f64, hh: f64, a: A<'_, '_>, _l: A<'_, '_>, p: &Pads) {
    let (o, _, dx, dy) = placed_cloud(frame_of(ww, hh, p));
    let mut d = PathBuilder::new();
    d.move_to(o.start.0 + dx, o.start.1 + dy);
    for c in &o.arcs {
        d.arc_to(c.rx, c.ry, c.rotation, c.large, c.sweep, c.x + dx, c.y + dy);
    }
    let d = d.close().done();
    path_outline(w, d, a);
}

/// v12 `cloud`: ten arcs round the label and its padding.
pub(crate) static CLOUD: Shape = Shape {
    size: cloud_size,
    inset: Some(cloud_inset),
    outline: Some(cloud_outline_of),
    span: Some(round_span),
    draw: cloud_draw,
    ..BLANK
};
