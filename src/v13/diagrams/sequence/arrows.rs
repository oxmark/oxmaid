//! Messages: the line or self loop, its arrowheads as inline polygons, the central-connection
//! circles and the sequence number badge: `src/render/arrows.ts`.
//! The head shapes are v12's marker paths, placed and turned the way the browser placed them.

use std::collections::HashMap;

use super::layout::{
    MessageLayout, CENTRAL_NUMBER_OFFSET, CENTRAL_RADIUS, NUMBER_BASELINE,
    NUMBER_CENTRAL_FROM_SHIFT, NUMBER_CENTRAL_REVERSE_SHIFT, NUMBER_CENTRAL_SHIFT,
    NUMBER_FONT_SIZES, NUMBER_RADIUS, NUMBER_SELF_SHIFT, NUMBER_SHIFT,
};
use super::{Central, Head};
use crate::jsmath;
use crate::v13::core::svg::escape::num_into;
use crate::v13::core::svg::path::PathBuilder;
use crate::v13::core::svg::{js_number, SvgWriter};

type Point = (f64, f64);

/// The message line's width, which `strokeWidth` markers scale with.
pub(crate) const MESSAGE_STROKE: f64 = 1.5;
const DOTTED: &str = "3, 3";
/// v12's curved self message: its second control point is 1.5 drops below the start.
const SELF_CURVE_C2_DROP: f64 = 1.5;
const NUMBER_SHORT: usize = 3;
const NUMBER_MEDIUM: usize = 5;

/// One v12 marker: its outline (or strokes), its reference point and its scale.
struct HeadShape {
    paths: &'static [&'static [Point]],
    reference: Point,
    scale: f64,
    stroked: bool,
    stroke_width: Option<f64>,
}

fn shape(head: Head) -> HeadShape {
    match head {
        Head::Arrow => HeadShape {
            paths: &[&[(0.0, 0.0), (10.0, 5.0), (0.0, 10.0)]],
            reference: (7.9, 5.0),
            scale: 1.0,
            stroked: false,
            stroke_width: Some(1.0),
        },
        Head::Open => HeadShape {
            paths: &[&[(18.0, 7.0), (9.0, 13.0), (14.0, 7.0), (9.0, 1.0)]],
            reference: (15.5, 7.0),
            scale: MESSAGE_STROKE,
            stroked: false,
            stroke_width: None,
        },
        Head::Cross => HeadShape {
            paths: &[&[(1.0, 2.0), (6.0, 7.0)], &[(6.0, 2.0), (1.0, 7.0)]],
            reference: (4.0, 4.5),
            scale: MESSAGE_STROKE,
            stroked: true,
            stroke_width: Some((4.0 / 3.0) * MESSAGE_STROKE),
        },
        Head::SolidTop => HeadShape {
            paths: &[&[(0.0, 0.0), (10.0, 8.0), (0.0, 8.0)]],
            reference: (7.9, 7.25),
            scale: 1.0,
            stroked: false,
            stroke_width: None,
        },
        Head::SolidBottom => HeadShape {
            paths: &[&[(0.0, 0.0), (10.0, 0.0), (0.0, 8.0)]],
            reference: (7.9, 0.75),
            scale: 1.0,
            stroked: false,
            stroke_width: None,
        },
        Head::StickTop => HeadShape {
            paths: &[&[(0.0, 0.0), (7.0, 7.0)]],
            reference: (7.5, 7.0),
            scale: 1.0,
            stroked: true,
            stroke_width: Some(1.5),
        },
        Head::StickBottom => HeadShape {
            paths: &[&[(0.0, 7.0), (7.0, 0.0)]],
            reference: (7.5, 0.0),
            scale: 1.0,
            stroked: true,
            stroke_width: Some(1.5),
        },
    }
}

/// A `points` value: `x,y` pairs joined by spaces (`formatChecked`).
pub(crate) fn points_attr(numbers: &[f64]) -> String {
    let mut out = String::with_capacity(numbers.len() * 8);
    for (i, pair) in numbers.chunks_exact(2).enumerate() {
        if i > 0 {
            out.push(' ');
        }
        num_into(&mut out, pair[0]);
        out.push(',');
        num_into(&mut out, pair[1]);
    }
    out
}

