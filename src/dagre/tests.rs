//! Checks the port against layouts recorded from dagre-d3-es.
//!
//! `tests/fixtures/dagre/random.json` holds random graphs laid out by
//! dagre-d3-es 7.0.14 (`node tools/conformance/dagre-random.mjs 120
//! random.json 4242`). `DAGRE_CASES` names other JSON files (separated by
//! `:`) holding recorded `layout(g)` calls, either a list of
//! `{input, output}` or a list of `{calls: [{input, output}]}`, such as
//! the calls recorded from Mermaid renders. Run with
//! `DAGRE_CASES=... cargo test --release --lib dagre::tests -- --nocapture`.

use super::graph::{EdgeObj, Graph};
use super::jsmap::Id;
use super::layout::{layout, EdgeAttrs, EdgeResult, GraphAttrs, InputEdge, InputNode};
use crate::elk::json::Json;

/// A laid out node: center and size.
type Out = (f64, f64, Option<(f64, f64)>);

#[derive(Clone)]
struct N {
    size: Option<(Option<f64>, Option<f64>)>,
    out: Option<Out>,
}

impl InputNode for N {
    fn size(&self) -> Option<(Option<f64>, Option<f64>)> {
        self.size
    }
    fn set_layout(&mut self, x: f64, y: f64, size: Option<(f64, f64)>) {
        self.out = Some((x, y, size));
    }
}

#[derive(Clone)]
struct E {
    attrs: EdgeAttrs,
    out: Option<EdgeResult>,
}

impl InputEdge for E {
    fn attrs(&self) -> EdgeAttrs {
        self.attrs.clone()
    }
    fn set_layout(&mut self, r: EdgeResult) {
        self.out = Some(r);
    }
}

/// JavaScript `Number(x)` over a recorded value.
fn num(j: &Json) -> f64 {
    if let Some(x) = j.as_f64() {
        return x;
    }
    if let Some(s) = j.as_str() {
        if s == "U" || s == "NaN" {
            return f64::NAN;
        }
        let t = s.trim();
        return if t.is_empty() {
            0.0
        } else {
            t.parse().unwrap_or(f64::NAN)
        };
    }
    if let Some(b) = j.as_bool() {
        return if b { 1.0 } else { 0.0 };
    }
    0.0
}

fn opt_num(j: &Json, k: &str) -> Option<f64> {
    j.opt(k).map(num)
}

fn opt_str(j: &Json, k: &str) -> Option<String> {
    j.opt(k)
        .and_then(|v| v.as_str())
        .filter(|s| *s != "U")
        .map(String::from)
}

fn id_of(j: &Json) -> Option<Id> {
    j.as_str().map(Id::from)
}

