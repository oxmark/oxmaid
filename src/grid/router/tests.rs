//! Replays `routeGridEdges` calls recorded from Mermaid 12.4.1.
//!
//! `tests/fixtures/grid/router-calls.json` holds the calls recorded while
//! rendering Mermaid's grid e2e corpus, compacted by
//! `tools/conformance/grid-router-fixture.py`. `GRID_ROUTER_CASES` names
//! other fixtures in the same format (separated by `:`), such as random
//! routing problems. Run with
//! `GRID_ROUTER_CASES=... cargo test --release --lib grid::router -- --nocapture`.

use super::*;
use crate::elk::json::Json;

fn num(j: &Json) -> f64 {
    match j {
        Json::Num(n) => *n,
        Json::Str(s) => match s.as_str() {
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            _ => f64::NAN,
        },
        _ => f64::NAN,
    }
}

fn opt_num(j: &Json) -> Option<f64> {
    (!matches!(j, Json::Null)).then(|| num(j))
}

fn opt_str(j: &Json) -> Option<String> {
    j.as_str().map(str::to_string)
}

struct Case {
    file: String,
    nodes: Vec<GridNode>,
    edges: Vec<GridEdge>,
    containers: Vec<GridContainerLayoutMeta>,
    items: Vec<GridItemLayoutMeta>,
    loops: Vec<(String, GridLabelSpanRequirement)>,
    expected: Result<Vec<Vec<(f64, f64)>>, String>,
}

fn parse_case(c: &Json) -> Case {
    let nodes = c
        .get("nodes")
        .unwrap()
        .as_arr()
        .iter()
        .map(|n| {
            let n = n.as_arr();
            GridNode {
                id: n[0].as_str().unwrap().to_string(),
                x: opt_num(&n[1]),
                y: opt_num(&n[2]),
                width: opt_num(&n[3]),
                height: opt_num(&n[4]),
                is_group: num(&n[5]) != 0.0,
                parent_id: opt_str(&n[6]),
                group_title_rect: match &n[7] {
                    Json::Arr(t) => Some(RouterRect {
                        left: num(&t[0]),
                        right: num(&t[1]),
                        top: num(&t[2]),
                        bottom: num(&t[3]),
                    }),
                    _ => None,
                },
                is_edge_label: num(&n[8]) != 0.0,
            }
        })
        .collect();
    let edges = c
        .get("edges")
        .unwrap()
        .as_arr()
        .iter()
        .map(|e| {
            let e = e.as_arr();
            GridEdge {
                id: e[0].as_str().unwrap().to_string(),
                start: opt_str(&e[1]),
                end: opt_str(&e[2]),
            }
        })
        .collect();
    let nums = |j: &Json| j.as_arr().iter().map(num).collect::<Vec<f64>>();
    let containers = c
        .get("containers")
        .unwrap()
        .as_arr()
        .iter()
        .map(|k| {
            let k = k.as_arr();
            GridContainerLayoutMeta {
                id: k[0].as_str().unwrap().to_string(),
                left: num(&k[1]),
                top: num(&k[2]),
                width: num(&k[3]),
                height: num(&k[4]),
                content_left: num(&k[5]),
                content_top: num(&k[6]),
                content_right: num(&k[7]),
                content_bottom: num(&k[8]),
                vertical_corridors: nums(&k[9]),
                horizontal_corridors: nums(&k[10]),
            }
        })
        .collect();
    let items = c
        .get("items")
        .unwrap()
        .as_arr()
        .iter()
        .map(|m| {
            let m = m.as_arr();
            GridItemLayoutMeta {
                id: m[0].as_str().unwrap().to_string(),
                container_id: m[1].as_str().unwrap().to_string(),
                row: num(&m[2]),
                column: num(&m[3]),
                cell_left: num(&m[4]),
                cell_top: num(&m[5]),
                cell_width: num(&m[6]),
                cell_height: num(&m[7]),
                left_corridor_x: num(&m[8]),
                right_corridor_x: num(&m[9]),
                top_corridor_y: num(&m[10]),
                bottom_corridor_y: num(&m[11]),
            }
        })
        .collect();
    let loops = c
        .get("selfLoops")
        .unwrap()
        .as_arr()
        .iter()
        .map(|l| {
            let l = l.as_arr();
            (
                l[0].as_str().unwrap().to_string(),
                GridLabelSpanRequirement {
                    along: num(&l[1]),
                    cross: num(&l[2]),
                    start_inset: num(&l[3]),
                    end_inset: num(&l[4]),
                    required_along_span: num(&l[5]),
                },
            )
        })
        .collect();
    let expected = match c.get("error") {
        Some(e) => Err(e.as_str().unwrap_or("").to_string()),
        None => Ok(c
            .get("points")
            .unwrap()
            .as_arr()
            .iter()
            .map(|e| {
                e.as_arr()
                    .iter()
                    .map(|p| (num(&p.as_arr()[0]), num(&p.as_arr()[1])))
                    .collect()
            })
            .collect()),
    };
    Case {
        file: c
            .get("file")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        nodes,
        edges,
        containers,
        items,
        loops,
        expected,
    }
}