/// `placePoints`: `points` in a marker's units, placed with `reference` on `at` and turned by
/// `angle` radians.
pub(crate) fn place_points(
    points: &[Point],
    reference: Point,
    scale: f64,
    at: Point,
    angle: f64,
) -> Vec<f64> {
    let cos = jsmath::cos(angle);
    let sin = jsmath::sin(angle);
    let mut out = Vec::with_capacity(points.len() * 2);
    for &(px, py) in points {
        let dx = (px - reference.0) * scale;
        let dy = (py - reference.1) * scale;
        out.push(at.0 + dx * cos - dy * sin);
        out.push(at.1 + dx * sin + dy * cos);
    }
    out
}

fn draw_head(w: &mut SvgWriter, head: Head, at: Point, angle: f64, paint: &str) {
    let h = shape(head);
    for path in h.paths {
        let points = points_attr(&place_points(path, h.reference, h.scale, at, angle));
        if h.stroked {
            w.leaf(
                "polyline",
                &[
                    ("class", "arrowhead".into()),
                    ("points", points.into()),
                    ("fill", "none".into()),
                    ("stroke", paint.into()),
                    ("stroke-width", h.stroke_width.into()),
                ],
            );
        } else {
            w.leaf(
                "polygon",
                &[
                    ("class", "arrowhead".into()),
                    ("points", points.into()),
                    ("fill", paint.into()),
                    ("stroke", h.stroke_width.map(|_| paint).into()),
                    ("stroke-width", h.stroke_width.into()),
                ],
            );
        }
    }
}

/// `MessagePaint`: the line paint and the number's fill and text paints.
pub(crate) struct MessagePaint<'a> {
    pub line: &'a str,
    pub number: Option<&'a (String, String)>,
}

/// `lineEnds`: the x a line starts and ends at, moved clear of a sequence number.
fn line_ends(m: &MessageLayout<'_>) -> (f64, f64) {
    let mut x1 = m.start_x;
    let mut x2 = m.stop_x;
    let Some((_, number_x)) = m.number else {
        return (x1, x2);
    };
    if m.self_loop.is_some() {
        return (x1, x2);
    }
    let arrow = m.msg.arrow;
    let central = m.msg.central;
    let from_circle = matches!(central, Some(Central::From | Central::Both));
    if arrow.is_bidirectional() {
        if x1 < x2 {
            x1 += 2.0 * NUMBER_SHIFT;
        } else {
            x1 -= NUMBER_SHIFT
                + if central.is_some() {
                    NUMBER_CENTRAL_SHIFT
                } else {
                    0.0
                };
            if from_circle {
                x1 -= NUMBER_CENTRAL_FROM_SHIFT;
            }
        }
    } else if arrow.is_reverse() {
        if x2 > x1 {
            x2 -= 2.0 * NUMBER_SHIFT;
        } else {
            x2 -= NUMBER_SHIFT;
            if from_circle {
                x1 -= NUMBER_CENTRAL_FROM_SHIFT;
            }
        }
        if central.is_some() {
            x2 += NUMBER_CENTRAL_REVERSE_SHIFT;
        }
    } else {
        x1 = number_x;
    }
    (x1, x2)
}