fn run_case(input: &Json, output: &Json) -> Result<(), String> {
    let gj = input.get("graph").unwrap();
    let attrs = GraphAttrs {
        nodesep: opt_num(gj, "nodesep"),
        edgesep: opt_num(gj, "edgesep"),
        ranksep: opt_num(gj, "ranksep"),
        marginx: opt_num(gj, "marginx"),
        marginy: opt_num(gj, "marginy"),
        rankdir: opt_str(gj, "rankdir"),
        align: opt_str(gj, "align"),
        ranker: opt_str(gj, "ranker"),
        acyclicer: opt_str(gj, "acyclicer"),
    };
    let mut g: Graph<N, E> = Graph::new(
        true,
        true,
        true,
        |_| N {
            size: None,
            out: None,
        },
        || E {
            attrs: EdgeAttrs::default(),
            out: None,
        },
    );
    let nodes = input.get("nodes").unwrap().as_arr();
    for n in nodes {
        let v = id_of(n.get("v").unwrap()).unwrap();
        let size = if n.opt("undef").is_some() {
            None
        } else {
            Some((opt_num(n, "width"), opt_num(n, "height")))
        };
        g.set_node(&v, N { size, out: None });
    }
    for n in nodes {
        let v = id_of(n.get("v").unwrap()).unwrap();
        if let Some(p) = n.opt("parent").and_then(id_of) {
            g.set_parent(&v, Some(&p));
        }
    }
    for e in input.get("edges").unwrap().as_arr() {
        let v = id_of(e.get("v").unwrap()).unwrap();
        let w = id_of(e.get("w").unwrap()).unwrap();
        let name = e.opt("name").and_then(id_of);
        let attrs = EdgeAttrs {
            minlen: opt_num(e, "minlen"),
            weight: opt_num(e, "weight"),
            width: opt_num(e, "width"),
            height: opt_num(e, "height"),
            labeloffset: opt_num(e, "labeloffset"),
            labelpos: opt_str(e, "labelpos"),
        };
        g.set_edge(&v, &w, name.as_ref(), Some(E { attrs, out: None }));
    }
    let mut counter = input.opt("counter").map_or(0.0, num) as u64;
    let (w, h) = layout(&mut g, &attrs, &mut counter)?;
    let close = |a: f64, b: Option<f64>| match b {
        None => a.is_nan(),
        Some(b) => a == b || (a.is_nan() && b.is_nan()),
    };
    let mut errs = Vec::new();
    let og = output.get("graph").unwrap();
    if !close(w, og.opt("width").and_then(Json::as_f64))
        || !close(h, og.opt("height").and_then(Json::as_f64))
    {
        errs.push(format!("graph size {w},{h} vs {og}"));
    }
    for n in output.get("nodes").unwrap().as_arr() {
        let v = n.get("v").unwrap().as_str().unwrap();
        let Some(x) = n.opt("x") else { continue };
        let (ox, oy, size) = g.n(v).out.unwrap();
        if !close(ox, x.as_f64()) || !close(oy, n.opt("y").and_then(Json::as_f64)) {
            errs.push(format!("node {v}: {ox},{oy} vs {n}"));
        }
        if let Some((w, h)) = size {
            if !close(w, n.opt("width").and_then(Json::as_f64))
                || !close(h, n.opt("height").and_then(Json::as_f64))
            {
                errs.push(format!("node {v} size: {w},{h} vs {n}"));
            }
        }
    }
    for e in output.get("edges").unwrap().as_arr() {
        let obj = EdgeObj {
            v: id_of(e.get("v").unwrap()).unwrap(),
            w: id_of(e.get("w").unwrap()).unwrap(),
            name: e.opt("name").and_then(id_of),
        };
        let r = g.e(&obj).out.clone().unwrap();
        let pts = e.opt("points").map(Json::as_arr).unwrap_or(&[]);
        let same = pts.len() == r.points.len()
            && pts.iter().zip(&r.points).all(|(p, q)| {
                close(q.x, p.opt("x").and_then(Json::as_f64))
                    && close(q.y, p.opt("y").and_then(Json::as_f64))
            });
        let lab_same = match (e.opt("x").and_then(Json::as_f64), r.label) {
            (None, None) => true,
            (Some(x), Some(p)) => {
                close(p.x, Some(x)) && close(p.y, e.opt("y").and_then(Json::as_f64))
            }
            _ => false,
        };
        if !same || !lab_same {
            errs.push(format!(
                "edge {}->{}: {:?} {:?} vs {e}",
                obj.v, obj.w, r.points, r.label
            ));
        }
    }
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs.into_iter().take(4).collect::<Vec<_>>().join("\n  "))
    }
}

#[test]
fn recorded_layouts() {
    // `DAGRE_CASES` lists files like `PATH` does (`:` or `;` on Windows).
    let paths: Vec<std::path::PathBuf> = match std::env::var_os("DAGRE_CASES") {
        Some(v) => std::env::split_paths(&v).collect(),
        None => vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("dagre")
            .join("random.json")],
    };
    let (mut ok, mut bad) = (0, 0);
    for file in &paths {
        let src = std::fs::read_to_string(file).unwrap();
        let path = file.display();
        let root = Json::parse(&src).unwrap();
        let mut calls = Vec::new();
        for (i, item) in root.as_arr().iter().enumerate() {
            match item.opt("calls") {
                Some(c) => {
                    for (k, call) in c.as_arr().iter().enumerate() {
                        calls.push((format!("{path}#{i}.{k}"), call));
                    }
                }
                None => calls.push((format!("{path}#{i}"), item)),
            }
        }
        for (name, call) in calls {
            let out = call.get("output").unwrap();
            if out.opt("error").is_some() {
                continue;
            }
            let r = std::panic::catch_unwind(|| run_case(call.get("input").unwrap(), out));
            match r {
                Ok(Ok(())) => ok += 1,
                Ok(Err(e)) => {
                    bad += 1;
                    if bad <= 8 {
                        eprintln!("{name}:\n  {e}");
                    }
                }
                Err(_) => {
                    bad += 1;
                    eprintln!("{name}: panicked");
                }
            }
        }
    }
    eprintln!("dagre: {ok} identical, {bad} different");
    assert_eq!(bad, 0);
}
