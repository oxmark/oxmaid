//! Replays the kit's other pure functions recorded from Mermaid 13.0.0 by
//! `tools/conformance/v13/kit/record-misc.mjs` (`record.mjs misc`): edge routes, curve names,
//! arrowhead geometry, marker trims and drawings, style declarations, text styles, font sizes,
//! icon names, node paint with gradients and the root style, and the unknown icon.

use super::arrowheads::{arrowheads, marker, marker_reach, marker_trim, LineEnd, MarkerPaint};
use super::graph::text_style;
use super::icons::normalize_icon_name;
use super::node_paint::node_paint;
use super::route::{curve_kind, curve_routing, route_path};
use super::unknown_icon::unknown_icon;
use crate::elk::json::Json;
use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::layout::types::{EdgeCurve, EdgeRouting, RoutePoint};
use crate::v13::core::svg::declarations::check_style;
use crate::v13::core::svg::{Attr, SvgWriter};
use crate::v13::core::text::font_size::font_size_px;
use crate::v13::core::text::measurer::FontKey;
use crate::v13::core::theme::{generated::THEMES, Theme, ThemeSpec};
use crate::v13::kit_replay::{each_line, num, run, same};

fn spec(name: &str) -> &'static ThemeSpec {
    THEMES
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no theme {name}"))
}

fn curve(s: &str) -> EdgeCurve {
    match s {
        "curved" => EdgeCurve::Curved,
        "linear" => EdgeCurve::Linear,
        "step" => EdgeCurve::Step,
        "stepBefore" => EdgeCurve::StepBefore,
        "stepAfter" => EdgeCurve::StepAfter,
        _ => EdgeCurve::Rounded,
    }
}

fn s<'j>(j: &'j Json, k: &str) -> &'j str {
    j.opt(k).and_then(Json::as_str).unwrap_or("")
}

fn f(j: &Json, k: &str) -> f64 {
    j.opt(k).and_then(num).unwrap_or(f64::NAN)
}

/// A recorded object of strings as pairs, in order.
fn pairs(j: Option<&Json>) -> Vec<(String, String)> {
    j.map(|j| {
        j.as_obj()
            .iter()
            .map(|(k, v)| {
                let v = match v {
                    Json::Str(s) => s.clone(),
                    other => other.to_string(),
                };
                (k.clone(), v)
            })
            .collect()
    })
    .unwrap_or_default()
}

