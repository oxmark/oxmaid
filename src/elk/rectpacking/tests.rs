//! Layouts with the box and rectangle packing algorithms (at the root, and
//! on containers inside ELK Layered graphs, with Mermaid's options), checked
//! against elkjs 0.12.2.
//!
//! `fixtures.json` holds the ELK JSON inputs and the geometry elkjs returned
//! for them (the Java ELK 0.12.2 oracle agrees on all of them).

use crate::elk::graph::{ElkGraph, LabelOwner};
use crate::elk::graph_json;
use crate::elk::json::Json;
use crate::elk::layered::recursive_graph_layout_engine::layout;

const TOL: f64 = 1e-3;

fn num(out: &mut Vec<String>, what: &str, j: &Json, key: &str, actual: f64) {
    if let Some(x) = j.get(key).and_then(Json::as_f64) {
        if !(x == actual || (x - actual).abs() <= TOL) {
            out.push(format!("{what}.{key}: {x:?} != {actual:?}"));
        }
    }
}

fn labels(out: &mut Vec<String>, g: &ElkGraph, owner: LabelOwner, j: &Json) {
    let expected = j.get("labels").map(Json::as_arr).unwrap_or(&[]);
    for (k, (l, &actual)) in expected.iter().zip(g.labels_of(owner)).enumerate() {
        let label = &g.labels[actual as usize];
        let what = format!("label {k} of {}", g.owner_id(owner));
        num(out, &what, l, "x", label.x);
        num(out, &what, l, "y", label.y);
        num(out, &what, l, "width", label.width);
        num(out, &what, l, "height", label.height);
    }
}

/// The differences between the geometry of `g` and elkjs' result `j`.
fn compare_node(out: &mut Vec<String>, g: &ElkGraph, j: &Json) {
    let id = j.get("id").and_then(Json::as_str).expect("node id");
    let n = g.find_node(id).expect("node");
    let node = &g.nodes[n as usize];
    let what = format!("node {id}");
    num(out, &what, j, "x", node.x);
    num(out, &what, j, "y", node.y);
    num(out, &what, j, "width", node.width);
    num(out, &what, j, "height", node.height);
    labels(out, g, LabelOwner::Node(n), j);
    for c in j.get("children").map(Json::as_arr).unwrap_or(&[]) {
        compare_node(out, g, c);
    }
    for e in j.get("edges").map(Json::as_arr).unwrap_or(&[]) {
        let id = e.get("id").and_then(Json::as_str).expect("edge id");
        let ei = g.find_edge(id).expect("edge");
        let edge = &g.edges[ei as usize];
        labels(out, g, LabelOwner::Edge(ei), e);
        let sections = e.get("sections").map(Json::as_arr).unwrap_or(&[]);
        if sections.len() != edge.sections.len() {
            out.push(format!(
                "edge {id}: {} sections != {}",
                sections.len(),
                edge.sections.len()
            ));
            continue;
        }
        for (s, a) in sections.iter().zip(&edge.sections) {
            let what = format!("edge {id}");
            if let Some(p) = s.get("startPoint") {
                num(out, &what, p, "x", a.start.x);
                num(out, &what, p, "y", a.start.y);
            }
            if let Some(p) = s.get("endPoint") {
                num(out, &what, p, "x", a.end.x);
                num(out, &what, p, "y", a.end.y);
            }
            let bends = s.get("bendPoints").map(Json::as_arr).unwrap_or(&[]);
            if bends.len() != a.bends.len() {
                out.push(format!(
                    "{what}: {} bends != {}",
                    bends.len(),
                    a.bends.len()
                ));
            } else {
                for (b, ab) in bends.iter().zip(&a.bends) {
                    num(out, &what, b, "x", ab.x);
                    num(out, &what, b, "y", ab.y);
                }
            }
        }
    }
}

#[test]
fn box_and_rectpacking_match_elkjs() {
    let fixtures = Json::parse(include_str!("fixtures.json")).expect("fixtures");
    let mut failures = Vec::new();
    for case in fixtures.as_arr() {
        let name = case.get("name").and_then(Json::as_str).expect("name");
        let mut g = graph_json::import(case.get("in").expect("input")).expect("import");
        layout(&mut g);
        let mut out = Vec::new();
        compare_node(&mut out, &g, case.get("elkjs").expect("elkjs result"));
        if !out.is_empty() {
            failures.push(format!("{name}: {}", out[..out.len().min(5)].join("; ")));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
