//! The oracle of the ELK glue: `LayoutData` recorded in Mermaid 12.3 right
//! before and right after its ELK render, with the elkjs call and the node
//! outlines (see `tools/elk-mermaid/` in the scratchpad notes of the port).
//!
//! `ELK_MERMAID=/path/layouts.jsonl cargo test --release --lib
//! elk::mermaid::tests::mermaid_oracle -- --nocapture` replays every record:
//!
//! - `input`: the ELK graph built from the "before" data against the graph
//!   Mermaid handed elkjs (ids, sizes, options, labels, nesting, edge order);
//! - `outlines`: the node outlines against the recorded `intersect` probes;
//! - `post`: the post-processing fed with elkjs's own result, against the
//!   "after" data, exactly and within `ELK_TOL` (default 1e-6);
//! - `full`: the whole layout with the Rust ELK Layered port, against the
//!   "after" data, exactly and within 1e-3.
//!
//! `ELK_CASE=agentflow-0000,...` filters records, `ELK_SHOW=n` sets the
//! number of differences shown.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::intersect::{Bounds, Outline};
use super::render::{build_elk_graph_from_layout_data, finish_elk_layout, ElkLayoutState};
use super::*;
use crate::elk::json::Json;

fn s(j: &Json, k: &str) -> Option<String> {
    j.get(k).and_then(Json::as_str).map(str::to_string)
}

fn n(j: &Json, k: &str) -> Option<f64> {
    j.get(k).and_then(Json::as_f64)
}

fn b(j: &Json, k: &str) -> Option<bool> {
    j.get(k).and_then(Json::as_bool)
}

fn p(j: &Json) -> P {
    P::new(n(j, "x").unwrap_or(f64::NAN), n(j, "y").unwrap_or(f64::NAN))
}

fn options(j: Option<&Json>) -> Option<LayoutOptions> {
    let j = j?;
    Some(LayoutOptions(
        j.as_obj()
            .iter()
            .map(|(k, v)| {
                let v = match v {
                    Json::Str(s) => OptValue::Str(s.clone()),
                    Json::Num(x) => OptValue::Num(*x),
                    Json::Bool(b) => OptValue::Bool(*b),
                    _ => OptValue::Undefined,
                };
                (k.clone(), v)
            })
            .collect(),
    ))
}

fn size(j: &Json) -> Size {
    Size {
        width: n(j, "width").unwrap_or(0.0),
        height: n(j, "height").unwrap_or(0.0),
    }
}

/// The outline a node's recorded `intersect` calls follow.
pub(crate) fn outline_from(o: &Json) -> Outline {
    let calls = o.get("calls").map(Json::as_arr).unwrap_or(&[]);
    let Some(first) = calls.first() else {
        return Outline::None;
    };
    match s(first, "k").as_deref() {
        Some("rect") => Outline::Rect,
        Some("ellipse") => Outline::Ellipse {
            rx: n(first, "rx").unwrap(),
            ry: n(first, "ry").unwrap(),
        },
        Some("polygon") => Outline::Polygon(
            first
                .get("pts")
                .map(Json::as_arr)
                .unwrap_or(&[])
                .iter()
                .map(p)
                .collect(),
        ),
        Some("cyl") => {
            let (a, bb) = (n(first, "a").unwrap(), n(first, "b").unwrap());
            if s(first, "axis").as_deref() == Some("x") {
                Outline::Cylinder { rx: bb, ry: a }
            } else {
                Outline::TiltedCylinder { rx: a, ry: bb }
            }
        }
        _ => Outline::None,
    }
}

fn node_from(j: &Json, outlines: Option<&Json>) -> Node {
    let id = s(j, "id").unwrap_or_default();
    let outline = outlines
        .and_then(|o| o.get(&id))
        .map(outline_from)
        .unwrap_or_default();
    Node {
        id,
        parent_id: s(j, "parentId"),
        is_group: b(j, "isGroup").unwrap_or(false),
        shape: s(j, "shape"),
        label: s(j, "label"),
        padding: n(j, "padding"),
        label_bbox: j.get("labelBBox").map(size),
        wrapping_width: n(j, "wrappingWidth"),
        dir: s(j, "dir"),
        spread_ports: b(j, "spreadPorts").unwrap_or(false),
        metadata_algorithm: j.get("metadata").and_then(|m| s(m, "algorithm")),
        layout_options: options(j.get("layoutOptions")),
        outline,
        width: n(j, "width"),
        height: n(j, "height"),
        x: n(j, "x"),
        y: n(j, "y"),
        label_data: j.get("labelData").map(|l| LabelData {
            width: n(l, "width").unwrap_or(0.0),
            height: n(l, "height").unwrap_or(0.0),
            wrapping_width: n(l, "wrappingWidth"),
        }),
        labels: None,
        ..Node::default()
    }
}

