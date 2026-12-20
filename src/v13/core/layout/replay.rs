//! Replays engine calls recorded from Mermaid 13.0.0 (see
//! `tools/conformance/v13-layout`): each fixture line holds a case name, the
//! engine's input as JSON and an FNV-1a hash of the canonical text of its
//! output. The canonical text is spelled exactly as `fixtures.mjs` spells it,
//! every number as JavaScript's `String(n)`, so equal hashes mean bit-equal
//! outputs.
//!
//! Set `V13_LAYOUT_EXTRA` to a folder of more fixtures of the same form
//! (`<engine>.txt`) to replay them too, and `V13_LAYOUT_CASE` to replay one
//! case. Set `V13_LAYOUT_FULL` to a folder of full canonical outputs (written by
//! `fixtures.mjs --full`) to print the first differences.

use super::types::*;
use super::units::LayoutMetrics;
use crate::elk::json::Json;
use std::fmt::Write;

/// A number, with rec.mjs's spellings of the values JSON cannot hold.
pub(crate) fn num(j: &Json) -> Option<f64> {
    match j {
        Json::Num(n) => Some(*n),
        Json::Str(s) => match s.as_str() {
            "NaN" => Some(f64::NAN),
            "Infinity" => Some(f64::INFINITY),
            "-Infinity" => Some(f64::NEG_INFINITY),
            "-0" => Some(-0.0),
            _ => None,
        },
        _ => None,
    }
}

fn f(j: &Json, key: &str) -> Option<f64> {
    j.opt(key).and_then(num)
}

fn s(j: &Json, key: &str) -> Option<String> {
    j.opt(key).and_then(|v| v.as_str()).map(str::to_string)
}

fn size(j: Option<&Json>) -> Option<Size> {
    let j = j?;
    Some(Size {
        width: f(j, "width").unwrap_or(f64::NAN),
        height: f(j, "height").unwrap_or(f64::NAN),
    })
}

fn loose(j: Option<&Json>) -> Option<Loose> {
    Some(match j? {
        Json::Num(n) => Loose::Num(*n),
        Json::Str(s) => Loose::Str(s.clone()),
        Json::Bool(b) => Loose::Bool(*b),
        _ => Loose::Null,
    })
}

fn placement(j: Option<&Json>) -> Option<LayoutPlacement> {
    let j = j?;
    Some(LayoutPlacement {
        row: loose(j.get("row")),
        column: loose(j.get("column")),
        horizontal_align: loose(j.get("horizontalAlign")),
        vertical_align: loose(j.get("verticalAlign")),
        key: s(j, "key"),
    })
}

fn ends<T>(j: Option<&Json>, one: impl Fn(&Json) -> Option<T>) -> Option<Ends<T>> {
    let j = j?;
    Some(Ends {
        source: j.opt("source").and_then(&one),
        target: j.opt("target").and_then(&one),
    })
}

fn spacing(j: &Json) -> LayoutSpacing {
    LayoutSpacing {
        node: f(j, "node").unwrap_or(f64::NAN),
        rank: f(j, "rank").unwrap_or(f64::NAN),
        edge: f(j, "edge").unwrap_or(f64::NAN),
    }
}

fn metrics(j: &Json) -> LayoutMetrics {
    let m = |k: &str| f(j, k).unwrap_or(f64::NAN);
    LayoutMetrics {
        port_pitch: m("portPitch"),
        min_pitch: m("minPitch"),
        port_sep: m("portSep"),
        track_margin: m("trackMargin"),
        track_pitch: m("trackPitch"),
        track_spread: m("trackSpread"),
        level_margin: m("levelMargin"),
        level_pitch: m("levelPitch"),
        level_lead: m("levelLead"),
        level_clear: m("levelClear"),
        level_touch: m("levelTouch"),
        snap: m("snap"),
        bend_snap: m("bendSnap"),
        lean_clear: m("leanClear"),
        fan: m("fan"),
        r#loop: m("loop"),
        loop_gap: m("loopGap"),
        loop_label: m("loopLabel"),
        corner: m("corner"),
        turn_breakpoint: m("turnBreakpoint"),
        end_label_along: m("endLabelAlong"),
        end_label_across: m("endLabelAcross"),
    }
}

