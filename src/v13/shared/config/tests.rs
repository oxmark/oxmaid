//! Replays the small shared helpers recorded from Mermaid 13.0.0 by
//! `tools/conformance/v13/kit/record-helpers.mjs` (`record.mjs helpers`): config readers, the
//! ellipsis, segment clipping, grown boxes and the palette-slot rules.

use super::readers::*;
use crate::elk::json::Json;
use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::layout::types::Size;
use crate::v13::core::text::{layout_label, FontKey, LabelOptions, Markup, Measurer};
use crate::v13::kit_replay::{each_line, num, run, same};
use crate::v13::shared::layout::graph::{clip_segment, grown_box};
use crate::v13::shared::text::truncate_line_with_ellipsis;
use crate::v13::shared::theme::{slot_outline, slot_tint};

/// A recorded value as config holds it; `{ undef: true }` is unset.
fn value(j: &Json) -> Option<Value> {
    Some(match j {
        Json::Obj(o) if o.iter().any(|(k, _)| k == "undef") => return None,
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Num(n) => Value::Num(*n),
        Json::Str(s) => match num(j) {
            Some(n) if s == "NaN" || s == "-0" || s.ends_with("Infinity") => Value::Num(n),
            _ => Value::Str(s.clone()),
        },
        Json::Arr(a) => Value::Arr(a.iter().filter_map(value).collect()),
        Json::Obj(o) => Value::Obj(Map::from_vec(
            o.iter()
                .filter_map(|(k, v)| Some((k.clone(), value(v)?)))
                .collect(),
        )),
    })
}

fn opt_same(a: Option<f64>, b: Option<&Json>) -> bool {
    match (a, b.and_then(num)) {
        (None, None) => true,
        (Some(a), Some(b)) => same(a, b),
        _ => false,
    }
}