/// `drawMessageLine`: the line (or self loop) and its heads.
pub(crate) fn draw_message_line(
    w: &mut SvgWriter,
    m: &MessageLayout<'_>,
    right_angles: bool,
    paint: &MessagePaint<'_>,
) {
    let arrow = m.msg.arrow;
    let dotted = arrow.is_dotted();
    let class = if dotted {
        "messageLine1"
    } else {
        "messageLine0"
    };
    let dash: Option<&str> = dotted.then_some(DOTTED);
    let (start, end) = arrow.heads();
    if let Some((right, bottom)) = m.self_loop {
        let y = m.y;
        let x = m.start_x;
        let x0 = x + if m.number.is_some() && (start.is_some() || arrow.is_bidirectional()) {
            NUMBER_SELF_SHIFT
        } else {
            0.0
        };
        let mut p = PathBuilder::new();
        p.move_to(x0, y);
        let (end_angle, start_angle);
        if right_angles {
            p.line_to(right, y)
                .line_to(right, bottom)
                .line_to(x, bottom);
            end_angle = std::f64::consts::PI;
            start_angle = std::f64::consts::PI;
        } else {
            let drop = bottom - y;
            let c1 = (x0 + (right - x), y - drop / 2.0);
            let c2 = (right, y + drop * SELF_CURVE_C2_DROP);
            p.curve_to(c1.0, c1.1, c2.0, c2.1, x, bottom);
            end_angle = jsmath::atan2(bottom - c2.1, x - c2.0);
            start_angle = jsmath::atan2(c1.1 - y, c1.0 - x0) + std::f64::consts::PI;
        }
        w.leaf(
            "path",
            &[
                ("class", class.into()),
                ("fill", "none".into()),
                ("stroke", paint.line.into()),
                ("stroke-width", MESSAGE_STROKE.into()),
                ("stroke-dasharray", dash.into()),
                ("d", p.done().into()),
            ],
        );
        if let Some(h) = end {
            draw_head(w, h, (x, bottom), end_angle, paint.line);
        }
        if let Some(h) = start {
            draw_head(w, h, (x0, y), start_angle, paint.line);
        }
        return;
    }
    let (x1, x2) = line_ends(m);
    w.leaf(
        "line",
        &[
            ("class", class.into()),
            ("fill", "none".into()),
            ("stroke", paint.line.into()),
            ("stroke-width", MESSAGE_STROKE.into()),
            ("stroke-dasharray", dash.into()),
            ("x1", x1.into()),
            ("y1", m.y.into()),
            ("x2", x2.into()),
            ("y2", m.y.into()),
        ],
    );
    let angle = if x2 >= x1 { 0.0 } else { std::f64::consts::PI };
    if let Some(h) = end {
        draw_head(w, h, (x2, m.y), angle, paint.line);
    }
    if let Some(h) = start {
        draw_head(w, h, (x1, m.y), angle + std::f64::consts::PI, paint.line);
    }
}

/// `drawCentral`: central connection circles `()` on the lifelines.
pub(crate) fn draw_central(
    w: &mut SvgWriter,
    m: &MessageLayout<'_>,
    lifelines: &HashMap<&str, f64>,
    fill: &str,
) {
    let Some(central) = m.msg.central else {
        return;
    };
    let (Some(&from), Some(&to)) = (
        lifelines.get(m.msg.from.as_str()),
        lifelines.get(m.msg.to.as_str()),
    ) else {
        return;
    };
    let (mut from_x, mut to_x) = (from, to);
    let ltr = from_x <= to_x;
    let reverse = m.msg.arrow.is_reverse();
    let offset = if ltr {
        CENTRAL_NUMBER_OFFSET
    } else {
        -CENTRAL_NUMBER_OFFSET
    };
    if m.number.is_some() {
        match central {
            Central::To if reverse => to_x -= offset,
            Central::From if !reverse => from_x += offset,
            Central::Both => {
                if reverse {
                    to_x -= offset;
                } else {
                    from_x += offset;
                }
            }
            _ => {}
        }
    }
    let mut circle = |cx: f64| {
        w.leaf(
            "circle",
            &[
                ("class", "centralConnection".into()),
                ("cx", cx.into()),
                ("cy", m.y.into()),
                ("r", CENTRAL_RADIUS.into()),
                ("fill", fill.into()),
            ],
        );
    };
    if matches!(central, Central::From | Central::Both) {
        circle(from_x);
    }
    if matches!(central, Central::To | Central::Both) {
        circle(to_x);
    }
}

/// `drawNumber`: the autonumber badge.
pub(crate) fn draw_number(w: &mut SvgWriter, m: &MessageLayout<'_>, paint: &MessagePaint<'_>) {
    let (Some((value, x)), Some((fill, text_paint))) = (m.number, paint.number) else {
        return;
    };
    let text = js_number(value);
    let [short, medium, long] = NUMBER_FONT_SIZES;
    let len = text.encode_utf16().count();
    let size = if len > NUMBER_MEDIUM {
        long
    } else if len > NUMBER_SHORT {
        medium
    } else {
        short
    };
    w.leaf(
        "circle",
        &[
            ("class", "sequenceNumberCircle".into()),
            ("cx", x.into()),
            ("cy", m.y.into()),
            ("r", NUMBER_RADIUS.into()),
            ("fill", fill.as_str().into()),
        ],
    );
    w.open(
        "text",
        &[
            ("class", "sequenceNumber".into()),
            ("x", x.into()),
            ("y", (m.y + NUMBER_BASELINE).into()),
            ("font-size", size.into()),
            ("text-anchor", "middle".into()),
            ("fill", text_paint.as_str().into()),
        ],
    );
    w.text(&text);
    w.close();
}