fn edge_from(j: &Json) -> Edge {
    Edge {
        id: s(j, "id").unwrap_or_default(),
        start: s(j, "start"),
        end: s(j, "end"),
        label: s(j, "label"),
        width: n(j, "width"),
        height: n(j, "height"),
        arrow_type_start: s(j, "arrowTypeStart"),
        arrow_type_end: s(j, "arrowTypeEnd"),
        start_label_left: s(j, "startLabelLeft"),
        start_label_right: s(j, "startLabelRight"),
        end_label_left: s(j, "endLabelLeft"),
        end_label_right: s(j, "endLabelRight"),
        terminal_label_sizes: j.get("terminalLabelSizes").map(|t| {
            t.as_obj()
                .iter()
                .filter_map(|(k, v)| Some((TerminalLabelKey::from_name(k)?, size(v))))
                .collect()
        }),
        ..Edge::default()
    }
}

pub(crate) fn data_from(layout: &Json) -> LayoutData {
    let before = layout.get("before").unwrap();
    let outlines = layout.get("outlines");
    let cfg = before.get("config").and_then(|c| c.opt("elk"));
    LayoutData {
        nodes: before
            .get("nodes")
            .map(Json::as_arr)
            .unwrap_or(&[])
            .iter()
            .map(|j| node_from(j, outlines))
            .collect(),
        edges: before
            .get("edges")
            .map(Json::as_arr)
            .unwrap_or(&[])
            .iter()
            .map(edge_from)
            .collect(),
        direction: s(before, "direction"),
        elk: cfg.map(|c| ElkConfig {
            merge_edges: b(c, "mergeEdges"),
            straighten_edges: b(c, "straightenEdges"),
            line_hops: c.get("lineHops").map(|v| match v {
                Json::Bool(b) => OptValue::Bool(*b),
                Json::Str(s) => OptValue::Str(s.clone()),
                _ => OptValue::Undefined,
            }),
            preset: s(c, "preset"),
            node_placement_strategy: s(c, "nodePlacementStrategy"),
            node_placement_alignment: s(c, "nodePlacementAlignment"),
            cycle_breaking_strategy: s(c, "cycleBreakingStrategy"),
            layering_strategy: s(c, "layeringStrategy"),
            layering_layer_bound: n(c, "layeringLayerBound"),
            force_node_model_order: b(c, "forceNodeModelOrder"),
            consider_model_order: s(c, "considerModelOrder"),
            keep_entry_node_on_top: b(c, "keepEntryNodeOnTop"),
            orient_feedback_edges: b(c, "orientFeedbackEdges"),
        }),
        flowchart_wrapping_width: before
            .get("config")
            .and_then(|c| c.get("flowchart"))
            .and_then(|f| n(f, "wrappingWidth")),
        algorithm: s(layout, "algo"),
        ..LayoutData::default()
    }
}

// ----- the ELK input ------------------------------------------------------------

fn obj(members: Vec<(&str, Option<Json>)>) -> Json {
    Json::Obj(
        members
            .into_iter()
            .filter_map(|(k, v)| Some((k.to_string(), v?)))
            .collect(),
    )
}

fn num(v: Option<f64>) -> Option<Json> {
    v.map(Json::Num)
}

fn options_json(o: Option<&LayoutOptions>) -> Option<Json> {
    let o = o?;
    Some(Json::Obj(
        o.0.iter()
            .filter_map(|(k, v)| {
                let j = match v {
                    OptValue::Str(s) => Json::Str(s.clone()),
                    OptValue::Num(x) => Json::Num(*x),
                    OptValue::Bool(b) => Json::Bool(*b),
                    OptValue::Undefined => return None,
                };
                Some((k.clone(), j))
            })
            .collect(),
    ))
}