fn owned(v: &[(&'static str, String)]) -> Vec<(String, String)> {
    v.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

fn replay(text: &str, file: &str) -> (usize, Vec<String>) {
    let mut bad = Vec::new();
    let mut n = 0;
    each_line(text, |i, j| {
        n += 1;
        let mut fail = |what: &str, got: String, want: String| {
            bad.push(format!("{file}:{i} {what}:\n  got  {got}\n  want {want}"));
        };
        match s(j, "k") {
            "route" => {
                let route: Vec<RoutePoint> = j
                    .opt("route")
                    .map(Json::as_arr)
                    .unwrap_or(&[])
                    .iter()
                    .map(|p| RoutePoint {
                        x: f(p, "x"),
                        y: f(p, "y"),
                        h: s(p, "axis") == "h",
                    })
                    .collect();
                let kind = curve(s(j, "kind"));
                let radius = j.opt("radius").and_then(num);
                let r = route_path(&route, kind, f(j, "st"), f(j, "et"), radius);
                let o = j.opt("out").unwrap_or(&Json::Null);
                let ok = r.d == s(o, "d")
                    && [
                        (r.sx, "sx"),
                        (r.sy, "sy"),
                        (r.sdx, "sdx"),
                        (r.sdy, "sdy"),
                        (r.ex, "ex"),
                        (r.ey, "ey"),
                        (r.edx, "edx"),
                        (r.edy, "edy"),
                    ]
                    .iter()
                    .all(|(g, k)| same(*g, f(o, k)));
                if !ok {
                    fail(
                        &format!("route {}", s(j, "kind")),
                        format!("{r:?}"),
                        o.to_string(),
                    );
                }
                let routing = match curve_routing(kind) {
                    EdgeRouting::Curved => "curved",
                    EdgeRouting::Stepped => "stepped",
                    EdgeRouting::Straight => "straight",
                };
                if routing != s(j, "routing") {
                    fail("routing", routing.into(), s(j, "routing").into());
                }
            }
            "curve" => {
                let got = curve_kind(j.opt("c").and_then(Json::as_str)).0.as_str();
                if got != s(j, "kind") {
                    fail("curveKind", got.into(), s(j, "kind").into());
                }
            }
            "arrowheads" => {
                let g = arrowheads(&Theme::new(spec(s(j, "theme")), None, None));
                let w = j.opt("g").unwrap_or(&Json::Null);
                let ok = [
                    (g.gap, "gap"),
                    (g.length, "length"),
                    (g.width, "width"),
                    (g.circle_size, "circleSize"),
                    (g.circle_gap, "circleGap"),
                    (g.cross_size, "crossSize"),
                    (g.cross_gap, "crossGap"),
                    (g.cross_stroke_width, "crossStrokeWidth"),
                ]
                .iter()
                .all(|(g, k)| same(*g, f(w, k)));
                if !ok {
                    fail("arrowheads", format!("{g:?}"), w.to_string());
                }
            }
            "trim" => {
                let g = arrowheads(&Theme::new(spec(s(j, "theme")), None, None));
                let kind = s(j, "type");
                let t = marker_trim(kind, &g);
                let r = marker_reach(kind, &g);
                let w = j.opt("reach").unwrap_or(&Json::Null);
                if !same(t, f(j, "trim"))
                    || !same(r.back, f(w, "back"))
                    || !same(r.side, f(w, "side"))
                {
                    fail(
                        &format!("trim {kind}"),
                        format!("{t} {r:?}"),
                        format!("{} {w}", f(j, "trim")),
                    );
                }
            }
            "marker" => {
                let g = arrowheads(&Theme::new(spec(s(j, "theme")), None, None));
                let e = j.opt("end").unwrap_or(&Json::Null);
                let end = LineEnd {
                    x: f(e, "x"),
                    y: f(e, "y"),
                    dx: f(e, "dx"),
                    dy: f(e, "dy"),
                };
                let p = j.opt("paint").unwrap_or(&Json::Null);
                let paint = MarkerPaint {
                    fill: Attr::Str(s(p, "fill")),
                    opacity: p.opt("opacity").and_then(num).map_or(Attr::None, Attr::Num),
                    fill_opacity: p
                        .opt("fill-opacity")
                        .and_then(num)
                        .map_or(Attr::None, Attr::Num),
                };
                let fade = j.opt("fade").and_then(Json::as_bool).unwrap_or(false);
                let mut w = SvgWriter::new();
                w.open("g", &[]);
                marker(&mut w, s(j, "type"), end, &paint, &g, fade);
                w.close();
                let got = w.finish();
                if got != s(j, "svg") {
                    fail("marker", got, s(j, "svg").into());
                }
            }
            "style" => {
                let decls: Vec<&str> = j
                    .opt("decls")
                    .map(Json::as_arr)
                    .unwrap_or(&[])
                    .iter()
                    .filter_map(Json::as_str)
                    .collect();
                let st = check_style(&decls, false);
                if owned(&st.shape) != pairs(j.opt("shape")) {
                    fail(
                        "style shape",
                        format!("{:?}", st.shape),
                        pairs(j.opt("shape"))
                            .iter()
                            .map(|p| format!("{p:?}"))
                            .collect(),
                    );
                }
                if owned(&st.text) != pairs(j.opt("text")) {
                    fail(
                        "style text",
                        format!("{:?}", st.text),
                        pairs(j.opt("text"))
                            .iter()
                            .map(|p| format!("{p:?}"))
                            .collect(),
                    );
                }
                let font = FontKey {
                    family: "Arimo".into(),
                    size: 16.0,
                    weight: 400.0,
                };
                let (fk, bits) = text_style(&st, &font);
                let w = j.opt("font").unwrap_or(&Json::Null);
                if fk.family != s(w, "family")
                    || !same(fk.size, f(w, "size"))
                    || !same(fk.weight, f(w, "weight"))
                    || !same(f64::from(bits), f(j, "bits"))
                {
                    fail(
                        "textStyle",
                        format!("{fk:?} {bits}"),
                        format!("{w} {}", f(j, "bits")),
                    );
                }
            }
            "fontSize" => {
                let got = font_size_px(s(j, "v"), f(j, "base"));
                let want = j.opt("px").and_then(num);
                if !match (got, want) {
                    (None, None) => true,
                    (Some(a), Some(b)) => same(a, b),
                    _ => false,
                } {
                    fail(
                        &format!("fontSizePx {:?}", s(j, "v")),
                        format!("{got:?}"),
                        format!("{want:?}"),
                    );
                }
            }
            "icon" => {
                let got = normalize_icon_name(s(j, "v"));
                let want = j.opt("name").and_then(Json::as_str).map(str::to_string);
                if got != want {
                    fail(
                        &format!("icon {:?}", s(j, "v")),
                        format!("{got:?}"),
                        format!("{want:?}"),
                    );
                }
            }
            "paint" => {
                let plain = j.opt("plain").and_then(Json::as_bool).unwrap_or(false);
                let grad = j.opt("grad").and_then(Json::as_bool).unwrap_or(false);
                let mut tv = Map::new();
                if grad {
                    tv.insert("useGradient", Value::Bool(true));
                }
                let mut theme = Theme::new(spec(s(j, "theme")), Some(&tv), None);
                theme.set_id_prefix("my-id");
                let p = node_paint(&theme, || plain);
                let mut got = vec![
                    ("font".to_string(), p.font.clone()),
                    ("fontSize".into(), p.font_size.clone()),
                    ("fill".into(), p.fill.clone()),
                    ("stroke".into(), p.stroke.clone()),
                ];
                if let Some(ps) = &p.plain_stroke {
                    got.push(("plainStroke".into(), ps.clone()));
                }
                got.extend([
                    ("text".into(), p.text.clone()),
                    ("strokeWidth".into(), p.stroke_width.clone()),
                    ("line".into(), p.line.clone()),
                    ("arrow".into(), p.arrow.clone()),
                ]);
                if let Some(sh) = &p.shadow {
                    got.push(("shadow".into(), sh.clone()));
                }
                let what = format!("paint {} plain={plain} grad={grad}", s(j, "theme"));
                let want = pairs(j.opt("paint"));
                if got != want {
                    fail(&what, format!("{got:?}"), format!("{want:?}"));
                }
                let g = theme.gradient();
                let wg = j.opt("gradient").filter(|g| !matches!(g, Json::Null));
                let ok = match (&g, wg) {
                    (None, None) => true,
                    (Some(g), Some(w)) => {
                        g.id == s(w, "id") && g.start == s(w, "start") && g.stop == s(w, "stop")
                    }
                    _ => false,
                };
                if !ok {
                    fail(
                        &format!("{what} gradient"),
                        format!("{g:?}"),
                        format!("{wg:?}"),
                    );
                }
                let root = theme.root_style_text();
                if root != s(j, "root") {
                    fail(&format!("{what} root"), root, s(j, "root").into());
                }
            }
            "unknownIcon" => {
                let mut w = SvgWriter::new();
                unknown_icon(&mut w, j.opt("size").and_then(num));
                let got = w.finish();
                if got != s(j, "svg") {
                    fail("unknownIcon", got, s(j, "svg").into());
                }
            }
            other => fail("unknown record", other.into(), String::new()),
        }
    });
    (n, bad)
}

#[test]
fn misc_matches_mermaid_13() {
    run("misc", replay);
}
