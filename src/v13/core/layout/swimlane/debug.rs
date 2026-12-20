//! Stage dumps for comparing the engine with Mermaid's, pass by pass (see the swimlane
//! notes in `src/v13/core/layout/README.md`): `SW_DEBUG=<calls.jsonl>:<line>` prints the
//! data after each stage as `stage.mjs` does.

use super::{Data, Tuning};
use crate::elk::json::Json;
use crate::v13::core::layout::js_number;
use crate::v13::core::layout::replay::graph_of;

fn s(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_string(), js_number)
}

/// `JSON.stringify` of a string.
pub(crate) fn json_str(v: &str) -> String {
    let mut out = String::from("\"");
    for c in v.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn dump(stage: &str, data: &Data) -> String {
    let mut out = vec![format!("== {stage}")];
    for n in &data.nodes {
        let mut l = format!(
            "N {} {} {} {} {}",
            json_str(&n.id),
            s(n.x),
            s(n.y),
            s(n.width),
            s(n.height)
        );
        if let Some(r) = n.group_title_rect {
            l.push_str(&format!(
                " R {} {} {} {}",
                js_number(r.left),
                js_number(r.right),
                js_number(r.top),
                js_number(r.bottom)
            ));
        }
        out.push(l);
    }
    for e in &data.edges {
        let pts: Vec<String> = e
            .pts()
            .iter()
            .map(|p| format!("{},{}", js_number(p.x), js_number(p.y)))
            .collect();
        out.push(format!("E {} {}", json_str(&e.id), pts.join(" ")));
    }
    if let Some(l) = &data.lane_order {
        out.push(format!("L {}", l.join("|")));
    }
    out.join("\n")
}

pub(crate) fn tuning_of(j: Option<&Json>) -> Tuning {
    let b = |k: &str| match j.and_then(|j| j.get(k)) {
        Some(Json::Bool(v)) => Some(*v),
        _ => None,
    };
    Tuning {
        ignore_cross_lane_edges: b("ignoreCrossLaneEdges"),
        optimize_ranks_by_crossings: b("optimizeRanksByCrossings"),
        automatic_lane_ordering: b("automaticLaneOrdering"),
    }
}

/// The stage dumps of one recorded call (`{ g: [graph, tuning] }`).
pub(crate) fn stages(rec: &Json) -> String {
    let g = rec.get("g").expect("g");
    let Json::Arr(args) = g else { panic!("g") };
    let graph = graph_of(&args[0]);
    let tuning = tuning_of(args.get(1));
    let mut data = super::adapter::to_layout_data(&graph, tuning).expect("valid graph");
    super::empty_nested_groups(&mut data);
    super::helpers::prepare_layout_for_swimlanes(&mut data);
    super::edge_labels::create_edge_label_nodes(&mut data);
    let mut outs: Vec<String> = Vec::new();
    super::pipeline::run_core(&mut data, &mut |stage, d| outs.push(dump(stage, d)));
    outs.join("\n")
}

#[test]
fn debug_stages() {
    let Ok(spec) = std::env::var("SW_DEBUG") else {
        return;
    };
    let (file, line) = spec.rsplit_once(':').expect("file:line");
    let src = std::fs::read_to_string(file).expect("calls");
    let l = src.lines().nth(line.parse().expect("line")).expect("line");
    let rec = Json::parse(l).expect("json");
    println!("{}", stages(&rec));
}

/// Times every call of a replay file (`SW_TIME=<fixture file>`), printing the slow ones.
#[test]
fn time_calls() {
    let Ok(path) = std::env::var("SW_TIME") else {
        return;
    };
    let src = std::fs::read_to_string(&path).expect("file");
    let mut all = Vec::new();
    for line in src.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(case), Some(input)) = (parts.next(), parts.next()) else {
            continue;
        };
        let j = Json::parse(input).expect("json");
        let graph = graph_of(j.get("graph").expect("graph"));
        let tuning = tuning_of(j.opt("tuning"));
        let t = std::time::Instant::now();
        let _ = super::swimlane(&graph, tuning);
        all.push((
            t.elapsed().as_secs_f64() * 1000.0,
            case.to_string(),
            graph.nodes.len(),
            graph.edges.len(),
        ));
    }
    all.sort_by(|a, b| b.0.partial_cmp(&a.0).expect("finite"));
    let total: f64 = all.iter().map(|a| a.0).sum();
    println!("total {total:.0} ms");
    for a in all.iter().take(15) {
        println!("{:.1} ms {} nodes {} edges {}", a.0, a.1, a.2, a.3);
    }
}

/// Times the stages of one call (`SW_STAGES=<fixture file>:<case>`).
#[test]
fn time_stages() {
    let Ok(spec) = std::env::var("SW_STAGES") else {
        return;
    };
    let (path, want) = spec
        .rsplit_once(':')
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .expect("file:case");
    let src = std::fs::read_to_string(&path).expect("file");
    for line in src.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(case), Some(input)) = (parts.next(), parts.next()) else {
            continue;
        };
        if !case.ends_with(&format!(":{want}")) {
            continue;
        }
        let j = Json::parse(input).expect("json");
        let graph = graph_of(j.get("graph").expect("graph"));
        let tuning = tuning_of(j.opt("tuning"));
        let t = std::time::Instant::now();
        let mut data = super::adapter::to_layout_data(&graph, tuning).expect("valid graph");
        super::empty_nested_groups(&mut data);
        super::helpers::prepare_layout_for_swimlanes(&mut data);
        super::edge_labels::create_edge_label_nodes(&mut data);
        let mut last = t.elapsed();
        super::pipeline::run_core(&mut data, &mut |stage, _| {
            let now = t.elapsed();
            println!("{stage}: {:.1} ms", (now - last).as_secs_f64() * 1000.0);
            last = now;
        });
    }
}