/// The ELK-relevant part of a recorded elkjs input graph, in a fixed order.
fn elk_subset(j: &Json, root: bool) -> Json {
    let labels = j.get("labels").map(|ls| {
        Json::Arr(
            ls.as_arr()
                .iter()
                .map(|l| {
                    obj(vec![
                        ("text", l.get("text").cloned()),
                        ("x", l.get("x").cloned()),
                        ("y", l.get("y").cloned()),
                        ("width", l.get("width").cloned()),
                        ("height", l.get("height").cloned()),
                        ("layoutOptions", l.get("layoutOptions").cloned()),
                    ])
                })
                .collect(),
        )
    });
    let children = j
        .get("children")
        .map(|c| Json::Arr(c.as_arr().iter().map(|c| elk_subset(c, false)).collect()));
    let edges = j.get("edges").map(|es| {
        Json::Arr(
            es.as_arr()
                .iter()
                .map(|e| {
                    obj(vec![
                        ("id", e.get("id").cloned()),
                        ("sources", e.get("sources").cloned()),
                        ("targets", e.get("targets").cloned()),
                        ("layoutOptions", e.get("layoutOptions").cloned()),
                        ("labels", elk_subset(e, false).get("labels").cloned()),
                    ])
                })
                .collect(),
        )
    });
    obj(vec![
        ("id", j.get("id").cloned()),
        ("layoutOptions", j.get("layoutOptions").cloned()),
        ("x", if root { None } else { j.get("x").cloned() }),
        ("y", if root { None } else { j.get("y").cloned() }),
        ("width", if root { None } else { j.get("width").cloned() }),
        ("height", if root { None } else { j.get("height").cloned() }),
        ("labels", labels),
        ("ports", j.get("ports").cloned()),
        ("children", children),
        ("edges", edges),
    ])
}

fn node_json(state: &ElkLayoutState, i: usize) -> Json {
    let nd = &state.nodes[i];
    let labels = nd.labels.as_ref().map(|ls| {
        Json::Arr(
            ls.iter()
                .map(|l| {
                    obj(vec![
                        ("text", l.text.clone().map(Json::Str)),
                        ("x", num(l.x)),
                        ("y", num(l.y)),
                        ("width", Some(Json::Num(l.width))),
                        ("height", Some(Json::Num(l.height))),
                    ])
                })
                .collect(),
        )
    });
    obj(vec![
        ("id", Some(Json::Str(nd.id.clone()))),
        ("layoutOptions", options_json(nd.layout_options.as_ref())),
        ("x", num(nd.x)),
        ("y", num(nd.y)),
        ("width", num(nd.width)),
        ("height", num(nd.height)),
        ("labels", labels),
        (
            "children",
            nd.children
                .as_ref()
                .map(|c| Json::Arr(c.iter().map(|&c| node_json(state, c)).collect())),
        ),
    ])
}

/// The graph Mermaid would hand elkjs, in the order of [`elk_subset`].
fn state_json(state: &ElkLayoutState) -> Json {
    let g = &state.elk_graph;
    let id = |v: &String| {
        if v.is_empty() {
            Json::Null
        } else {
            Json::Str(v.clone())
        }
    };
    obj(vec![
        ("id", Some(Json::Str("root".into()))),
        ("layoutOptions", options_json(Some(&g.layout_options))),
        (
            "children",
            Some(Json::Arr(
                g.children.iter().map(|&c| node_json(state, c)).collect(),
            )),
        ),
        (
            "edges",
            Some(Json::Arr(
                g.edges
                    .iter()
                    .map(|e| {
                        let labels = e
                            .labels
                            .iter()
                            .map(|l| {
                                obj(vec![
                                    ("text", l.text.clone().map(Json::Str)),
                                    ("width", Some(Json::Num(l.width))),
                                    ("height", Some(Json::Num(l.height))),
                                    ("layoutOptions", options_json(Some(&l.layout_options))),
                                ])
                            })
                            .collect();
                        obj(vec![
                            ("id", Some(Json::Str(e.id.clone()))),
                            (
                                "sources",
                                Some(Json::Arr(e.sources.iter().map(id).collect())),
                            ),
                            (
                                "targets",
                                Some(Json::Arr(e.targets.iter().map(id).collect())),
                            ),
                            ("labels", Some(Json::Arr(labels))),
                        ])
                    })
                    .collect(),
            )),
        ),
    ])
}

