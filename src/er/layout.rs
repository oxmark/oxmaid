//! The `LayoutData` Mermaid's ER diagram hands its ELK layout
//! (`erDb.getData()`, measured by `rendering-util/render.ts`), and the run of
//! the ELK glue on it.

use super::Er;
use crate::config::Value;
use crate::elk::mermaid::{self, ElkConfig, LayoutData, Node, OptValue, Outline, Size};

/// A measured entity box: its index in `chart.entities` and its size.
pub(super) struct EntitySize {
    pub index: usize,
    pub width: f64,
    pub height: f64,
}

/// The id Mermaid gives the node of an entity or subgraph name.
pub(super) fn node_id(chart: &Er, name: &str) -> String {
    if chart.subgraphs.iter().any(|g| g.id == name) {
        return name.to_string();
    }
    match chart.entities.iter().position(|e| e.name == name) {
        Some(k) => format!("entity-{name}-{k}"),
        None => name.to_string(),
    }
}

/// `config.elk`, with Mermaid's defaults.
fn elk_config(chart: &Er) -> ElkConfig {
    let raw = chart.config.raw.as_ref();
    let get = |key: &str| raw.and_then(|r| r.path(&format!("elk.{key}")));
    let bool_or = |key: &str, default: bool| get(key).and_then(Value::as_bool).unwrap_or(default);
    let str_or = |key: &str, default: Option<&str>| {
        get(key)
            .and_then(Value::as_str)
            .or(default)
            .map(str::to_string)
    };
    ElkConfig {
        merge_edges: Some(bool_or("mergeEdges", false)),
        straighten_edges: Some(bool_or("straightenEdges", true)),
        line_hops: Some(match get("lineHops") {
            Some(Value::Bool(b)) => OptValue::Bool(*b),
            Some(Value::Str(s)) => OptValue::Str(s.clone()),
            _ => OptValue::Bool(true),
        }),
        preset: str_or("preset", Some("default")),
        node_placement_strategy: str_or("nodePlacementStrategy", None),
        node_placement_alignment: str_or("nodePlacementAlignment", None),
        cycle_breaking_strategy: str_or("cycleBreakingStrategy", None),
        layering_strategy: str_or("layeringStrategy", None),
        layering_layer_bound: Some(
            get("layeringLayerBound")
                .and_then(Value::as_f64)
                .unwrap_or(4.0),
        ),
        force_node_model_order: Some(bool_or("forceNodeModelOrder", false)),
        consider_model_order: str_or("considerModelOrder", Some("NODES_AND_EDGES")),
        keep_entry_node_on_top: Some(bool_or("keepEntryNodeOnTop", false)),
        orient_feedback_edges: Some(bool_or("orientFeedbackEdges", true)),
    }
}

/// `erDb.getData()` with the sizes Mermaid measures before the layout:
/// `entities` the drawn entity boxes, `titles` the unwrapped subgraph
/// titles, `edge_labels` the relationship labels (`None` when empty).
pub(super) fn layout_data(
    chart: &Er,
    entities: &[EntitySize],
    titles: &[(f64, f64)],
    edge_labels: &[Option<(f64, f64)>],
) -> LayoutData {
    let grid = chart.config.layout.as_deref() == Some("grid");
    // `getData`: the first subgraph listing a name is its parent, unless
    // that would nest a subgraph inside itself.
    let mut parents: std::collections::HashMap<String, String> = Default::default();
    for g in chart.subgraphs.iter().rev() {
        for m in &g.members {
            if !crate::containment::would_create_cycle(m, &g.id, &parents) {
                parents.insert(m.clone(), g.id.clone());
            }
        }
    }
    let parent = |name: &str| parents.get(name).cloned();
    let mut nodes = Vec::new();
    for (i, group) in chart.subgraphs.iter().enumerate().rev() {
        nodes.push(Node {
            id: group.id.clone(),
            parent_id: parent(&group.id),
            is_group: true,
            shape: Some("rect".into()),
            label: Some(group.title.clone()),
            padding: Some(8.0),
            label_bbox: Some(Size {
                width: titles[i].0,
                height: titles[i].1,
            }),
            dir: group.direction.map(dir_name),
            ..Node::default()
        });
    }
    for e in entities {
        let name = &chart.entities[e.index].name;
        nodes.push(Node {
            id: format!("entity-{name}-{}", e.index),
            parent_id: parent(name),
            shape: Some("erBox".into()),
            label: Some(name.clone()),
            outline: Outline::Rect,
            placement_id: Some(name.clone()),
            width: Some(e.width),
            height: Some(e.height),
            ..Node::default()
        });
    }
    let edges = chart
        .relationships
        .iter()
        .zip(edge_labels)
        .enumerate()
        .map(|(count, (r, label))| {
            let (start, end) = (node_id(chart, &r.from), node_id(chart, &r.to));
            mermaid::Edge {
                id: format!("id_{start}_{end}_{count}"),
                start: Some(start),
                end: Some(end),
                label: Some(r.label.clone()),
                width: label.map(|l| l.0),
                height: label.map(|l| l.1),
                arrow_type_start: Some(arrow_type(r.from_cardinality).into()),
                arrow_type_end: Some(arrow_type(r.to_cardinality).into()),
                ..mermaid::Edge::default()
            }
        })
        .collect();
    LayoutData {
        nodes,
        edges,
        direction: Some(dir_name(chart.direction)),
        elk: Some(elk_config(chart)),
        flowchart_wrapping_width: Some(120.0),
        algorithm: Some(if grid { "grid" } else { "elk.layered" }.into()),
        grid: grid
            .then(|| {
                chart
                    .config
                    .raw
                    .as_ref()
                    .and_then(|r| r.get("grid"))
                    .cloned()
            })
            .flatten(),
        ..LayoutData::default()
    }
}