/// A `LayoutGraph` from its JSON spelling.
pub(crate) fn graph_of(j: &Json) -> LayoutGraph {
    let nodes = j
        .get("nodes")
        .map(|a| a.as_arr())
        .unwrap_or_default()
        .iter()
        .map(|n| LayoutNode {
            id: s(n, "id").unwrap_or_default(),
            width: f(n, "width").unwrap_or(f64::NAN),
            height: f(n, "height").unwrap_or(f64::NAN),
            parent: s(n, "parent"),
            shape: s(n, "shape"),
            span: f(n, "span"),
            anchor_y: f(n, "anchorY"),
            pin: n.opt("pin").map(|p| Point {
                x: f(p, "x").unwrap_or(f64::NAN),
                y: f(p, "y").unwrap_or(f64::NAN),
            }),
            placement: placement(n.opt("placement")),
            order: f(n, "order"),
        })
        .collect();
    let edges = j
        .get("edges")
        .map(|a| a.as_arr())
        .unwrap_or_default()
        .iter()
        .map(|e| LayoutEdge {
            id: s(e, "id").unwrap_or_default(),
            source: s(e, "source").unwrap_or_default(),
            target: s(e, "target").unwrap_or_default(),
            min_len: f(e, "minLen").unwrap_or(f64::NAN),
            label: size(e.opt("label")),
            start_label: size(e.opt("startLabel")),
            end_label: size(e.opt("endLabel")),
            start_marker: e.opt("startMarker").map(|m| EndMarker {
                length: f(m, "length").unwrap_or(f64::NAN),
                width: f(m, "width").unwrap_or(f64::NAN),
            }),
            end_marker: e.opt("endMarker").map(|m| EndMarker {
                length: f(m, "length").unwrap_or(f64::NAN),
                width: f(m, "width").unwrap_or(f64::NAN),
            }),
            heads: e.opt("heads").map(|h| Heads {
                source: h.opt("source").and_then(Json::as_bool).unwrap_or(false),
                target: h.opt("target").and_then(Json::as_bool).unwrap_or(false),
            }),
            sides: ends(e.opt("sides"), |v| v.as_str().and_then(Side::parse)),
            ports: ends(e.opt("ports"), |p| {
                Some(EdgePort {
                    offset: f(p, "offset").unwrap_or(f64::NAN),
                    side: match p.opt("side").and_then(Json::as_str) {
                        Some("facing") => PortSide::Facing,
                        Some(v) => PortSide::Side(Side::parse(v)?),
                        None => return None,
                    },
                })
            }),
            border: ends(e.opt("border"), Json::as_bool),
        })
        .collect();
    let groups = j
        .get("groups")
        .map(|a| a.as_arr())
        .unwrap_or_default()
        .iter()
        .map(|g| LayoutGroup {
            id: s(g, "id").unwrap_or_default(),
            parent: s(g, "parent"),
            direction: g
                .opt("direction")
                .and_then(Json::as_str)
                .and_then(Dir::parse),
            padding: g
                .opt("padding")
                .map(|p| Sides4 {
                    top: f(p, "top").unwrap_or(f64::NAN),
                    right: f(p, "right").unwrap_or(f64::NAN),
                    bottom: f(p, "bottom").unwrap_or(f64::NAN),
                    left: f(p, "left").unwrap_or(f64::NAN),
                })
                .unwrap_or_default(),
            title: size(g.opt("title")),
            title_room: f(g, "titleRoom"),
            title_position: g
                .opt("titlePosition")
                .and_then(Json::as_str)
                .and_then(TitlePosition::parse),
            title_ladder: match g.opt("titleLadder").and_then(Json::as_str) {
                Some("top-right") => Some(TitleLadder::TopRight),
                Some("bottom-center") => Some(TitleLadder::BottomCenter),
                _ => None,
            },
            algorithm: s(g, "algorithm"),
            placement: placement(g.opt("placement")),
            order: f(g, "order"),
        })
        .collect();
    LayoutGraph {
        direction: j
            .opt("direction")
            .and_then(Json::as_str)
            .and_then(Dir::parse)
            .unwrap_or(Dir::TB),
        nodes,
        edges,
        groups,
        spacing: j.opt("spacing").map(spacing).unwrap_or_default(),
        diagram_padding: f(j, "diagramPadding"),
        routing: j
            .opt("routing")
            .and_then(Json::as_str)
            .and_then(EdgeRouting::parse),
        head_room: f(j, "headRoom"),
        available_width: f(j, "availableWidth"),
        turned_spacing: j.opt("turnedSpacing").map(spacing),
        metrics: j.opt("metrics").map(metrics),
        grid: f(j, "grid"),
        align: j
            .get("align")
            .map(|a| a.as_arr())
            .unwrap_or_default()
            .iter()
            .map(|a| Align {
                row: a.opt("axis").and_then(Json::as_str) == Some("row"),
                members: a
                    .get("members")
                    .map(|m| m.as_arr())
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|m| m.as_str().map(str::to_string))
                    .collect(),
            })
            .collect(),
        two_sided: j.opt("twoSided").and_then(Json::as_bool).unwrap_or(false),
    }
}

