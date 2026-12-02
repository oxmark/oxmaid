//! ELK JSON input graphs (tests only): `org.eclipse.elk.graph.json.JsonImporter`
//! turning ELK JSON into an [`ElkGraph`], with layout option ids and values
//! resolved like `LayoutMetaDataService.getOptionDataBySuffix` and
//! `LayoutOptionData.parseValue` do in elkjs.
//!
//! The element indices follow [`ElkIds::from_json`]: nodes in pre-order (root
//! first), node labels then each port and its labels as the pre-order meets
//! them, edges in declaration order per node in pre-order, and edge labels
//! after all node and port labels.
//!
//! Option values are parsed by the type of the option: the candidates a value
//! string can stand for (boolean, number, enum constant, enum set, padding,
//! vector, string) are tried in this order against the property's typed
//! reader, so each option gets the reading its Java type allows.

use super::graph::*;
use super::json::Json;
use super::layered::props::{key_by_id, Key, PropValue, Props};
use super::layered::state::{ElkIds, LoadCx};
use super::math::KVector;

/// Builds the [`ElkGraph`] of an ELK JSON graph (`JsonImporter.transform`).
pub(crate) fn import(root: &Json) -> Result<ElkGraph, String> {
    let mut g = ElkGraph::default();
    let mut edges_json: Vec<(ElkIndex, &Json)> = Vec::new();
    transform_node(root, None, &mut g, &mut edges_json)?;
    // Edges after all nodes, as `transformEdges` does, then their labels.
    let mut edge_labels: Vec<(ElkIndex, &Json)> = Vec::new();
    for (container, ej) in edges_json {
        let e = g.edges.len() as ElkIndex;
        let mut edge = ElkEdge {
            id: id_of(ej),
            container: Some(container),
            ..ElkEdge::default()
        };
        for (key, list) in [
            ("sources", &mut edge.sources),
            ("targets", &mut edge.targets),
        ] {
            for s in ej.get(key).map(Json::as_arr).unwrap_or(&[]) {
                let sid = id_value(s);
                let shape = if let Some(n) = g.find_node(&sid) {
                    Connectable::Node(n)
                } else if let Some(p) = g.find_port(&sid) {
                    Connectable::Port(p)
                } else {
                    return Err(format!("Referenced shape does not exist: {sid}"));
                };
                list.push(shape);
            }
        }
        if edge.sources.is_empty() || edge.targets.is_empty() {
            return Err(format!(
                "An edge must have at least one source and one target (edge id: '{}').",
                edge.id
            ));
        }
        if ej.get("sections").is_some() {
            return Err("edge sections in the input are not supported".into());
        }
        transform_properties(ej, &mut edge.props);
        g.edges.push(edge);
        g.nodes[container as usize].edges.push(e);
        for l in ej.get("labels").map(Json::as_arr).unwrap_or(&[]) {
            edge_labels.push((e, l));
        }
        update_containment(&mut g, e);
    }
    for (e, lj) in edge_labels {
        let l = new_label(&mut g, LabelOwner::Edge(e), lj);
        g.edges[e as usize].labels.push(l);
    }
    Ok(g)
}

fn id_value(j: &Json) -> String {
    match j {
        Json::Str(s) => s.clone(),
        Json::Num(n) => format!("{n}"),
        _ => String::new(),
    }
}

fn id_of(j: &Json) -> String {
    j.get("id").map(id_value).unwrap_or_default()
}

fn transform_node<'a>(
    j: &'a Json,
    parent: Option<ElkIndex>,
    g: &mut ElkGraph,
    edges: &mut Vec<(ElkIndex, &'a Json)>,
) -> Result<ElkIndex, String> {
    let n = g.nodes.len() as ElkIndex;
    let mut node = ElkNode {
        id: id_of(j),
        parent,
        ..ElkNode::default()
    };
    transform_properties(j, &mut node.props);
    if j.get("individualSpacings").is_some() {
        return Err("individualSpacings are not supported".into());
    }
    let (x, y, w, h) = shape_layout(j);
    node.x = x;
    node.y = y;
    node.width = w;
    node.height = h;
    g.nodes.push(node);
    if let Some(p) = parent {
        g.nodes[p as usize].children.push(n);
    }
    for lj in j.get("labels").map(Json::as_arr).unwrap_or(&[]) {
        let l = new_label(g, LabelOwner::Node(n), lj);
        g.nodes[n as usize].labels.push(l);
    }
    for pj in j.get("ports").map(Json::as_arr).unwrap_or(&[]) {
        let p = g.ports.len() as ElkIndex;
        let mut port = ElkPort {
            id: id_of(pj),
            parent: n,
            ..ElkPort::default()
        };
        transform_properties(pj, &mut port.props);
        let (x, y, w, h) = shape_layout(pj);
        port.x = x;
        port.y = y;
        port.width = w;
        port.height = h;
        g.ports.push(port);
        g.nodes[n as usize].ports.push(p);
        for lj in pj.get("labels").map(Json::as_arr).unwrap_or(&[]) {
            let l = new_label(g, LabelOwner::Port(p), lj);
            g.ports[p as usize].labels.push(l);
        }
    }
    for ej in j.get("edges").map(Json::as_arr).unwrap_or(&[]) {
        if ej.get("sources").is_none() && ej.get("targets").is_none() {
            return Err("primitive edges (source/target) are not supported".into());
        }
        edges.push((n, ej));
    }
    for c in j.get("children").map(Json::as_arr).unwrap_or(&[]) {
        transform_node(c, Some(n), g, edges)?;
    }
    Ok(n)
}

