//! The `LayoutData` the requirement renderer hands the ELK glue, against
//! the one Mermaid 12.3 recorded (`layouts.jsonl`, see `elk::mermaid::tests`).
//!
//! `ELK_MERMAID=/path/layouts.jsonl ELK_CORPUS=/path/e2e/diagrams cargo test
//! --lib requirement::elk_tests -- --nocapture` renders every recorded
//! requirement case and compares the data before and after the layout.

use super::render::LAST_LAYOUT;
use crate::elk::json::Json;
use crate::elk::mermaid::LayoutData;

fn n(j: &Json, k: &str) -> Option<f64> {
    j.get(k).and_then(Json::as_f64)
}

fn s(j: &Json, k: &str) -> Option<String> {
    j.get(k).and_then(Json::as_str).map(str::to_string)
}

fn cmp(out: &mut Vec<String>, what: String, a: Option<f64>, b: Option<f64>, tol: f64) {
    let same = match (a, b) {
        (Some(x), Some(y)) => (x - y).abs() <= tol,
        (None, None) => true,
        _ => false,
    };
    if !same {
        out.push(format!("{what}: {a:?} != {b:?}"));
    }
}

fn compare(data: &LayoutData, j: &Json, after: bool, tol: f64) -> Vec<String> {
    let mut out = Vec::new();
    let nodes = j.get("nodes").map(Json::as_arr).unwrap_or(&[]);
    if nodes.len() != data.nodes.len() {
        return vec![format!("{} nodes != {}", nodes.len(), data.nodes.len())];
    }
    for (jn, nd) in nodes.iter().zip(&data.nodes) {
        let id = s(jn, "id").unwrap_or_default();
        if id != nd.id {
            out.push(format!("node {id} != {}", nd.id));
            continue;
        }
        cmp(
            &mut out,
            format!("{id}.width"),
            n(jn, "width"),
            nd.width,
            tol,
        );
        cmp(
            &mut out,
            format!("{id}.height"),
            n(jn, "height"),
            nd.height,
            tol,
        );
        if after {
            cmp(&mut out, format!("{id}.x"), n(jn, "x"), nd.x, tol);
            cmp(&mut out, format!("{id}.y"), n(jn, "y"), nd.y, tol);
        }
    }
    let edges = j.get("edges").map(Json::as_arr).unwrap_or(&[]);
    if edges.len() != data.edges.len() {
        out.push(format!("{} edges != {}", edges.len(), data.edges.len()));
        return out;
    }
    for (je, e) in edges.iter().zip(&data.edges) {
        let id = s(je, "id").unwrap_or_default();
        if id != e.id
            || s(je, "start") != e.start
            || s(je, "end") != e.end
            || s(je, "arrowTypeStart") != e.arrow_type_start
            || s(je, "arrowTypeEnd") != e.arrow_type_end
            || s(je, "label") != e.label
        {
            out.push(format!("edge {id} != {}", e.id));
            continue;
        }
        cmp(
            &mut out,
            format!("{id}.width"),
            n(je, "width"),
            e.width,
            tol,
        );
        cmp(
            &mut out,
            format!("{id}.height"),
            n(je, "height"),
            e.height,
            tol,
        );
        if after {
            cmp(&mut out, format!("{id}.x"), n(je, "x"), e.x, tol);
            cmp(&mut out, format!("{id}.y"), n(je, "y"), e.y, tol);
            if s(je, "curve") != e.curve {
                out.push(format!("{id}.curve"));
            }
            let pts: Vec<(f64, f64)> = je
                .get("points")
                .map(Json::as_arr)
                .unwrap_or(&[])
                .iter()
                .map(|p| (n(p, "x").unwrap_or(f64::NAN), n(p, "y").unwrap_or(f64::NAN)))
                .collect();
            let ours: Vec<(f64, f64)> = e
                .points
                .as_ref()
                .map(|ps| ps.iter().map(|p| (p.x, p.y)).collect())
                .unwrap_or_default();
            if pts.len() != ours.len()
                || pts
                    .iter()
                    .zip(&ours)
                    .any(|(a, b)| (a.0 - b.0).abs() > tol || (a.1 - b.1).abs() > tol)
            {
                out.push(format!("{id}.points: {pts:?} != {ours:?}"));
            }
        }
    }
    out
}

#[test]
fn mermaid_layout_data() {
    let Ok(path) = std::env::var("ELK_MERMAID") else {
        return;
    };
    let corpus = std::env::var("ELK_CORPUS").unwrap_or("/tmp/mermaid/e2e/diagrams".into());
    let tol: f64 = std::env::var("ELK_TOL")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    let filter = std::env::var("ELK_CASE").ok().filter(|s| !s.is_empty());
    let options = crate::RenderOptions {
        id_prefix: "d".into(),
        ..crate::RenderOptions::mermaid12()
    };
    let text = std::fs::read_to_string(path).unwrap();
    let (mut total, mut before_ok, mut after_ok) = (0, 0, 0);
    for line in text
        .lines()
        .filter(|l| l.contains(r#""type":"requirement""#))
    {
        let rec = Json::parse(line).unwrap();
        let case = format!(
            "requirement-{:04}",
            n(&rec, "index").unwrap_or(0.0) as usize
        );
        if filter
            .as_ref()
            .is_some_and(|f| !f.split(',').any(|c| c == case))
        {
            continue;
        }
        let Some(layout) = rec.get("layouts").and_then(|l| l.as_arr().first()) else {
            continue;
        };
        let file = s(&rec, "file").unwrap();
        let src = std::fs::read_to_string(format!("{corpus}/{file}")).unwrap();
        total += 1;
        LAST_LAYOUT.with(|l| *l.borrow_mut() = None);
        let rendered = crate::render_with(&src, &options);
        let Some((before, after)) = LAST_LAYOUT.with(|l| l.borrow_mut().take()) else {
            eprintln!("{case}: no ELK layout ({:?})", rendered.err());
            continue;
        };
        let d1 = compare(&before, layout.get("before").unwrap(), false, tol);
        let d2 = compare(&after, layout.get("after").unwrap(), true, tol);
        before_ok += usize::from(d1.is_empty());
        after_ok += usize::from(d2.is_empty());
        if !d1.is_empty() {
            eprintln!(
                "{case} before ({file}): {}",
                d1[..d1.len().min(4)].join(" | ")
            );
        } else if !d2.is_empty() {
            eprintln!(
                "{case} after ({file}): {}",
                d2[..d2.len().min(4)].join(" | ")
            );
        }
    }
    eprintln!("requirement LayoutData: before {before_ok}/{total}, after {after_ok}/{total}");
}
