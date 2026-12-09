//! Step oracle: `GRID_REC=/path/rec.json cargo test --lib grid::tests --
//! --nocapture` replays the `runGridLayoutCore` and `routeGridEdges` calls
//! Mermaid made (recorded by `tools/conformance/grid/record.js`) and
//! compares each phase with them.

use super::layout_core::GridLayoutResult;
use super::types::*;
use crate::config::Value;
use crate::elk::json::Json;
use crate::elk::mermaid::{Edge, LayoutData, Node, Size, P};

pub(crate) fn value_from(j: &Json) -> Value {
    match j {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Num(n) => Value::Num(*n),
        Json::Str(s) => Value::Str(s.clone()),
        Json::Arr(a) => Value::List(a.iter().map(value_from).collect()),
        Json::Obj(m) => {
            if let Some(n) = j.get("$num").and_then(Json::as_str) {
                return Value::Num(n.parse().unwrap_or(f64::NAN));
            }
            Value::Map(m.iter().map(|(k, v)| (k.clone(), value_from(v))).collect())
        }
    }
}

fn num(j: &Json, key: &str) -> Option<f64> {
    match j.get(key)? {
        Json::Num(n) => Some(*n),
        Json::Obj(_) => j.get(key)?.get("$num")?.as_str()?.parse().ok(),
        _ => None,
    }
}

fn string(j: &Json, key: &str) -> Option<String> {
    j.get(key).and_then(Json::as_str).map(str::to_string)
}

fn ltrb(j: Option<&Json>) -> Option<Ltrb> {
    let j = j?;
    Some(Ltrb {
        left: num(j, "left")?,
        right: num(j, "right")?,
        top: num(j, "top")?,
        bottom: num(j, "bottom")?,
    })
}

pub(crate) fn points_from(j: Option<&Json>) -> Option<Vec<P>> {
    let j = j?;
    if !matches!(j, Json::Arr(_)) {
        return None;
    }
    Some(
        j.as_arr()
            .iter()
            .map(|p| {
                P::new(
                    num(p, "x").unwrap_or(f64::NAN),
                    num(p, "y").unwrap_or(f64::NAN),
                )
            })
            .collect(),
    )
}

/// A recorded `LayoutData` (`__gdata`).
pub(crate) fn data_from(j: &Json) -> LayoutData {
    let nodes = j
        .get("nodes")
        .unwrap()
        .as_arr()
        .iter()
        .map(|n| Node {
            id: string(n, "id").unwrap(),
            parent_id: string(n, "parentId"),
            is_group: n.get("isGroup").and_then(Json::as_bool).unwrap_or(false),
            shape: string(n, "shape"),
            label: string(n, "label"),
            padding: num(n, "padding"),
            label_bbox: n.get("labelBBox").map(|b| Size {
                width: num(b, "width").unwrap_or(0.0),
                height: num(b, "height").unwrap_or(0.0),
            }),
            width: num(n, "width"),
            height: num(n, "height"),
            x: num(n, "x"),
            y: num(n, "y"),
            grid: n
                .get("metadata")
                .map(|m| GridItemMeta::from_value(&value_from(m)))
                .unwrap_or_default(),
            placement_id: string(n, "placementId"),
            is_edge_label: n
                .get("isEdgeLabel")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            group_title_rect: ltrb(n.get("groupTitleRect")),
            ..Node::default()
        })
        .collect();
    let edges = j
        .get("edges")
        .unwrap()
        .as_arr()
        .iter()
        .map(|e| Edge {
            id: string(e, "id").unwrap(),
            start: string(e, "start"),
            end: string(e, "end"),
            label: string(e, "label"),
            label_node_id: string(e, "labelNodeId"),
            arrow_type_start: string(e, "arrowTypeStart"),
            arrow_type_end: string(e, "arrowTypeEnd"),
            points: points_from(e.get("points")),
            curve: string(e, "curve"),
            corner_radius: num(e, "cornerRadius"),
            ..Edge::default()
        })
        .collect();
    LayoutData {
        nodes,
        edges,
        direction: string(j, "direction"),
        grid: j.get("config").and_then(|c| c.get("grid")).map(value_from),
        ..LayoutData::default()
    }
}