fn new_label(g: &mut ElkGraph, owner: LabelOwner, j: &Json) -> ElkIndex {
    let mut label = ElkLabel {
        id: j.get("id").map(id_value).unwrap_or_default(),
        owner,
        text: j
            .get("text")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string(),
        labels: Vec::new(),
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
        props: Props::default(),
    };
    transform_properties(j, &mut label.props);
    let (x, y, w, h) = shape_layout(j);
    label.x = x;
    label.y = y;
    label.width = w;
    label.height = h;
    g.labels.push(label);
    g.labels.len() as ElkIndex - 1
}

/// `transformShapeLayout`: missing or non-finite values are 0.
fn shape_layout(j: &Json) -> (f64, f64, f64, f64) {
    let v = |k: &str| {
        j.get(k)
            .and_then(Json::as_f64)
            .filter(|d| d.is_finite())
            .unwrap_or(0.0)
    };
    (v("x"), v("y"), v("width"), v("height"))
}

/// `ElkGraphUtil.updateContainment`: moves the edge into its best containment.
fn update_containment(g: &mut ElkGraph, e: ElkIndex) {
    let best = find_best_edge_containment(g, e);
    let old = g.edges[e as usize].container;
    if best == old {
        return;
    }
    if let Some(o) = old {
        g.nodes[o as usize].edges.retain(|&x| x != e);
    }
    g.edges[e as usize].container = best;
    if let Some(b) = best {
        g.nodes[b as usize].edges.push(e);
    }
}

fn shape_node(g: &ElkGraph, c: Connectable) -> ElkIndex {
    match c {
        Connectable::Node(n) => n,
        Connectable::Port(p) => g.ports[p as usize].parent,
    }
}

fn is_descendant(g: &ElkGraph, child: ElkIndex, ancestor: ElkIndex) -> bool {
    let mut current = child;
    while let Some(p) = g.nodes[current as usize].parent {
        current = p;
        if current == ancestor {
            return true;
        }
    }
    false
}

/// `ElkGraphUtil.findBestEdgeContainment`.
fn find_best_edge_containment(g: &ElkGraph, e: ElkIndex) -> Option<ElkIndex> {
    let edge = &g.edges[e as usize];
    let parent = |n: ElkIndex| g.nodes[n as usize].parent;
    if edge.sources.len() + edge.targets.len() == 1 {
        let c = edge.sources.first().or(edge.targets.first()).copied()?;
        return parent(shape_node(g, c));
    }
    if edge.sources.len() == 1 && edge.targets.len() == 1 {
        let s = shape_node(g, edge.sources[0]);
        let t = shape_node(g, edge.targets[0]);
        if parent(s) == parent(t) {
            return parent(s);
        } else if Some(s) == parent(t) {
            return Some(s);
        } else if Some(t) == parent(s) {
            return Some(t);
        }
    }
    let mut shapes = edge.sources.iter().chain(edge.targets.iter());
    let mut common = shape_node(g, *shapes.next()?);
    for &c in shapes {
        let n = shape_node(g, c);
        if n != common && !is_descendant(g, n, common) {
            if parent(n) == parent(common) {
                common = parent(n)?;
            } else {
                common = lowest_common_ancestor(g, common, n)?;
            }
        }
    }
    Some(common)
}

fn lowest_common_ancestor(g: &ElkGraph, a: ElkIndex, b: ElkIndex) -> Option<ElkIndex> {
    let chain = |mut n: ElkIndex| {
        let mut v = vec![n];
        while let Some(p) = g.nodes[n as usize].parent {
            v.push(p);
            n = p;
        }
        v
    };
    let (ca, cb) = (chain(a), chain(b));
    let mut common = None;
    for (x, y) in ca.iter().rev().zip(cb.iter().rev()) {
        if x == y {
            common = Some(*x);
        } else {
            break;
        }
    }
    common
}

/// `transformProperties`: the `layoutOptions` (or legacy `properties`) object.
fn transform_properties(j: &Json, props: &mut Props) {
    let opts = j.opt("layoutOptions").or_else(|| j.opt("properties"));
    for (k, v) in opts.map(Json::as_obj).unwrap_or(&[]) {
        let value = match v {
            Json::Str(s) => s.clone(),
            Json::Bool(b) => b.to_string(),
            Json::Num(n) => number_string(*n),
            Json::Null => continue,
            other => other.to_string(),
        };
        set_option(props, k, &value);
    }
}