fn json_diff(a: &Json, b: &Json, path: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Json::Obj(x), Json::Obj(y)) => {
            let keys_x: Vec<&String> = x.iter().map(|(k, _)| k).collect();
            let keys_y: Vec<&String> = y.iter().map(|(k, _)| k).collect();
            if keys_x != keys_y {
                out.push(format!("{path}: keys {keys_x:?} != {keys_y:?}"));
                return;
            }
            for ((k, v), (_, w)) in x.iter().zip(y) {
                json_diff(v, w, &format!("{path}.{k}"), out);
            }
        }
        (Json::Arr(x), Json::Arr(y)) => {
            if x.len() != y.len() {
                out.push(format!("{path}: {} items != {}", x.len(), y.len()));
                return;
            }
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                json_diff(v, w, &format!("{path}[{i}]"), out);
            }
        }
        _ if a == b => {}
        _ => out.push(format!("{path}: {a} != {b}")),
    }
}

// ----- the elkjs result ------------------------------------------------------------

/// Stores elkjs's result on `state`, as `elk_input::read_back` stores the
/// Rust one.
fn apply_elkjs_output(state: &mut ElkLayoutState, out: &Json) -> Result<(), String> {
    fn walk(state: &mut ElkLayoutState, ids: &[usize], js: &[Json]) -> Result<(), String> {
        if ids.len() != js.len() {
            return Err("child count".into());
        }
        for (&i, j) in ids.iter().zip(js) {
            if s(j, "id").as_deref() != Some(state.nodes[i].id.as_str()) {
                return Err(format!("node {} order", state.nodes[i].id));
            }
            state.nodes[i].result = Some(render::ElkShapeResult {
                x: n(j, "x").unwrap_or(0.0),
                y: n(j, "y").unwrap_or(0.0),
                width: n(j, "width").unwrap_or(0.0),
                height: n(j, "height").unwrap_or(0.0),
            });
            let jl = j.get("labels").map(Json::as_arr).unwrap_or(&[]);
            if let Some(labels) = state.nodes[i].labels.as_mut() {
                for (l, lj) in labels.iter_mut().zip(jl) {
                    l.x = n(lj, "x");
                    l.y = n(lj, "y");
                    l.width = n(lj, "width").unwrap_or(0.0);
                    l.height = n(lj, "height").unwrap_or(0.0);
                }
            }
            let children = state.nodes[i].children.clone().unwrap_or_default();
            walk(
                state,
                &children,
                j.get("children").map(Json::as_arr).unwrap_or(&[]),
            )?;
        }
        Ok(())
    }
    let roots = state.elk_graph.children.clone();
    walk(
        state,
        &roots,
        out.get("children").map(Json::as_arr).unwrap_or(&[]),
    )?;
    let edges = out.get("edges").map(Json::as_arr).unwrap_or(&[]);
    if edges.len() != state.elk_graph.edges.len() {
        return Err("edge count".into());
    }
    for (e, j) in state.elk_graph.edges.iter_mut().zip(edges) {
        e.sections = j
            .get("sections")
            .map(Json::as_arr)
            .unwrap_or(&[])
            .iter()
            .map(|sj| render::ElkSection {
                start_point: p(sj.get("startPoint").unwrap()),
                end_point: p(sj.get("endPoint").unwrap()),
                bend_points: sj
                    .get("bendPoints")
                    .map(Json::as_arr)
                    .unwrap_or(&[])
                    .iter()
                    .map(p)
                    .collect(),
            })
            .collect();
        for (l, lj) in e
            .labels
            .iter_mut()
            .zip(j.get("labels").map(Json::as_arr).unwrap_or(&[]))
        {
            l.x = n(lj, "x").unwrap_or(0.0);
            l.y = n(lj, "y").unwrap_or(0.0);
            l.width = n(lj, "width").unwrap_or(0.0);
            l.height = n(lj, "height").unwrap_or(0.0);
        }
    }
    Ok(())
}

// ----- the "after" data ---------------------------------------------------------------