fn replay(text: &str, file: &str) -> (usize, Vec<String>) {
    let m = Measurer::new();
    let mut bad = Vec::new();
    let mut n = 0;
    each_line(text, |i, j| {
        n += 1;
        let f = |k: &str| j.opt(k).and_then(num).unwrap_or(f64::NAN);
        let mut fail = |what: &str| bad.push(format!("{file}:{i} {what}: {j}"));
        match j.opt("k").and_then(Json::as_str).unwrap_or("") {
            "reader" => {
                let v = j
                    .as_obj()
                    .iter()
                    .find(|(k, _)| k == "v")
                    .and_then(|(_, v)| value(v));
                let v = v.as_ref();
                if let (Some(Value::Str(s)), Some(Json::Bool(b))) = (v, j.opt("numeric")) {
                    if is_numeric(s) != *b {
                        fail("NUMERIC");
                    }
                }
                if !same(js_to_number(v), f("num")) {
                    fail("Number");
                }
                if !same(raw_config_number(v, false), f("raw"))
                    || !same(raw_config_number(v, true), f("rawBlank"))
                {
                    fail("rawConfigNumber");
                }
                if !opt_same(
                    config_number(v, 0.0, 100.0, false),
                    j.opt("cfg").filter(|c| !matches!(c, Json::Null)),
                ) {
                    fail("configNumber");
                }
                if !same(font_weight_of(v, 700.0, 400.0), f("weight")) {
                    fail("fontWeightOf");
                }
                let umw = j.opt("umw").map(Json::as_arr).unwrap_or(&[]);
                let got = [
                    use_max_width(v, UseMaxWidthPolicy::NotFalse, true),
                    use_max_width(v, UseMaxWidthPolicy::Truthy, true),
                    use_max_width(v, UseMaxWidthPolicy::Boolean, false),
                ];
                if got.iter().zip(umw).any(|(g, w)| w.as_bool() != Some(*g)) {
                    fail("useMaxWidth");
                }
                if !same(read_length(v, 9.0, 1.0), f("len")) {
                    fail("lengthReader");
                }
                let mut section = Map::new();
                if let Some(v) = v {
                    section.insert("k", v.clone());
                }
                if !opt_same(
                    config_length(Some(&section), "k", Some(33.0)),
                    j.opt("lens").filter(|c| !matches!(c, Json::Null)),
                ) {
                    fail("configLengths");
                }
                if !same(
                    config_range(Some(&section), "k", 5.0, 0.0, 50.0),
                    f("range"),
                ) {
                    fail("configRanges");
                }
            }
            "ellipsis" => {
                let fj = j.opt("font").unwrap_or(&Json::Null);
                let font = FontKey {
                    family: fj.opt("family").and_then(Json::as_str).unwrap_or("").into(),
                    size: fj.opt("size").and_then(num).unwrap_or(16.0),
                    weight: fj.opt("weight").and_then(num).unwrap_or(400.0),
                };
                let raw = j.opt("raw").and_then(Json::as_str).unwrap_or("");
                let options = LabelOptions {
                    markup: Markup::Markdown,
                    ..Default::default()
                };
                let label = layout_label(raw, &font, f64::INFINITY, &m, options);
                let line = label.lines.first().cloned().unwrap_or_default();
                let allow = j.opt("allowEmpty").and_then(Json::as_bool).unwrap_or(false);
                let (runs, width) = truncate_line_with_ellipsis(&line, f("room"), &font, &m, allow);
                let want = j.opt("runs").map(Json::as_arr).unwrap_or(&[]);
                let ok = same(width, f("width"))
                    && runs.len() == want.len()
                    && runs.iter().zip(want).all(|(r, w)| {
                        let w = w.as_arr();
                        w.first().and_then(Json::as_str) == Some(r.text.as_str())
                            && w.get(1).and_then(num).is_some_and(|x| same(x, r.width))
                    });
                if !ok {
                    let got: Vec<_> = runs.iter().map(|r| (r.text.clone(), r.width)).collect();
                    fail(&format!("ellipsis got {got:?} {width}"));
                }
            }
            "clip" => {
                let xy = |k: &str| {
                    let o = j.opt(k).unwrap_or(&Json::Null);
                    (
                        o.opt("x").and_then(num).unwrap_or(0.0),
                        o.opt("y").and_then(num).unwrap_or(0.0),
                    )
                };
                let s = j.opt("s").unwrap_or(&Json::Null);
                let g = |k: &str| s.opt(k).and_then(num).unwrap_or(0.0);
                let got = clip_segment(xy("p"), xy("d"), (g("x0"), g("y0"), g("x1"), g("y1")));
                let ok = match (got, j.opt("out")) {
                    (None, Some(Json::Null) | None) => true,
                    (Some((a, b)), Some(Json::Arr(w))) => {
                        w.len() == 2
                            && w[0].as_f64().is_some_and(|x| same(a, x))
                            && num(&w[1]).is_some_and(|x| same(b, x))
                    }
                    _ => false,
                };
                if !ok {
                    fail(&format!("clipSegment got {got:?}"));
                }
            }
            "grown" => {
                let size = |o: &Json| Size {
                    width: o.opt("width").and_then(num).unwrap_or(0.0),
                    height: o.opt("height").and_then(num).unwrap_or(0.0),
                };
                let ms = size(j.opt("ms").unwrap_or(&Json::Null));
                let bx = j.opt("bx").filter(|b| !matches!(b, Json::Null)).map(size);
                let g = grown_box(ms, bx);
                let o = j.opt("out").unwrap_or(&Json::Null);
                let w = |k: &str| o.opt(k).and_then(num).unwrap_or(f64::NAN);
                if !(same(g.width, w("width"))
                    && same(g.height, w("height"))
                    && same(g.dx, w("dx"))
                    && same(g.dy, w("dy")))
                {
                    fail(&format!("grownBox got {g:?}"));
                }
            }
            "tint" => {
                let n = f("n") as usize;
                if Some(slot_tint(n, f("w")).as_str()) != j.opt("tint").and_then(Json::as_str)
                    || Some(slot_outline(n).as_str()) != j.opt("outline").and_then(Json::as_str)
                {
                    fail("tint");
                }
            }
            other => fail(&format!("unknown record {other}")),
        }
    });
    (n, bad)
}

#[test]
fn helpers_match_mermaid_13() {
    run("helpers", replay);
}