/// A JSON number as JavaScript's `String(n)` writes it.
fn number_string(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// `setOption`: resolves the option by suffix and stores the parsed value.
pub(crate) fn set_option(props: &mut Props, id: &str, value: &str) {
    let Some(key) = option_by_suffix(id) else {
        return;
    };
    if let Some(v) = parse_value(key, value) {
        props.set_boxed(key, v);
    }
}

/// The ids of all layout options (`LayoutMetaDataService`'s option map):
/// the declared properties whose id is a public layout option id.
fn option_keys() -> Vec<Key> {
    super::layered::props::keys::KEYS
        .iter()
        .chain(super::layered::extra_keys().iter().flat_map(|ks| ks.iter()))
        .copied()
        .filter(|k| k.0.id.starts_with("org.eclipse.elk."))
        .collect()
}

/// `LayoutMetaDataService.getOptionDataBySuffix` (without legacy ids).
pub(crate) fn option_by_suffix(suffix: &str) -> Option<Key> {
    if suffix.is_empty() {
        return None;
    }
    if let Some(k) = key_by_id(suffix).filter(|k| k.0.id.starts_with("org.eclipse.elk.")) {
        return Some(k);
    }
    let mut data = None;
    for k in option_keys() {
        let id = k.0.id;
        if id.ends_with(suffix)
            && (suffix.len() == id.len() || id.as_bytes()[id.len() - suffix.len() - 1] == b'.')
        {
            if data.is_some() {
                // The suffix is not unique.
                return None;
            }
            data = Some(k);
        }
    }
    data
}

/// `LayoutOptionData.parseValue`: tries each reading of the value string the
/// option's type may accept.
fn parse_value(key: Key, s: &str) -> Option<Box<dyn PropValue>> {
    if s == "null" {
        return None;
    }
    let cx = LoadCx {
        elk: ElkIds::default(),
        unknown: Default::default(),
    };
    let mut candidates = Vec::new();
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false") {
        candidates.push(Json::Bool(s.eq_ignore_ascii_case("true")));
    }
    if let Ok(n) = s.trim().parse::<f64>() {
        candidates.push(Json::Num(n));
    }
    candidates.push(Json::Str(s.to_string()));
    // EnumSet: "[a, b c]".
    let parts: Vec<Json> = s
        .split(|c: char| c == '[' || c == ']' || c == ',' || c.is_whitespace())
        .filter(|p| !p.trim().is_empty())
        .map(|p| Json::Str(p.to_string()))
        .collect();
    candidates.push(Json::Obj(vec![("set".into(), Json::Arr(parts))]));
    if let Some(p) = parse_spacing(s) {
        candidates.push(Json::Obj(vec![(
            "pad".into(),
            Json::Arr(vec![
                Json::Num(p[0]),
                Json::Num(p[1]),
                Json::Num(p[2]),
                Json::Num(p[3]),
            ]),
        )]));
    }
    if let Some(v) = parse_vector(s) {
        candidates.push(Json::Obj(vec![(
            "vec".into(),
            Json::Arr(vec![Json::Num(v.x), Json::Num(v.y)]),
        )]));
    }
    candidates.push(Json::Obj(vec![("str".into(), Json::Str(s.to_string()))]));
    candidates
        .iter()
        .find_map(|c| (key.0.from_json)(c, &cx).ok())
}

fn trim_delims<'a>(s: &'a str, open: &str, close: &str) -> &'a str {
    s.trim_start_matches(|c: char| open.contains(c))
        .trim_end_matches(|c: char| close.contains(c))
}

/// `Spacing.parse`: `[top=1,left=2,bottom=3,right=4]`, as [top, right, bottom, left].
fn parse_spacing(s: &str) -> Option<[f64; 4]> {
    let body = trim_delims(s, "([{\"' \t\r\n", ")]}\"' \t\r\n");
    if body.is_empty() || !body.contains('=') {
        return None;
    }
    let mut v = [0.0; 4];
    for token in body.split([',', ';']) {
        let (k, val) = token.split_once('=')?;
        let val: f64 = val.trim().parse().ok()?;
        match k.trim() {
            "top" => v[0] = val,
            "right" => v[1] = val,
            "bottom" => v[2] = val,
            "left" => v[3] = val,
            _ => {}
        }
    }
    Some(v)
}

/// `KVector.parse`: `(x, y)`.
fn parse_vector(s: &str) -> Option<KVector> {
    let body = trim_delims(s, "([{\"' \t\r\n", ")]}\"' \t\r\n");
    let tokens: Vec<&str> = body.split([',', ';', '\r', '\n']).collect();
    if tokens.len() != 2 {
        return None;
    }
    Some(KVector::new(
        tokens[0].trim().parse().ok()?,
        tokens[1].trim().parse().ok()?,
    ))
}