fn n(v: f64) -> String {
    super::js_number(v)
}

fn pt(p: Option<Point>) -> String {
    p.map_or("-".into(), |p| format!("{} {}", n(p.x), n(p.y)))
}

/// The canonical text of a model, as `fixtures.mjs` `canonModel` spells it.
pub(crate) fn canon_model(m: &LayoutModel) -> String {
    let mut out = format!("{} {} {}", n(m.width), n(m.height), m.direction.as_str());
    for (id, v) in m.nodes.iter() {
        let _ = write!(
            out,
            "\nN {id} {} {} {} {}",
            n(v.x),
            n(v.y),
            n(v.width),
            n(v.height)
        );
    }
    for (id, e) in m.edges.iter() {
        let pts: Vec<String> = e
            .points
            .iter()
            .map(|p| format!("{},{},{}", n(p.x), n(p.y), if p.h { "h" } else { "v" }))
            .collect();
        let _ = write!(
            out,
            "\nE {id} {} {} {} L {} S {} T {} C {} R {}",
            e.ports.0.as_str(),
            e.ports.1.as_str(),
            pts.join(";"),
            pt(e.label),
            pt(e.start_label),
            pt(e.end_label),
            e.curve.map_or("-", EdgeCurve::as_str),
            e.radius.map_or("-".into(), n)
        );
    }
    for (id, g) in m.groups.iter() {
        let _ = write!(
            out,
            "\nG {id} {} {} {} {} {}",
            n(g.x),
            n(g.y),
            n(g.width),
            n(g.height),
            pt(Some(g.title))
        );
    }
    out
}

