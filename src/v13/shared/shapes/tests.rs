//! Replays every shape's size, drawing (plain and hand-drawn), insets, spans and outlines
//! recorded from Mermaid 13.0.0 by `tools/conformance/v13/kit/record.mjs shapes`.
//!
//! `tests/fixtures/v13kit/shapes.jsonl` is replayed always; set `V13_KIT_EXTRA` to a folder
//! holding more `shapes*.jsonl` files (written with a larger count) to replay them too.

use super::kit::{Frame, PadXY, Pads};
use crate::elk::json::Json;
use crate::v13::core::svg::{Attr, Attrs, SvgWriter};
use crate::v13::kit_replay::{each_line, num, nums, same};
use crate::v13::plugins::hand_drawn::HandDrawn;

fn xy(j: &Json, key: &str) -> PadXY {
    let o = j.opt(key);
    PadXY {
        x: o.and_then(|o| o.opt("x")).and_then(num).unwrap_or(f64::NAN),
        y: o.and_then(|o| o.opt("y")).and_then(num).unwrap_or(f64::NAN),
    }
}

pub(crate) fn pads_of(j: &Json) -> Pads {
    let n = |k: &str| j.opt(k).and_then(num).unwrap_or(f64::NAN);
    Pads {
        node: xy(j, "node"),
        r: n("r"),
        pad: n("pad"),
        stadium: xy(j, "stadium"),
        hexagon: xy(j, "hexagon"),
        hexagon_slant: n("hexagonSlant"),
        subroutine: xy(j, "subroutine"),
        cylinder: xy(j, "cylinder"),
        lean: xy(j, "lean"),
        odd: xy(j, "odd"),
        ring_gap: n("ringGap"),
        ring_pad: n("ringPad"),
        circle_pad: n("circlePad"),
        circle_min: n("circleMin"),
        diamond_r: j.opt("diamondR").and_then(num),
        frame: j.opt("frame").map(|f| Frame {
            w: f.opt("w").and_then(num).unwrap_or(f64::NAN),
            h: f.opt("h").and_then(num).unwrap_or(f64::NAN),
        }),
    }
}

/// A recorded attribute object as writer attributes, in its order.
pub(crate) fn attrs_of(j: &Json) -> Attrs<'_> {
    j.as_obj()
        .iter()
        .map(|(k, v)| {
            let a = match v {
                Json::Num(n) => Attr::Num(*n),
                Json::Str(s) => Attr::Str(s),
                Json::Arr(a) => Attr::Points(a.iter().filter_map(num).collect()),
                _ => Attr::None,
            };
            (k.as_str(), a)
        })
        .collect()
}

fn draw(
    shape: &super::Shape,
    w: f64,
    h: f64,
    a: &Attrs<'_>,
    line: &Attrs<'_>,
    p: &Pads,
    hand: Option<f64>,
) -> String {
    let mut wr = match hand {
        Some(seed) => SvgWriter::with_options(crate::v13::core::svg::writer::WriterOptions {
            outline: Some(std::rc::Rc::new(HandDrawn {
                seed,
                node_border: None,
            })),
            ..Default::default()
        }),
        None => SvgWriter::new(),
    };
    wr.open("g", &[]);
    (shape.draw)(&mut wr, w, h, a, line, p);
    wr.close();
    wr.finish()
}

fn replay(text: &str, file: &str) -> (usize, Vec<String>) {
    let mut bad = Vec::new();
    let mut n = 0;
    each_line(text, |i, j| {
        n += 1;
        let name = j.opt("name").and_then(Json::as_str).unwrap_or("");
        let Some(shape) = super::by_name(name) else {
            bad.push(format!("{file}:{i}: unknown shape {name}"));
            return;
        };
        let f = |k: &str| j.opt(k).and_then(num).unwrap_or(f64::NAN);
        let (tw, th, w, h) = (f("tw"), f("th"), f("W"), f("H"));
        let p = pads_of(j.opt("pads").unwrap_or(&Json::Null));
        let mut fail = |what: &str, got: String, want: String| {
            bad.push(format!(
                "{file}:{i} {name} {what}:\n  got  {got}\n  want {want}"
            ));
        };
        let size = (shape.size)(tw, th, &p);
        let js = j.opt("size").unwrap_or(&Json::Null);
        let sz = |k: &str| js.opt(k).and_then(num);
        let frame = js.opt("frame").map(|f| {
            (
                f.opt("w").and_then(num).unwrap_or(f64::NAN),
                f.opt("h").and_then(num).unwrap_or(f64::NAN),
            )
        });
        let ok = same(size.w, sz("w").unwrap_or(f64::NAN))
            && same(size.h, sz("h").unwrap_or(f64::NAN))
            && same(size.dy, sz("dy").unwrap_or(f64::NAN))
            && match (size.dx, sz("dx")) {
                (None, None) => true,
                (Some(a), Some(b)) => same(a, b),
                _ => false,
            }
            && match (size.frame, frame) {
                (None, None) => true,
                (Some(a), Some((w, h))) => same(a.w, w) && same(a.h, h),
                _ => false,
            };
        if !ok {
            fail("size", format!("{size:?}"), format!("{js:?}"));
        }
        let a = attrs_of(j.opt("a").unwrap_or(&Json::Null));
        let line = attrs_of(j.opt("line").unwrap_or(&Json::Null));
        let svg = draw(shape, w, h, &a, &line, &p, None);
        let want = j.opt("svg").and_then(Json::as_str).unwrap_or("");
        if svg != want {
            fail("svg", svg, want.to_string());
        }
        let hd = draw(shape, w, h, &a, &line, &p, Some(f("seed")));
        let want = j.opt("hd").and_then(Json::as_str).unwrap_or("");
        if hd != want {
            fail("hand-drawn", hd, want.to_string());
        }
        for c in j.opt("insets").map(Json::as_arr).unwrap_or(&[]) {
            let c = c.as_arr();
            let (side, t, want) = (
                num(&c[0]).unwrap_or(0.0) as u8,
                num(&c[1]).unwrap_or(f64::NAN),
                num(&c[2]).unwrap_or(f64::NAN),
            );
            let got = shape.inset.map_or(f64::NAN, |ins| ins(w, h, side, t, &p));
            if !same(got, want) {
                fail(
                    &format!("inset({side}, {t})"),
                    got.to_string(),
                    want.to_string(),
                );
            }
        }
        if let Some(Json::Arr(s)) = j.opt("spans") {
            for (k, sideways) in [false, true].into_iter().enumerate() {
                let got = shape.span.map_or(f64::NAN, |sp| sp(w, h, sideways));
                let want = num(&s[k]).unwrap_or(f64::NAN);
                if !same(got, want) {
                    fail(
                        &format!("span({sideways})"),
                        got.to_string(),
                        want.to_string(),
                    );
                }
            }
        }
        if let Some(Json::Arr(want)) = j.opt("points") {
            let got = shape.points.map(|pt| pt(w, h, &p)).unwrap_or_default();
            if !nums(&got, want) {
                fail("points", format!("{got:?}"), format!("{want:?}"));
            }
        }
        if let Some(Json::Arr(want)) = j.opt("outline") {
            let got = shape.outline.map(|o| o(w, h, &p)).unwrap_or_default();
            if got.len() != want.len() || got.iter().zip(want).any(|(g, w)| !nums(g, w.as_arr())) {
                fail("outline", format!("{got:?}"), "(recorded)".to_string());
            }
        }
    });
    (n, bad)
}

#[test]
fn shapes_match_mermaid_13() {
    crate::v13::kit_replay::run("shapes", replay);
}