fn close(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a == b || (a - b).abs() < 1e-9,
        (None, None) => true,
        _ => false,
    }
}

fn map_entries<'a>(j: &'a Json) -> Vec<(&'a Json, &'a Json)> {
    j.get("$map")
        .map(|m| {
            m.as_arr()
                .iter()
                .map(|kv| (&kv.as_arr()[0], &kv.as_arr()[1]))
                .collect()
        })
        .unwrap_or_default()
}

fn cid_name(data: &LayoutData, c: Cid) -> &str {
    data.nodes
        .get(c)
        .map_or(ROOT_CONTAINER_ID, |n| n.id.as_str())
}

/// Compares the placement phases with the recorded routing input.
fn compare_placement(
    data: &LayoutData,
    result: &GridLayoutResult,
    expected: &Json,
    diffs: &mut Vec<String>,
) {
    let layout = expected.get("layout").unwrap();
    let theirs = data_from(layout);
    for (a, b) in data.nodes.iter().zip(&theirs.nodes) {
        if a.id != b.id {
            diffs.push(format!("node {} vs {}", a.id, b.id));
            continue;
        }
        if !close(a.x, b.x)
            || !close(a.y, b.y)
            || !close(a.width, b.width)
            || !close(a.height, b.height)
        {
            diffs.push(format!(
                "{}: {:?},{:?} {:?}x{:?} vs {:?},{:?} {:?}x{:?}",
                a.id, a.x, a.y, a.width, a.height, b.x, b.y, b.width, b.height
            ));
        }
        if a.group_title_rect != b.group_title_rect {
            diffs.push(format!(
                "{}: title {:?} vs {:?}",
                a.id, a.group_title_rect, b.group_title_rect
            ));
        }
    }
    let r = expected.get("result").unwrap();
    let containers = map_entries(r.get("containers").unwrap());
    let ours: Vec<&GridContainerLayoutMeta> = result
        .container_order
        .iter()
        .map(|&c| result.containers[c].as_ref().unwrap())
        .collect();
    if containers.len() != ours.len() {
        diffs.push(format!("{} containers vs {}", ours.len(), containers.len()));
    }
    for ((k, v), c) in containers.iter().zip(&ours) {
        let name = cid_name(data, c.id);
        if k.as_str() != Some(name) {
            diffs.push(format!("container {name} vs {k:?}"));
            continue;
        }
        let f = |key: &str| num(v, key);
        let fields = [
            ("left", c.left),
            ("top", c.top),
            ("width", c.width),
            ("height", c.height),
            ("contentLeft", c.content_left),
            ("contentTop", c.content_top),
            ("contentRight", c.content_right),
            ("contentBottom", c.content_bottom),
        ];
        for (key, ours) in fields {
            if !close(Some(ours), f(key)) {
                diffs.push(format!("container {name}.{key}: {ours} vs {:?}", f(key)));
            }
        }
        for (key, ours) in [
            ("verticalCorridors", &c.vertical_corridors),
            ("horizontalCorridors", &c.horizontal_corridors),
        ] {
            let theirs: Vec<f64> = v
                .get(key)
                .unwrap()
                .as_arr()
                .iter()
                .map(|x| x.as_f64().unwrap())
                .collect();
            if *ours != theirs {
                diffs.push(format!("container {name}.{key}: {ours:?} vs {theirs:?}"));
            }
        }
    }
    let items = map_entries(r.get("itemMeta").unwrap());
    if items.len() != result.item_order.len() {
        diffs.push(format!(
            "{} items vs {}",
            result.item_order.len(),
            items.len()
        ));
    }
    for ((k, v), &i) in items.iter().zip(&result.item_order) {
        let m = result.item_meta[i].as_ref().unwrap();
        let name = &data.nodes[i].id;
        if k.as_str() != Some(name) {
            diffs.push(format!("item {name} vs {k:?}"));
            continue;
        }
        if v.get("containerId").and_then(Json::as_str) != Some(cid_name(data, m.container)) {
            diffs.push(format!("item {name}: container"));
        }
        let fields = [
            ("row", m.row as f64),
            ("column", m.column as f64),
            ("cellLeft", m.cell_left),
            ("cellTop", m.cell_top),
            ("cellWidth", m.cell_width),
            ("cellHeight", m.cell_height),
            ("leftCorridorX", m.left_corridor_x),
            ("rightCorridorX", m.right_corridor_x),
            ("topCorridorY", m.top_corridor_y),
            ("bottomCorridorY", m.bottom_corridor_y),
        ];
        for (key, ours) in fields {
            if !close(Some(ours), num(v, key)) {
                diffs.push(format!("item {name}.{key}: {ours} vs {:?}", num(v, key)));
            }
        }
    }
}