fn close(a: f64, b: f64, tol: f64) -> bool {
    a == b || (a - b).abs() <= tol || (a.is_nan() && b.is_nan())
}

fn cmp_opt(
    what: &str,
    expected: Option<f64>,
    actual: Option<f64>,
    tol: f64,
    out: &mut Vec<String>,
) {
    match (expected, actual) {
        (None, None) => {}
        (Some(x), Some(y)) if close(x, y, tol) => {}
        _ => out.push(format!("{what}: {expected:?} != {actual:?}")),
    }
}

fn cmp_points(what: &str, expected: &[P], actual: &[P], tol: f64, out: &mut Vec<String>) {
    if expected.len() != actual.len() {
        out.push(format!(
            "{what}: {} points != {}: {expected:?} != {actual:?}",
            expected.len(),
            actual.len()
        ));
        return;
    }
    for (i, (e, a)) in expected.iter().zip(actual).enumerate() {
        if !close(e.x, a.x, tol) || !close(e.y, a.y, tol) {
            out.push(format!("{what}[{i}]: {e:?} != {a:?}"));
        }
    }
}

fn compare_after(data: &LayoutData, after: &Json, tol: f64) -> Vec<String> {
    let mut out = Vec::new();
    let nodes = after.get("nodes").map(Json::as_arr).unwrap_or(&[]);
    if nodes.len() != data.nodes.len() {
        out.push(format!("{} nodes != {}", nodes.len(), data.nodes.len()));
        return out;
    }
    for (j, nd) in nodes.iter().zip(&data.nodes) {
        let id = s(j, "id").unwrap_or_default();
        if id != nd.id {
            out.push(format!("node order: {id} != {}", nd.id));
            continue;
        }
        let w = format!("node {id}");
        cmp_opt(&format!("{w}.x"), n(j, "x"), nd.x, tol, &mut out);
        cmp_opt(&format!("{w}.y"), n(j, "y"), nd.y, tol, &mut out);
        cmp_opt(
            &format!("{w}.width"),
            n(j, "width"),
            nd.width,
            tol,
            &mut out,
        );
        cmp_opt(
            &format!("{w}.height"),
            n(j, "height"),
            nd.height,
            tol,
            &mut out,
        );
        let ld = j.get("labelData");
        cmp_opt(
            &format!("{w}.labelData.width"),
            ld.and_then(|l| n(l, "width")),
            nd.label_data.map(|l| l.width),
            tol,
            &mut out,
        );
        cmp_opt(
            &format!("{w}.labelData.height"),
            ld.and_then(|l| n(l, "height")),
            nd.label_data.map(|l| l.height),
            tol,
            &mut out,
        );
        let jl = j.get("labels").map(Json::as_arr);
        match (jl, &nd.labels) {
            (None, None) => {}
            (Some(jl), Some(ls)) if jl.len() == ls.len() => {
                for (k, (lj, l)) in jl.iter().zip(ls).enumerate() {
                    cmp_opt(
                        &format!("{w}.labels[{k}].x"),
                        n(lj, "x"),
                        l.x,
                        tol,
                        &mut out,
                    );
                    cmp_opt(
                        &format!("{w}.labels[{k}].y"),
                        n(lj, "y"),
                        l.y,
                        tol,
                        &mut out,
                    );
                    cmp_opt(
                        &format!("{w}.labels[{k}].width"),
                        n(lj, "width"),
                        Some(l.width),
                        tol,
                        &mut out,
                    );
                }
            }
            _ => out.push(format!("{w}.labels: {jl:?} != {:?}", nd.labels)),
        }
    }
    let edges = after.get("edges").map(Json::as_arr).unwrap_or(&[]);
    if edges.len() != data.edges.len() {
        out.push(format!("{} edges != {}", edges.len(), data.edges.len()));
        return out;
    }
    for (j, e) in edges.iter().zip(&data.edges) {
        let w = format!("edge {}", e.id);
        let points: Option<Vec<P>> = j
            .get("points")
            .map(|ps| ps.as_arr().iter().map(p).collect());
        match (&points, &e.points) {
            (None, None) => {}
            (Some(x), Some(y)) => cmp_points(&format!("{w}.points"), x, y, tol, &mut out),
            _ => out.push(format!("{w}.points: {points:?} != {:?}", e.points)),
        }
        if s(j, "curve") != e.curve {
            out.push(format!("{w}.curve: {:?} != {:?}", s(j, "curve"), e.curve));
        }
        cmp_opt(&format!("{w}.x"), n(j, "x"), e.x, tol, &mut out);
        cmp_opt(&format!("{w}.y"), n(j, "y"), e.y, tol, &mut out);
        let centers: Option<Vec<(String, P)>> = j
            .get("terminalLabelCenters")
            .map(|c| c.as_obj().iter().map(|(k, v)| (k.clone(), p(v))).collect());
        let actual: Option<Vec<(String, P)>> = e
            .terminal_label_centers
            .as_ref()
            .map(|c| c.iter().map(|(k, v)| (k.name().to_string(), *v)).collect());
        match (&centers, &actual) {
            (None, None) => {}
            (Some(x), Some(y)) if x.len() == y.len() => {
                for ((kx, px), (ky, py)) in x.iter().zip(y) {
                    if kx != ky || !close(px.x, py.x, tol) || !close(px.y, py.y, tol) {
                        out.push(format!("{w}.terminalLabelCenters: {x:?} != {y:?}"));
                        break;
                    }
                }
            }
            _ => out.push(format!(
                "{w}.terminalLabelCenters: {centers:?} != {actual:?}"
            )),
        }
    }
    out
}

