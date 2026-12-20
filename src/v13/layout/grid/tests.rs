//! Replays the `grid` calls recorded from Mermaid 13.0.0
//! (`tools/conformance/v13-layout/grid/record.sh`, `tests/fixtures/v13-layout/grid.txt`) bit
//! for bit, warnings included; and checks that hostile graphs stay bounded.

use super::{layout_grid, Limits, LIMITS};
use crate::elk::json::Json;
use crate::v13::core::config::{Map, Value};
use crate::v13::core::layout::replay::{canon_model, graph_of, num, replay};
use crate::v13::core::layout::types::*;

/// A config value from its recorded JSON (rec.mjs spells NaN and the infinities as strings).
fn value_of(j: &Json) -> Value {
    match j {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Num(n) => Value::Num(*n),
        Json::Str(_) => match num(j) {
            Some(n) => Value::Num(n),
            None => Value::Str(j.as_str().unwrap_or_default().to_string()),
        },
        Json::Arr(a) => Value::Arr(a.iter().map(value_of).collect()),
        Json::Obj(m) => Value::Obj(Map::from_vec(
            m.iter().map(|(k, v)| (k.clone(), value_of(v))).collect(),
        )),
    }
}

fn run(j: &Json) -> String {
    let graph = graph_of(j.get("graph").expect("graph"));
    let grid = j.opt("grid").map(value_of);
    let limits = j.opt("limits").map_or(LIMITS, |l| {
        let f = |k: &str| l.opt(k).and_then(num).unwrap_or(f64::NAN);
        Limits {
            vertices: f("vertices"),
            search: f("search"),
            enough: f("enough"),
            total: f("total"),
        }
    });
    let mut warns = Vec::new();
    match layout_grid(&graph, grid.as_ref(), &limits, &mut warns) {
        Ok(m) => {
            let mut out = canon_model(&m);
            for w in warns {
                out.push_str(&format!("\nW {} {}", w.code, w.message));
            }
            out
        }
        Err(e) => format!("ERR {e}"),
    }
}

#[test]
fn grid_replays_bit_exact() {
    replay("grid", run);
}

fn node(id: &str, w: f64, h: f64, parent: Option<&str>) -> LayoutNode {
    LayoutNode {
        id: id.into(),
        width: w,
        height: h,
        parent: parent.map(str::to_string),
        ..LayoutNode::default()
    }
}

fn edge(id: String, s: &str, t: &str, label: bool) -> LayoutEdge {
    LayoutEdge {
        id,
        source: s.into(),
        target: t.into(),
        min_len: 1.0,
        label: label.then_some(Size {
            width: 40.0,
            height: 19.0,
        }),
        ..LayoutEdge::default()
    }
}

fn timed(name: &str, graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    let start = std::time::Instant::now();
    let mut warns = Vec::new();
    let r = layout_grid(graph, None, &LIMITS, &mut warns);
    let took = start.elapsed();
    eprintln!("{name}: {took:?}");
    // Generous: debug builds on a loaded machine. Release runs these in well under a second.
    assert!(took.as_secs() < 60, "{name} took {took:?}");
    r
}

/// Groups nested 100 deep (flowchart's `maxDepth`), each with a node and edges across
/// levels: nesting, placement and the scene walk each level once.
#[test]
fn deep_nesting_stays_bounded() {
    let depth = 100;
    let mut g = LayoutGraph::default();
    for i in 0..depth {
        g.groups.push(LayoutGroup {
            id: format!("g{i}"),
            parent: (i > 0).then(|| format!("g{}", i - 1)),
            padding: Sides4 {
                top: 8.0,
                right: 8.0,
                bottom: 8.0,
                left: 8.0,
            },
            title: Some(Size {
                width: 30.0,
                height: 19.0,
            }),
            ..LayoutGroup::default()
        });
        g.nodes
            .push(node(&format!("n{i}"), 40.0, 30.0, Some(&format!("g{i}"))));
    }
    for i in 1..depth {
        g.edges.push(edge(
            format!("e{i}"),
            &format!("n{}", i - 1),
            &format!("n{i}"),
            i % 3 == 0,
        ));
        g.edges
            .push(edge(format!("f{i}"), "n0", &format!("g{i}"), false));
    }
    let m = timed("deep nesting", &g).expect("a layout");
    assert_eq!(m.edges.len(), g.edges.len());
}

/// A group that holds itself is refused, not walked for ever.
#[test]
fn nesting_cycle_is_refused() {
    let mut g = LayoutGraph::default();
    for (id, parent) in [("a", "b"), ("b", "a")] {
        g.groups.push(LayoutGroup {
            id: id.into(),
            parent: Some(parent.into()),
            ..LayoutGroup::default()
        });
    }
    let err = layout_grid(&g, None, &LIMITS, &mut Vec::new()).unwrap_err();
    assert!(err.message.contains("nested inside itself"), "{err}");
}

/// A hub with many edges, many self-loops, a wide grid of nodes: the budgets and limits keep
/// each bounded.
#[test]
fn hostile_graphs_stay_bounded() {
    // A star: one hub, 600 leaves, labelled edges both ways.
    let mut g = LayoutGraph::default();
    g.nodes.push(node("hub", 120.0, 60.0, None));
    for i in 0..600 {
        g.nodes.push(node(&format!("n{i}"), 60.0, 30.0, None));
        g.edges
            .push(edge(format!("e{i}"), "hub", &format!("n{i}"), i % 2 == 0));
    }
    timed("star", &g).expect("a layout");
    // Self-loops on one node among many others.
    let mut g = LayoutGraph::default();
    for i in 0..400 {
        g.nodes.push(node(&format!("n{i}"), 60.0, 30.0, None));
    }
    for i in 0..300 {
        g.edges.push(edge(format!("l{i}"), "n0", "n0", i % 2 == 0));
    }
    let _ = timed("loops", &g);
    // Many nodes, chained, all in one row.
    let mut g = LayoutGraph::default();
    for i in 0..2000 {
        let mut n = node(&format!("n{i}"), 50.0, 20.0, None);
        n.placement = Some(LayoutPlacement {
            row: Some(Loose::Num(1.0)),
            ..LayoutPlacement::default()
        });
        g.nodes.push(n);
        if i > 0 {
            g.edges.push(edge(
                format!("e{i}"),
                &format!("n{}", i - 1),
                &format!("n{i}"),
                true,
            ));
        }
    }
    timed("row", &g).expect("a layout");
    // Many nodes, many crossing edges.
    let mut g = LayoutGraph::default();
    for i in 0..1500 {
        g.nodes.push(node(&format!("n{i}"), 50.0, 20.0, None));
    }
    for i in 0..3000usize {
        let (a, b) = ((i * 7919) % 1500, (i * 104_729 + 13) % 1500);
        g.edges.push(edge(
            format!("e{i}"),
            &format!("n{a}"),
            &format!("n{b}"),
            i % 5 == 0,
        ));
    }
    let _ = timed("tangle", &g);
}