fn records() -> Option<Json> {
    let path = std::env::var("GRID_REC").ok()?;
    Some(Json::parse(&std::fs::read_to_string(path).unwrap()).unwrap())
}

#[test]
fn grid_placement_matches_mermaid() {
    let Some(rec) = records() else {
        return;
    };
    let (mut ok, mut total) = (0, 0);
    for case in rec.as_arr() {
        let file = case.get("file").and_then(Json::as_str).unwrap();
        let calls = case.get("calls").unwrap().as_arr();
        let core = calls
            .iter()
            .find(|c| c.get("kind").and_then(Json::as_str) == Some("core"));
        let route = calls
            .iter()
            .find(|c| c.get("kind").and_then(Json::as_str) == Some("route"));
        let (Some(core), Some(route)) = (core, route) else {
            continue;
        };
        total += 1;
        let mut data = data_from(core.get("input").unwrap());
        let mut diffs = Vec::new();
        match super::layout_grid(&mut data) {
            Ok(result) => {
                compare_placement(&data, &result, route.get("input").unwrap(), &mut diffs)
            }
            Err(e) => diffs.push(format!("error {e}")),
        }
        if diffs.is_empty() {
            ok += 1;
        } else {
            println!("{file}: {} differences", diffs.len());
            for d in diffs.iter().take(6) {
                println!("    {d}");
            }
        }
    }
    println!("grid placement: {ok}/{total} match");
}

/// Replays `positionGridEdgeLabels` on the recorded routes.
#[test]
fn grid_edge_labels_match_mermaid() {
    let Some(rec) = records() else {
        return;
    };
    let (mut ok, mut total) = (0, 0);
    for case in rec.as_arr() {
        let file = case.get("file").and_then(Json::as_str).unwrap();
        let calls = case.get("calls").unwrap().as_arr();
        let core = calls
            .iter()
            .find(|c| c.get("kind").and_then(Json::as_str) == Some("core"));
        let route = calls
            .iter()
            .find(|c| c.get("kind").and_then(Json::as_str) == Some("route"));
        let (Some(core), Some(route)) = (core, route) else {
            continue;
        };
        let Some(output) = route.get("output") else {
            continue;
        };
        total += 1;
        let mut data = data_from(output.get("layout").unwrap());
        let theirs = data_from(core.get("output").unwrap());
        let mut diffs = Vec::new();
        if let Err(e) = super::edge_labels::position_grid_edge_labels(&mut data) {
            diffs.push(format!("error {e}"));
        }
        for (a, b) in data.nodes.iter().zip(&theirs.nodes) {
            if !close(a.x, b.x) || !close(a.y, b.y) {
                diffs.push(format!(
                    "{}: {:?},{:?} vs {:?},{:?}",
                    a.id, a.x, a.y, b.x, b.y
                ));
            }
        }
        for (a, b) in data.edges.iter().zip(&theirs.edges) {
            let same = match (&a.points, &b.points) {
                (Some(p), Some(q)) => {
                    p.len() == q.len()
                        && p.iter().zip(q).all(|(p, q)| {
                            close(Some(p.x), Some(q.x)) && close(Some(p.y), Some(q.y))
                        })
                }
                (None, None) => true,
                _ => false,
            };
            if !same {
                diffs.push(format!("{}: {:?} vs {:?}", a.id, a.points, b.points));
            }
        }
        if diffs.is_empty() {
            ok += 1;
        } else {
            println!("{file}: {} differences", diffs.len());
            for d in diffs.iter().take(6) {
                println!("    {d}");
            }
        }
    }
    println!("grid edge labels: {ok}/{total} match");
}