// ----- the test ---------------------------------------------------------------

#[derive(Default)]
struct Tally {
    pass: usize,
    fail: usize,
    first: Vec<String>,
}

impl Tally {
    fn record(&mut self, case: &str, diffs: Vec<String>) {
        if diffs.is_empty() {
            self.pass += 1;
            return;
        }
        self.fail += 1;
        let show: usize = std::env::var("ELK_SHOW")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(4);
        if self.first.len() < 4 {
            let lines: Vec<String> = diffs.iter().take(show).cloned().collect();
            self.first.push(format!(
                "{case} ({} differences): {}",
                diffs.len(),
                lines.join(" | ")
            ));
        }
    }
}

fn check_outlines(data: &LayoutData, layout: &Json) -> Vec<String> {
    let mut out = Vec::new();
    let Some(outlines) = layout.get("outlines") else {
        return out;
    };
    for (id, o) in outlines.as_obj() {
        let outline = outline_from(o);
        let node = o.get("node").unwrap();
        let bounds = Bounds {
            x: n(node, "x").unwrap_or(f64::NAN),
            y: n(node, "y").unwrap_or(f64::NAN),
            width: n(node, "width").unwrap_or(f64::NAN),
            height: n(node, "height").unwrap_or(f64::NAN),
        };
        if !data.nodes.iter().any(|nd| &nd.id == id) {
            out.push(format!("outline of unknown node {id}"));
        }
        for probe in o.get("probes").map(Json::as_arr).unwrap_or(&[]) {
            let point = p(probe.get("p").unwrap());
            let expected = probe.get("r").filter(|r| !matches!(r, Json::Null)).map(p);
            let actual = outline.intersect(bounds, point);
            let same = match (expected, actual) {
                (Some(e), Some(a)) => close(e.x, a.x, 0.0) && close(e.y, a.y, 0.0),
                (None, None) => true,
                _ => false,
            };
            if !same {
                out.push(format!(
                    "node {id} ({:?}) intersect {point:?}: {expected:?} != {actual:?}",
                    s(o, "shape")
                ));
                break;
            }
        }
    }
    out
}