/// FNV-1a, 64 bits, as lowercase hex.
pub(crate) fn fnv(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Replays every call of `engine`'s fixture through `run`, and fails with
/// the number of mismatches (printing the first few).
pub(crate) fn replay(engine: &str, run: impl Fn(&Json) -> String) {
    let path = format!(
        "{}/tests/fixtures/v13-layout/{engine}.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    // More recorded calls (say, thousands of random graphs) kept out of the
    // repository.
    if let Ok(dir) = std::env::var("V13_LAYOUT_EXTRA") {
        if let Ok(more) = std::fs::read_to_string(format!("{dir}/{engine}.txt")) {
            src.push_str(&more);
        }
    }
    let full: std::collections::HashMap<String, String> = std::env::var("V13_LAYOUT_FULL")
        .ok()
        .and_then(|d| std::fs::read_to_string(format!("{d}/{engine}.txt")).ok())
        .map(|t| {
            t.lines()
                .filter_map(|l| l.split_once('\t'))
                .map(|(a, b)| (a.to_string(), b.replace('|', "\n")))
                .collect()
        })
        .unwrap_or_default();
    let only = std::env::var("V13_LAYOUT_CASE").ok();
    let (mut total, mut bad) = (0, Vec::new());
    for line in src.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(case), Some(input), Some(hash)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if only.as_deref().is_some_and(|o| o != case) {
            continue;
        }
        total += 1;
        let j = Json::parse(input).unwrap_or_else(|e| panic!("{case}: {e}"));
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&j)))
            .unwrap_or_else(|_| "PANIC".into());
        if fnv(&got) != hash {
            bad.push((case.to_string(), got));
        }
    }
    for (case, got) in bad.iter().take(5) {
        eprintln!("--- {engine} {case} differs");
        if let Some(want) = full.get(case) {
            for (i, (a, b)) in want.lines().zip(got.lines()).enumerate() {
                if a != b {
                    eprintln!("line {i}\n  want {a}\n  got  {b}");
                    break;
                }
            }
            if want.lines().count() != got.lines().count() {
                eprintln!(
                    "  lines: want {} got {}",
                    want.lines().count(),
                    got.lines().count()
                );
            }
        } else {
            eprintln!("{}", got.chars().take(400).collect::<String>());
        }
    }
    if std::env::var("V13_LAYOUT_LIST").is_ok() {
        for (case, got) in &bad {
            eprintln!("BAD {case} {}", got.lines().next().unwrap_or(""));
        }
    }
    let names: Vec<&str> = bad.iter().take(40).map(|(c, _)| c.as_str()).collect();
    assert!(
        bad.is_empty(),
        "{engine}: {}/{total} calls differ: {names:?}",
        bad.len()
    );
    eprintln!("{engine}: {total}/{total} calls bit-exact");
}

/// Runs a model-returning engine and spells its result canonically.
pub(crate) fn model_text(r: Result<LayoutModel, LayoutError>) -> String {
    match r {
        Ok(m) => canon_model(&m),
        Err(e) => format!("ERR {e}"),
    }
}

#[test]
fn layered_replays_bit_exact() {
    replay("layered", |j| {
        model_text(super::layered::layered(&graph_of(j)))
    });
}

#[test]
fn hops_replay_bit_exact() {
    use super::hops::{hop_paths, HopStyle};
    replay("hops", |j| {
        let paths: Vec<&str> = j
            .get("paths")
            .map(Json::as_arr)
            .unwrap_or_default()
            .iter()
            .map(|p| p.as_str().unwrap_or(""))
            .collect();
        let style = match j.opt("style").and_then(Json::as_str) {
            Some("gap") => HopStyle::Gap,
            _ => HopStyle::Arc,
        };
        hop_paths(&paths, style)
            .into_iter()
            .map(|d| d.unwrap_or_else(|| "-".into()))
            .collect::<Vec<_>>()
            .join("\n")
    });
}

#[test]
fn tree_replays_bit_exact() {
    replay("tree", |j| model_text(super::tree::tree(&graph_of(j))));
}

#[test]
fn compass_replays_bit_exact() {
    replay("compass", |j| {
        model_text(super::compass::compass(&graph_of(j)))
    });
}

#[test]
fn sides_replay_bit_exact() {
    replay("sides", |j| {
        let graph = graph_of(j);
        match super::layered::layered(&graph) {
            Ok(model) => canon_model(&super::layered::sides::honour_sides(&graph, model)),
            Err(e) => format!("ERR {e}"),
        }
    });
}

#[test]
fn titles_replay_bit_exact() {
    replay("titles", |j| {
        let engine = |g: &LayoutGraph, _: &mut Vec<LayoutWarning>| super::layered::layered(g);
        model_text(super::title_ladder::layout_titles(
            &engine,
            &graph_of(j),
            &mut Vec::new(),
        ))
    });
}

#[test]
fn swimlane_replays_bit_exact() {
    replay("swimlane", |j| {
        let tuning = super::swimlane::debug::tuning_of(j.opt("tuning"));
        model_text(super::swimlane::swimlane(
            &graph_of(j.get("graph").expect("graph")),
            tuning,
        ))
    });
}