fn load(path: &str) -> Vec<Case> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Json::parse(&text)
        .unwrap()
        .as_arr()
        .iter()
        .map(parse_case)
        .collect()
}

/// JSON cannot tell `-0` from `0`.
fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits() || (a == 0.0 && b == 0.0) || (a.is_nan() && b.is_nan())
}

fn run(case: &Case) -> Result<(), String> {
    let got = route_grid_edges(GridRouteInput {
        nodes: &case.nodes,
        edges: &case.edges,
        containers: &case.containers,
        items: &case.items,
        self_loop_labels: &case.loops,
    });
    match (&case.expected, got) {
        (Err(want), Err(got)) => {
            if want == got.message() {
                Ok(())
            } else {
                Err(format!("error {got:?}, want {want:?}"))
            }
        }
        (Err(want), Ok(_)) => Err(format!("routed, want error {want:?}")),
        (Ok(_), Err(got)) => Err(format!("error {got:?}")),
        (Ok(want), Ok(got)) => {
            for (i, (w, g)) in want.iter().zip(&got).enumerate() {
                let equal = w.len() == g.len()
                    && w.iter()
                        .zip(g)
                        .all(|(w, g)| same(w.0, g.x) && same(w.1, g.y));
                if !equal {
                    let g: Vec<(f64, f64)> = g.iter().map(|p| (p.x, p.y)).collect();
                    return Err(format!(
                        "edge {} ({}): got {g:?}, want {w:?}",
                        i, case.edges[i].id
                    ));
                }
            }
            Ok(())
        }
    }
}

fn check(paths: &[String]) {
    let mut total = 0;
    let mut failures = Vec::new();
    for path in paths {
        for (i, case) in load(path).iter().enumerate() {
            total += 1;
            if let Err(e) = run(case) {
                failures.push(format!("{path}#{i} {}: {e}", case.file));
            }
        }
    }
    for f in failures.iter().take(20) {
        eprintln!("{f}");
    }
    eprintln!("{} of {total} routing calls match", total - failures.len());
    assert!(failures.is_empty(), "{} mismatches", failures.len());
}

#[test]
fn grid_router_matches_mermaid() {
    check(&[concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/grid/router-calls.json"
    )
    .to_string()]);
}

#[test]
fn grid_router_matches_extra_cases() {
    let Ok(paths) = std::env::var("GRID_ROUTER_CASES") else {
        return;
    };
    let paths: Vec<String> = paths.split(':').map(str::to_string).collect();
    check(&paths);
}

/// Times the router on the cases of `GRID_ROUTER_BENCH` (a fixture path):
/// `GRID_ROUTER_BENCH=... cargo test --release --lib grid_router_bench -- --ignored --nocapture`.
#[test]
#[ignore]
fn grid_router_bench() {
    let path = std::env::var("GRID_ROUTER_BENCH").expect("GRID_ROUTER_BENCH");
    let cases = load(&path);
    let rounds: usize = std::env::var("GRID_ROUTER_ROUNDS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(5);
    let start = std::time::Instant::now();
    let mut slowest = (std::time::Duration::ZERO, String::new());
    for case in &cases {
        let t = std::time::Instant::now();
        for _ in 0..rounds {
            let _ = route_grid_edges(GridRouteInput {
                nodes: &case.nodes,
                edges: &case.edges,
                containers: &case.containers,
                items: &case.items,
                self_loop_labels: &case.loops,
            });
        }
        let d = t.elapsed() / rounds as u32;
        if d > slowest.0 {
            slowest = (d, format!("{} ({} edges)", case.file, case.edges.len()));
        }
    }
    eprintln!(
        "{} cases x {rounds}: {:?} per round; slowest {:?} {}",
        cases.len(),
        start.elapsed() / rounds as u32,
        slowest.0,
        slowest.1
    );
}