/// `relSpec.cardX.toLowerCase()`.
fn arrow_type(c: super::Cardinality) -> &'static str {
    use super::Cardinality::*;
    match c {
        ExactlyOne => "only_one",
        ZeroOrOne => "zero_or_one",
        OneOrMore => "one_or_more",
        ZeroOrMore => "zero_or_more",
        Parent => "md_parent",
    }
}

fn dir_name(d: super::Direction) -> String {
    use super::Direction::*;
    match d {
        TopBottom => "TB",
        BottomTop => "BT",
        LeftRight => "LR",
        RightLeft => "RL",
    }
    .to_string()
}

#[cfg(test)]
thread_local! {
    /// The last laid out `LayoutData`, for the oracle test.
    pub(super) static LAST: std::cell::RefCell<Option<LayoutData>> =
        const { std::cell::RefCell::new(None) };
}

/// `ER_ORACLE=/path/layouts.jsonl cargo test --lib er::layout -- --nocapture`
/// compares the `LayoutData` built for each ER case of the SVG fixture with
/// the one Mermaid recorded, before and after its ELK layout.
#[cfg(all(test, feature = "mermaid12"))]
mod tests {
    use crate::elk::json::Json;

    fn unesc(s: &str) -> String {
        let mut out = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                match it.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(o) => out.push(o),
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    fn show(j: Option<&Json>) -> String {
        match j {
            None | Some(Json::Null) => "-".into(),
            Some(Json::Str(s)) => s.clone(),
            Some(Json::Num(n)) => crate::dom::js_num(*n),
            Some(Json::Bool(b)) => b.to_string(),
            Some(j) => format!("{j:?}"),
        }
    }

    #[test]
    fn mermaid_layout_data() {
        let Ok(path) = std::env::var("ER_ORACLE") else {
            return;
        };
        let fixture = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/svg/er.txt"
        ))
        .unwrap();
        let sources: Vec<String> = fixture
            .lines()
            .filter_map(|l| l.strip_prefix(">>> "))
            .map(unesc)
            .collect();
        let first: usize = std::env::var("ER_FIRST")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(208);
        let options = crate::RenderOptions {
            id_prefix: "d".into(),
            ..crate::RenderOptions::mermaid12()
        };
        let (mut same_before, mut same_after, mut total) = (0, 0, 0);
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let rec = Json::parse(line).unwrap();
            if rec.get("type").and_then(Json::as_str) != Some("er") {
                continue;
            }
            let index: usize = match rec.get("index") {
                Some(Json::Str(s)) => s.parse().unwrap(),
                Some(Json::Num(n)) => *n as usize,
                _ => continue,
            };
            let n = index - first;
            let Some(layout) = rec.get("layouts").map(Json::as_arr).and_then(|l| l.first()) else {
                continue;
            };
            total += 1;
            super::LAST.with(|l| *l.borrow_mut() = None);
            let _ = crate::render_with(&sources[n], &options);
            let Some(data) = super::LAST.with(|l| l.borrow_mut().take()) else {
                println!("er-{n}: no layout");
                continue;
            };
            let mut before = Vec::new();
            let mut after = Vec::new();
            let b = layout.get("before").unwrap();
            let a = layout.get("after").unwrap();
            let num = |v: Option<f64>| v.map_or("-".to_string(), crate::dom::js_num);
            let bn = b.get("nodes").map(Json::as_arr).unwrap_or(&[]);
            if bn.len() != data.nodes.len() {
                before.push(format!("node count {} vs {}", bn.len(), data.nodes.len()));
            }
            // `data.nodes` is in paint order once laid out; match by id.
            for j in bn {
                let id = show(j.get("id"));
                let Some(nd) = data.nodes.iter().find(|x| x.id == id) else {
                    before.push(format!("missing node {id}"));
                    continue;
                };
                let lb = j.get("labelBBox");
                let fields = [
                    (
                        "parentId",
                        show(j.get("parentId")),
                        nd.parent_id.clone().unwrap_or("-".into()),
                    ),
                    (
                        "shape",
                        show(j.get("shape")),
                        nd.shape.clone().unwrap_or("-".into()),
                    ),
                    ("padding", show(j.get("padding")), num(nd.padding)),
                    (
                        "dir",
                        show(j.get("dir")),
                        nd.dir.clone().unwrap_or("-".into()),
                    ),
                    (
                        "bbw",
                        show(lb.and_then(|l| l.get("width"))),
                        num(nd.label_bbox.map(|s| s.width)),
                    ),
                    (
                        "bbh",
                        show(lb.and_then(|l| l.get("height"))),
                        num(nd.label_bbox.map(|s| s.height)),
                    ),
                ];
                for (k, m, o) in fields {
                    if m != o {
                        before.push(format!("{id}.{k}: {m} vs {o}"));
                    }
                }
                if !nd.is_group {
                    for (k, o) in [("width", 0), ("height", 1)] {
                        let m = show(j.get(k));
                        let o = num(if o == 0 { nd.width } else { nd.height });
                        if m != o {
                            before.push(format!("{id}.{k}: {m} vs {o}"));
                        }
                    }
                }
            }
            let be = b.get("edges").map(Json::as_arr).unwrap_or(&[]);
            if be.len() != data.edges.len() {
                before.push(format!("edge count {} vs {}", be.len(), data.edges.len()));
            }
            for (j, e) in be.iter().zip(&data.edges) {
                let fields = [
                    ("id", show(j.get("id")), e.id.clone()),
                    (
                        "start",
                        show(j.get("start")),
                        e.start.clone().unwrap_or_default(),
                    ),
                    ("end", show(j.get("end")), e.end.clone().unwrap_or_default()),
                    (
                        "label",
                        show(j.get("label")),
                        e.label.clone().unwrap_or_default(),
                    ),
                    ("width", show(j.get("width")), num(e.width)),
                    ("height", show(j.get("height")), num(e.height)),
                    (
                        "ats",
                        show(j.get("arrowTypeStart")),
                        e.arrow_type_start.clone().unwrap_or_default(),
                    ),
                    (
                        "ate",
                        show(j.get("arrowTypeEnd")),
                        e.arrow_type_end.clone().unwrap_or_default(),
                    ),
                ];
                for (k, m, o) in fields {
                    if m != o {
                        before.push(format!("{}.{k}: {m} vs {o}", e.id));
                    }
                }
            }
            for j in a.get("nodes").map(Json::as_arr).unwrap_or(&[]) {
                let id = show(j.get("id"));
                let Some(nd) = data.nodes.iter().find(|x| x.id == id) else {
                    continue;
                };
                for (k, o) in [
                    ("x", nd.x),
                    ("y", nd.y),
                    ("width", nd.width),
                    ("height", nd.height),
                ] {
                    if show(j.get(k)) != num(o) {
                        after.push(format!("{id}.{k}: {} vs {}", show(j.get(k)), num(o)));
                    }
                }
            }
            for (j, e) in a
                .get("edges")
                .map(Json::as_arr)
                .unwrap_or(&[])
                .iter()
                .zip(&data.edges)
            {
                let pts = |v: Option<&Json>| {
                    v.map(|p| {
                        p.as_arr()
                            .iter()
                            .map(|q| format!("{},{}", show(q.get("x")), show(q.get("y"))))
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default()
                };
                let mine = e
                    .points
                    .as_ref()
                    .map(|p| {
                        p.iter()
                            .map(|q| format!("{},{}", num(Some(q.x)), num(Some(q.y))))
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                if pts(j.get("points")) != mine {
                    after.push(format!(
                        "{}.points: {} vs {}",
                        e.id,
                        pts(j.get("points")),
                        mine
                    ));
                }
                for (k, o) in [("x", e.x), ("y", e.y)] {
                    if show(j.get(k)) != num(o) {
                        after.push(format!("{}.{k}: {} vs {}", e.id, show(j.get(k)), num(o)));
                    }
                }
            }
            same_before += usize::from(before.is_empty());
            same_after += usize::from(after.is_empty());
            if !before.is_empty() || !after.is_empty() {
                println!("er-{n}: {} before, {} after", before.len(), after.len());
                for d in before.iter().take(6) {
                    println!("  B {d}");
                }
                for d in after.iter().take(3) {
                    println!("  A {d}");
                }
            }
        }
        println!("before identical {same_before}/{total}, after identical {same_after}/{total}");
    }
}