#[test]
fn mermaid_oracle() {
    let Ok(path) = std::env::var("ELK_MERMAID") else {
        return;
    };
    let text = std::fs::read_to_string(&path).unwrap();
    let filter: Option<Vec<String>> = std::env::var("ELK_CASE")
        .ok()
        .filter(|s| !s.is_empty())
        .map(|s| s.split(',').map(str::to_string).collect());
    let tol: f64 = std::env::var("ELK_TOL")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1e-6);
    let checks = [
        "1 input".to_string(),
        "2 outlines".to_string(),
        "3 post exact".to_string(),
        format!("4 post tol {tol:e}"),
        "5 full exact".to_string(),
        "6 full tol 1e-3".to_string(),
    ];
    let mut tallies: BTreeMap<(String, String), Tally> = BTreeMap::new();
    std::panic::set_hook(Box::new(|_| {}));
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let rec = Json::parse(line).unwrap();
        let ty = s(&rec, "type").unwrap_or_default();
        let case = format!("{ty}-{:04}", n(&rec, "index").unwrap_or(0.0) as usize);
        if filter.as_ref().is_some_and(|f| !f.contains(&case)) {
            continue;
        }
        let Some(layout) = rec.get("layouts").and_then(|l| l.as_arr().first()) else {
            continue;
        };
        let call = rec.get("elkCalls").and_then(|c| c.as_arr().first());
        let mut record = |check: usize, diffs: Vec<String>| {
            tallies
                .entry((ty.clone(), checks[check].clone()))
                .or_default()
                .record(&case, diffs);
        };
        let data = data_from(layout);
        let after = layout.get("after").unwrap();

        // 1. The ELK input graph.
        let state = catch_unwind(AssertUnwindSafe(|| build_elk_graph_from_layout_data(&data)));
        let Ok(state) = state else {
            record(0, vec!["panic".into()]);
            continue;
        };
        if let Some(input) = call.and_then(|c| s(c, "input")) {
            let expected = elk_subset(&Json::parse(&input).unwrap(), true);
            let mut diffs = Vec::new();
            json_diff(&expected, &state_json(&state), "", &mut diffs);
            record(0, diffs);
        }

        // 2. The outlines.
        record(1, check_outlines(&data, layout));

        // 3-4. The post-processing on elkjs's result.
        if let Some(output) = call.and_then(|c| s(c, "output")) {
            let output = Json::parse(&output).unwrap();
            let mut d = data.clone();
            let mut st = state.clone();
            let res = catch_unwind(AssertUnwindSafe(|| {
                apply_elkjs_output(&mut st, &output).map(|_| finish_elk_layout(&mut d, &mut st))
            }));
            match res {
                Ok(Ok(())) => {
                    record(2, compare_after(&d, after, 0.0));
                    record(3, compare_after(&d, after, tol));
                }
                Ok(Err(e)) => {
                    record(2, vec![e.clone()]);
                    record(3, vec![e]);
                }
                Err(_) => {
                    record(2, vec!["panic".into()]);
                    record(3, vec!["panic".into()]);
                }
            }
        }

        // 5-6. The whole layout with the Rust ELK Layered port.
        let mut d = data.clone();
        let res = catch_unwind(AssertUnwindSafe(|| render::run_elk_layout_core(&mut d)));
        match res {
            Ok(Ok(_)) => {
                record(4, compare_after(&d, after, 0.0));
                record(5, compare_after(&d, after, 1e-3));
            }
            Ok(Err(e)) => {
                record(4, vec![e.clone()]);
                record(5, vec![e]);
            }
            Err(e) => {
                let msg = e
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                record(4, vec![format!("panic: {msg}")]);
                record(5, vec![format!("panic: {msg}")]);
            }
        }
    }
    let _ = std::panic::take_hook();

    let mut types: Vec<&String> = tallies.keys().map(|(t, _)| t).collect();
    types.dedup();
    eprintln!(
        "{:<12} {}",
        "type",
        checks
            .iter()
            .map(|c| format!("{c:>22}"))
            .collect::<String>()
    );
    let mut totals = vec![(0, 0); checks.len()];
    for t in &types {
        let mut row = format!("{t:<12} ");
        for (k, c) in checks.iter().enumerate() {
            match tallies.get(&((*t).clone(), c.clone())) {
                Some(x) => {
                    totals[k].0 += x.pass;
                    totals[k].1 += x.pass + x.fail;
                    row.push_str(&format!(
                        "{:>22}",
                        format!("{}/{}", x.pass, x.pass + x.fail)
                    ));
                }
                None => row.push_str(&format!("{:>22}", "-")),
            }
        }
        eprintln!("{row}");
    }
    eprintln!(
        "{:<12} {}",
        "all",
        totals
            .iter()
            .map(|(p, t)| format!("{:>22}", format!("{p}/{t}")))
            .collect::<String>()
    );
    for ((t, c), x) in &tallies {
        for f in &x.first {
            eprintln!("[{t} / {c}] {f}");
        }
    }
}
