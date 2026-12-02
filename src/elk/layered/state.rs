//! The step oracle's canonical graph state (tests only).
//!
//! `tools/elk-oracle` runs ELK Java with a test controller and writes the whole
//! LGraph hierarchy before every layered processor. This module reads such a
//! state into an [`Arena`], writes an arena back in the same format, and
//! compares two states, so each processor can be checked in isolation:
//! load the state before it, run it, compare with the state after it.
//!
//! Element names are canonical: graphs `g`, layers `y`, nodes `n`, ports `p`,
//! edges `e` and labels `l`, numbered per kind in traversal order (graph:
//! layerless nodes, then layers and their nodes; node: labels, then ports with
//! their labels, outgoing and incoming edges, then the nested graph). Elements
//! only reachable through properties get the next numbers as the
//! serialization meets them.

use std::collections::{HashMap, HashSet, VecDeque};

use super::graph::*;
use super::options::{EnumSet, JavaEnum, NodeType, PortSide};
#[allow(unused_imports)]
use super::props::KeyInfo;
use super::props::{key_by_id, Key, Origin, Props};
use crate::elk::json::Json;
use crate::elk::math::{KVector, Spacing};
use crate::elk::random::JavaRandom;

/// Resolves names while loading a state.
pub(crate) struct LoadCx {
    /// Input graph identifiers: (kind, identifier) to [`ElkGraph`](crate::elk::graph::ElkGraph) index.
    pub elk: ElkIds,
    /// Property ids of the state that no Rust property declares.
    pub unknown: std::cell::RefCell<HashSet<String>>,
}

/// Names elements while dumping a state.
pub(crate) struct DumpCx {
    names: std::cell::RefCell<Namer>,
    pub elk: ElkIds,
    /// The next `objid` of serialized `org.eclipse.elk.alg.*` objects (the
    /// Java dump numbers them once per state, in serialization order).
    objs: std::cell::Cell<u32>,
    /// Opaque values: loaded `objid` to dumped `objid`.
    opaque_objs: std::cell::RefCell<HashMap<i64, u32>>,
}

/// The identifiers of an ELK JSON input graph, indexed like the importer
/// builds its [`ElkGraph`](crate::elk::graph::ElkGraph): nodes in pre-order
/// (root first), ports and labels in the order the pre-order meets them
/// (node labels, then each port and its labels), edges per node in pre-order,
/// and edge labels after all node and port labels, in edge order.
#[derive(Clone, Debug, Default)]
pub(crate) struct ElkIds {
    pub nodes: Vec<String>,
    pub ports: Vec<String>,
    pub edges: Vec<String>,
    /// `owner#index` for each label.
    pub labels: Vec<String>,
}

impl ElkIds {
    /// Reads the identifiers of an ELK JSON graph.
    pub fn from_json(root: &Json) -> ElkIds {
        fn id_of(j: &Json) -> String {
            match j.get("id") {
                Some(Json::Str(s)) => s.clone(),
                Some(Json::Num(n)) => format!("{n}"),
                _ => String::new(),
            }
        }
        fn node(j: &Json, ids: &mut ElkIds, edges: &mut Vec<Json>) {
            let id = id_of(j);
            ids.nodes.push(id.clone());
            for (i, _) in j
                .get("labels")
                .map(Json::as_arr)
                .unwrap_or(&[])
                .iter()
                .enumerate()
            {
                ids.labels.push(format!("{id}#{i}"));
            }
            for p in j.get("ports").map(Json::as_arr).unwrap_or(&[]) {
                let pid = id_of(p);
                ids.ports.push(pid.clone());
                for (i, _) in p
                    .get("labels")
                    .map(Json::as_arr)
                    .unwrap_or(&[])
                    .iter()
                    .enumerate()
                {
                    ids.labels.push(format!("{pid}#{i}"));
                }
            }
            for e in j.get("edges").map(Json::as_arr).unwrap_or(&[]) {
                edges.push(e.clone());
            }
            for c in j.get("children").map(Json::as_arr).unwrap_or(&[]) {
                node(c, ids, edges);
            }
        }
        let mut ids = ElkIds::default();
        let mut edges = Vec::new();
        node(root, &mut ids, &mut edges);
        for e in &edges {
            let eid = id_of(e);
            ids.edges.push(eid.clone());
            for (i, _) in e
                .get("labels")
                .map(Json::as_arr)
                .unwrap_or(&[])
                .iter()
                .enumerate()
            {
                ids.labels.push(format!("{eid}#{i}"));
            }
        }
        ids
    }

    fn index(list: &[String], id: &str) -> Result<u32, String> {
        list.iter()
            .position(|x| x == id)
            .map(|i| i as u32)
            .ok_or_else(|| format!("unknown ELK id {id}"))
    }
}

/// A property value's JSON form in the step oracle.
pub(crate) trait JsonValue: Sized {
    fn from_json(j: &Json, cx: &LoadCx) -> Result<Self, String>;
    fn to_json(&self, cx: &DumpCx) -> Json;
}

fn num(j: &Json) -> Result<f64, String> {
    j.as_f64()
        .ok_or_else(|| format!("expected a number, got {j}"))
}

fn obj1<'a>(j: &'a Json, key: &str) -> Result<&'a Json, String> {
    j.get(key)
        .ok_or_else(|| format!("expected {{\"{key}\": ...}}, got {j}"))
}

fn wrap(key: &str, v: Json) -> Json {
    Json::Obj(vec![(key.to_string(), v)])
}

impl JsonValue for bool {
    fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
        j.as_bool()
            .ok_or_else(|| format!("expected a boolean, got {j}"))
    }
    fn to_json(&self, _: &DumpCx) -> Json {
        Json::Bool(*self)
    }
}

impl JsonValue for i32 {
    fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
        num(j).map(|v| v as i32)
    }
    fn to_json(&self, _: &DumpCx) -> Json {
        Json::Num(*self as f64)
    }
}

impl JsonValue for f64 {
    fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
        num(j)
    }
    fn to_json(&self, _: &DumpCx) -> Json {
        Json::Num(*self)
    }
}

impl JsonValue for String {
    fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
        obj1(j, "str")?
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "expected a string".into())
    }
    fn to_json(&self, _: &DumpCx) -> Json {
        wrap("str", Json::Str(self.clone()))
    }
}

impl<T: JsonValue> JsonValue for Option<T> {
    fn from_json(j: &Json, cx: &LoadCx) -> Result<Self, String> {
        match j {
            Json::Null => Ok(None),
            _ => T::from_json(j, cx).map(Some),
        }
    }
    fn to_json(&self, cx: &DumpCx) -> Json {
        match self {
            None => Json::Null,
            Some(v) => v.to_json(cx),
        }
    }
}

macro_rules! enum_json {
    ($($t:ty),*) => {$(
        impl JsonValue for $t {
            fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
                let s = j.as_str().ok_or_else(|| format!("expected an enum constant, got {j}"))?;
                <$t as JavaEnum>::from_name(s).ok_or_else(|| format!("unknown {} {s}", stringify!($t)))
            }
            fn to_json(&self, _: &DumpCx) -> Json {
                Json::Str(self.name().to_string())
            }
        }
        impl JsonValue for EnumSet<$t> {
            fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
                let mut s = EnumSet::none();
                for v in obj1(j, "set")?.as_arr() {
                    let name = v.as_str().ok_or("expected an enum constant")?;
                    s.insert(<$t as JavaEnum>::from_name(name).ok_or_else(|| format!("unknown {name}"))?);
                }
                Ok(s)
            }
            fn to_json(&self, _: &DumpCx) -> Json {
                wrap("set", Json::Arr(self.iter().map(|v| Json::Str(v.name().to_string())).collect()))
            }
        }
    )*};
}

mod enum_impls {
    use super::*;
    use crate::elk::layered::options::*;
    enum_json!(
        Direction,
        PortSide,
        NodeType,
        PortConstraints,
        HierarchyHandling,
        LayerConstraint,
        InLayerConstraint,
        EdgeConstraint,
        LabelSide,
        EdgeLabelPlacement,
        NodeLabelPlacement,
        SizeConstraint,
        SizeOptions,
        PortLabelPlacement,
        ContentAlignment,
        GraphProperties,
        CycleBreakingStrategy,
        LayeringStrategy,
        NodePlacementStrategy,
        FixedAlignment,
        NodeFlexibility,
        OrderingStrategy,
        GreedySwitchType,
        SelfLoopDistributionStrategy,
        EdgeLabelSideSelection,
        PortAlignment,
        PortType,
        EdgeRouting,
        Alignment,
        CrossingMinimizationStrategy,
        GroupOrderStrategy,
        InteractiveReferencePoint,
        PortSortingStrategy,
        SelfLoopOrderingStrategy,
        EdgeStraighteningStrategy,
        WrappingStrategy,
        CenterEdgeLabelPlacementStrategy,
        NodePromotionStrategy,
        LongEdgeOrderingStrategy,
        GraphCompactionStrategy,
        DirectionCongruency,
        SplineRoutingMode,
        EdgeType,
        ComponentOrderingStrategy,
        ConstraintCalculationStrategy,
        CuttingStrategy,
        LayerUnzippingStrategy,
        TopdownNodeTypes,
        ValidifyStrategy
    );
}

fn vec2(j: &Json) -> Result<KVector, String> {
    let a = j.as_arr();
    if a.len() != 2 {
        return Err(format!("expected [x, y], got {j}"));
    }
    Ok(KVector::new(num(&a[0])?, num(&a[1])?))
}

fn vec2_json(v: KVector) -> Json {
    Json::Arr(vec![Json::Num(v.x), Json::Num(v.y)])
}

fn pad4(j: &Json) -> Result<Spacing, String> {
    let a = j.as_arr();
    if a.len() != 4 {
        return Err(format!("expected [top, right, bottom, left], got {j}"));
    }
    Ok(Spacing::new(
        num(&a[0])?,
        num(&a[1])?,
        num(&a[2])?,
        num(&a[3])?,
    ))
}

fn pad4_json(s: Spacing) -> Json {
    Json::Arr(vec![
        Json::Num(s.top),
        Json::Num(s.right),
        Json::Num(s.bottom),
        Json::Num(s.left),
    ])
}

impl JsonValue for KVector {
    fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
        vec2(obj1(j, "vec")?)
    }
    fn to_json(&self, _: &DumpCx) -> Json {
        wrap("vec", vec2_json(*self))
    }
}

impl JsonValue for Vec<KVector> {
    fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
        obj1(j, "chain")?.as_arr().iter().map(vec2).collect()
    }
    fn to_json(&self, _: &DumpCx) -> Json {
        wrap(
            "chain",
            Json::Arr(self.iter().map(|v| vec2_json(*v)).collect()),
        )
    }
}

impl JsonValue for Spacing {
    fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
        pad4(obj1(j, "pad")?)
    }
    fn to_json(&self, _: &DumpCx) -> Json {
        wrap("pad", pad4_json(*self))
    }
}

impl JsonValue for JavaRandom {
    fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
        Ok(JavaRandom::from_state(num(obj1(j, "random")?)? as i64))
    }
    fn to_json(&self, _: &DumpCx) -> Json {
        wrap("random", Json::Num(self.state() as f64))
    }
}

/// An element reference in the state: `{"ref": "n3"}` or a bare `"n3"`.
fn parse_ref(j: &Json) -> Result<(char, u32), String> {
    let s = match j {
        Json::Str(s) => s.as_str(),
        _ => obj1(j, "ref")?.as_str().ok_or("expected a reference")?,
    };
    let mut cs = s.chars();
    let kind = cs.next().ok_or("empty reference")?;
    let n = cs
        .as_str()
        .parse::<u32>()
        .map_err(|_| format!("bad reference {s}"))?;
    Ok((kind, n))
}

macro_rules! ref_json {
    ($($t:ident $c:literal),*) => {$(
        impl JsonValue for $t {
            fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
                match parse_ref(j)? {
                    ($c, n) => Ok($t(n)),
                    (k, _) => Err(format!("expected a {} reference, got {k}", $c)),
                }
            }
            fn to_json(&self, cx: &DumpCx) -> Json {
                wrap("ref", Json::Str(cx.name(Elem::from(*self))))
            }
        }
        impl JsonValue for Vec<$t> {
            fn from_json(j: &Json, cx: &LoadCx) -> Result<Self, String> {
                obj1(j, "list").or_else(|_| obj1(j, "set"))?.as_arr().iter().map(|v| $t::from_json(v, cx)).collect()
            }
            fn to_json(&self, cx: &DumpCx) -> Json {
                wrap("list", Json::Arr(self.iter().map(|v| v.to_json(cx)).collect()))
            }
        }
    )*};
}
ref_json!(GraphId 'g', LayerId 'y', NodeId 'n', PortId 'p', EdgeId 'e', LabelId 'l');

impl JsonValue for Vec<i32> {
    fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
        obj1(j, "list")?
            .as_arr()
            .iter()
            .map(|v| num(v).map(|x| x as i32))
            .collect()
    }
    fn to_json(&self, _: &DumpCx) -> Json {
        wrap(
            "list",
            Json::Arr(self.iter().map(|v| Json::Num(*v as f64)).collect()),
        )
    }
}

impl JsonValue for Vec<(NodeId, i32)> {
    fn from_json(j: &Json, cx: &LoadCx) -> Result<Self, String> {
        obj1(j, "map")?
            .as_arr()
            .iter()
            .map(|kv| {
                let a = kv.as_arr();
                Ok((NodeId::from_json(&a[0], cx)?, num(&a[1])? as i32))
            })
            .collect()
    }
    fn to_json(&self, cx: &DumpCx) -> Json {
        wrap(
            "map",
            Json::Arr(
                self.iter()
                    .map(|(n, v)| Json::Arr(vec![n.to_json(cx), Json::Num(*v as f64)]))
                    .collect(),
            ),
        )
    }
}

impl JsonValue for Origin {
    fn from_json(j: &Json, cx: &LoadCx) -> Result<Self, String> {
        let (k, v) = j.as_obj().first().ok_or("empty origin")?;
        let s = v.as_str().unwrap_or("");
        Ok(match k.as_str() {
            "elkNode" => Origin::ElkNode(ElkIds::index(&cx.elk.nodes, s)?),
            "elkPort" => Origin::ElkPort(ElkIds::index(&cx.elk.ports, s)?),
            "elkEdge" => Origin::ElkEdge(ElkIds::index(&cx.elk.edges, s)?),
            "elkLabel" => Origin::ElkLabel(ElkIds::index(&cx.elk.labels, s)?),
            "ref" => match parse_ref(j)? {
                ('g', n) => Origin::Graph(GraphId(n)),
                ('y', n) => Origin::Layer(LayerId(n)),
                ('n', n) => Origin::Node(NodeId(n)),
                ('p', n) => Origin::Port(PortId(n)),
                ('e', n) => Origin::Edge(EdgeId(n)),
                (_, n) => Origin::Label(LabelId(n)),
            },
            other => return Err(format!("unknown origin {other}")),
        })
    }
    fn to_json(&self, cx: &DumpCx) -> Json {
        let elk = |k: &str, list: &[String], i: u32| wrap(k, Json::Str(list[i as usize].clone()));
        match *self {
            Origin::ElkNode(i) => elk("elkNode", &cx.elk.nodes, i),
            Origin::ElkPort(i) => elk("elkPort", &cx.elk.ports, i),
            Origin::ElkEdge(i) => elk("elkEdge", &cx.elk.edges, i),
            Origin::ElkLabel(i) => elk("elkLabel", &cx.elk.labels, i),
            Origin::Graph(x) => x.to_json(cx),
            Origin::Layer(x) => x.to_json(cx),
            Origin::Node(x) => x.to_json(cx),
            Origin::Port(x) => x.to_json(cx),
            Origin::Edge(x) => x.to_json(cx),
            Origin::Label(x) => x.to_json(cx),
        }
    }
}

// ----- naming ---------------------------------------------------------------

/// Any element of the arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Elem {
    Graph(GraphId),
    Layer(LayerId),
    Node(NodeId),
    Port(PortId),
    Edge(EdgeId),
    Label(LabelId),
}

impl From<GraphId> for Elem {
    fn from(x: GraphId) -> Elem {
        Elem::Graph(x)
    }
}
impl From<LayerId> for Elem {
    fn from(x: LayerId) -> Elem {
        Elem::Layer(x)
    }
}
impl From<NodeId> for Elem {
    fn from(x: NodeId) -> Elem {
        Elem::Node(x)
    }
}
impl From<PortId> for Elem {
    fn from(x: PortId) -> Elem {
        Elem::Port(x)
    }
}
impl From<EdgeId> for Elem {
    fn from(x: EdgeId) -> Elem {
        Elem::Edge(x)
    }
}
impl From<LabelId> for Elem {
    fn from(x: LabelId) -> Elem {
        Elem::Label(x)
    }
}
#[derive(Default)]
struct Namer {
    names: HashMap<Elem, String>,
    todo: VecDeque<Elem>,
    counts: [u32; 6],
}

impl Namer {
    fn name(&mut self, e: Elem) -> String {
        if let Some(s) = self.names.get(&e) {
            return s.clone();
        }
        let (c, i) = match e {
            Elem::Graph(_) => ('g', 0),
            Elem::Layer(_) => ('y', 1),
            Elem::Node(_) => ('n', 2),
            Elem::Port(_) => ('p', 3),
            Elem::Edge(_) => ('e', 4),
            Elem::Label(_) => ('l', 5),
        };
        let s = format!("{c}{}", self.counts[i]);
        self.counts[i] += 1;
        self.names.insert(e, s.clone());
        self.todo.push_back(e);
        s
    }
}

impl DumpCx {
    /// The canonical name of an element, naming it now if it is new.
    pub fn name(&self, e: Elem) -> String {
        self.names.borrow_mut().name(e)
    }

    /// The `objid` of the next serialized object.
    pub fn next_objid(&self) -> u32 {
        let id = self.objs.get();
        self.objs.set(id + 1);
        id
    }
}

// ----- dump ----------------------------------------------------------------

/// Writes the canonical state of the hierarchy rooted at `root`.
pub(crate) fn dump(a: &Arena, root: GraphId, elk: &ElkIds) -> Json {
    let cx = DumpCx {
        names: Default::default(),
        elk: elk.clone(),
        objs: Default::default(),
        opaque_objs: Default::default(),
    };
    visit_graph(a, root, &cx);
    let mut sections: Vec<(&str, Vec<(String, Json)>)> =
        ["graphs", "layers", "nodes", "ports", "edges", "labels"]
            .iter()
            .map(|k| (*k, Vec::new()))
            .collect();
    loop {
        let next = cx.names.borrow_mut().todo.pop_front();
        let Some(e) = next else { break };
        let name = cx.name(e);
        let opt = |x: Option<Elem>| x.map_or(Json::Null, |x| Json::Str(cx.name(x)));
        let list = |v: Vec<Elem>| Json::Arr(v.into_iter().map(|x| Json::Str(cx.name(x))).collect());
        let (sec, fields): (usize, Vec<(&str, Json)>) = match e {
            Elem::Graph(g) => {
                let x = &a[g];
                (
                    0,
                    vec![
                        ("parent", opt(x.parent.map(Elem::Node))),
                        ("size", vec2_json(x.size)),
                        ("offset", vec2_json(x.offset)),
                        ("padding", pad4_json(x.padding)),
                        (
                            "layerless",
                            list(x.layerless.iter().map(|&n| n.into()).collect()),
                        ),
                        ("layers", list(x.layers.iter().map(|&n| n.into()).collect())),
                        ("props", props_json(&x.props, &cx)),
                    ],
                )
            }
            Elem::Layer(l) => {
                let x = &a[l];
                (
                    1,
                    vec![
                        ("graph", Json::Str(cx.name(x.graph.into()))),
                        ("size", vec2_json(x.size)),
                        ("nodes", list(x.nodes.iter().map(|&n| n.into()).collect())),
                        ("props", props_json(&x.props, &cx)),
                    ],
                )
            }
            Elem::Node(n) => {
                let x = &a[n];
                (
                    2,
                    vec![
                        ("graph", opt(a.node_graph(n).map(Elem::Graph))),
                        ("layer", opt(x.layer.map(Elem::Layer))),
                        ("type", Json::Str(x.ty.name().to_string())),
                        ("pos", vec2_json(x.pos)),
                        ("size", vec2_json(x.size)),
                        ("margin", pad4_json(x.margin)),
                        ("padding", pad4_json(x.padding)),
                        ("ports", list(x.ports.iter().map(|&n| n.into()).collect())),
                        ("labels", list(x.labels.iter().map(|&n| n.into()).collect())),
                        ("nested", opt(x.nested.map(Elem::Graph))),
                        ("props", props_json(&x.props, &cx)),
                    ],
                )
            }
            Elem::Port(p) => {
                let x = &a[p];
                (
                    3,
                    vec![
                        ("node", opt(x.node.map(Elem::Node))),
                        ("side", Json::Str(x.side.name().to_string())),
                        ("pos", vec2_json(x.pos)),
                        ("size", vec2_json(x.size)),
                        ("anchor", vec2_json(x.anchor)),
                        ("explicitAnchor", Json::Bool(x.explicit_anchor)),
                        (
                            "connectedToExternalNodes",
                            Json::Bool(x.connected_to_external_nodes),
                        ),
                        ("margin", pad4_json(x.margin)),
                        ("labels", list(x.labels.iter().map(|&n| n.into()).collect())),
                        ("in", list(x.incoming.iter().map(|&n| n.into()).collect())),
                        ("out", list(x.outgoing.iter().map(|&n| n.into()).collect())),
                        ("props", props_json(&x.props, &cx)),
                    ],
                )
            }
            Elem::Edge(ed) => {
                let x = &a[ed];
                (
                    4,
                    vec![
                        ("src", opt(x.source.map(Elem::Port))),
                        ("tgt", opt(x.target.map(Elem::Port))),
                        (
                            "bends",
                            Json::Arr(x.bends.iter().map(|v| vec2_json(*v)).collect()),
                        ),
                        ("labels", list(x.labels.iter().map(|&n| n.into()).collect())),
                        ("props", props_json(&x.props, &cx)),
                    ],
                )
            }
            Elem::Label(l) => {
                let x = &a[l];
                (
                    5,
                    vec![
                        ("text", Json::Str(x.text.clone())),
                        ("pos", vec2_json(x.pos)),
                        ("size", vec2_json(x.size)),
                        ("props", props_json(&x.props, &cx)),
                    ],
                )
            }
        };
        sections[sec].1.push((
            name,
            Json::Obj(
                fields
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
            ),
        ));
    }
    Json::Obj(
        sections
            .into_iter()
            .map(|(k, v)| (k.to_string(), Json::Obj(v)))
            .collect(),
    )
}

fn visit_graph(a: &Arena, g: GraphId, cx: &DumpCx) {
    cx.name(g.into());
    for &n in &a[g].layerless {
        visit_node(a, n, cx);
    }
    for &l in &a[g].layers {
        cx.name(l.into());
        for &n in &a[l].nodes {
            visit_node(a, n, cx);
        }
    }
}

fn visit_node(a: &Arena, n: NodeId, cx: &DumpCx) {
    cx.name(n.into());
    for &l in &a[n].labels {
        cx.name(l.into());
    }
    for &p in &a[n].ports {
        cx.name(p.into());
        for &l in &a[p].labels {
            cx.name(l.into());
        }
        for &e in a[p].outgoing.iter().chain(a[p].incoming.iter()) {
            if !cx.names.borrow().names.contains_key(&Elem::Edge(e)) {
                cx.name(e.into());
                for &l in &a[e].labels {
                    cx.name(l.into());
                }
            }
        }
    }
    if let Some(g) = a[n].nested {
        visit_graph(a, g, cx);
    }
}

fn props_json(p: &Props, cx: &DumpCx) -> Json {
    // Serialize in id order: `objid`s are numbered as values are written.
    let mut e: Vec<(Key, &dyn super::props::PropValue)> = p.entries().collect();
    e.sort_by(|a, b| a.0 .0.id.cmp(b.0 .0.id));
    Json::Obj(
        e.into_iter()
            .map(|(k, v)| (k.0.id.to_string(), (k.0.to_json)(v, cx)))
            .collect(),
    )
}

// ----- load ----------------------------------------------------------------

/// Reads a state written by the step oracle (or [`dump`]). Element `n3`
/// becomes `NodeId(3)`, and so on. Returns the arena and the root graph `g0`.
pub(crate) fn load(state: &Json, elk: &ElkIds) -> Result<(Arena, LoadCx), String> {
    let cx = LoadCx {
        elk: elk.clone(),
        unknown: Default::default(),
    };
    let mut a = Arena::default();
    let count = |sec: &str| -> usize {
        state.get(sec).map_or(0, |s| {
            s.as_obj()
                .iter()
                .map(|(k, _)| k[1..].parse::<usize>().unwrap_or(0) + 1)
                .max()
                .unwrap_or(0)
        })
    };
    for _ in 0..count("graphs") {
        a.new_graph();
    }
    for _ in 0..count("layers") {
        a.new_layer(GraphId(0));
    }
    for _ in 0..count("nodes") {
        let n = a.new_node(GraphId(0));
        a[n].graph = None;
    }
    for _ in 0..count("ports") {
        a.new_port();
    }
    for _ in 0..count("edges") {
        a.new_edge();
    }
    for _ in 0..count("labels") {
        a.new_label("");
    }
    let idx = |name: &str| -> usize { name[1..].parse().unwrap_or(0) };
    let r = |j: Option<&Json>| -> Result<Option<(char, u32)>, String> {
        match j {
            None | Some(Json::Null) => Ok(None),
            Some(j) => parse_ref(j).map(Some),
        }
    };
    let refs = |j: Option<&Json>| -> Result<Vec<u32>, String> {
        j.map(Json::as_arr)
            .unwrap_or(&[])
            .iter()
            .map(|x| parse_ref(x).map(|(_, n)| n))
            .collect()
    };
    let v2 = |j: Option<&Json>| j.map_or(Ok(KVector::default()), vec2);
    let p4 = |j: Option<&Json>| j.map_or(Ok(Spacing::default()), pad4);
    for (name, j) in state.get("graphs").map(Json::as_obj).unwrap_or(&[]) {
        let g = GraphId(idx(name) as u32);
        a[g].parent = r(j.get("parent"))?.map(|(_, n)| NodeId(n));
        a[g].size = v2(j.get("size"))?;
        a[g].offset = v2(j.get("offset"))?;
        a[g].padding = p4(j.get("padding"))?;
        a[g].layerless = refs(j.get("layerless"))?.into_iter().map(NodeId).collect();
        a[g].layers = refs(j.get("layers"))?.into_iter().map(LayerId).collect();
        a[g].props = load_props(j.get("props"), &cx)?;
    }
    for (name, j) in state.get("layers").map(Json::as_obj).unwrap_or(&[]) {
        let l = LayerId(idx(name) as u32);
        a[l].graph = GraphId(r(j.get("graph"))?.map_or(0, |x| x.1));
        a[l].size = v2(j.get("size"))?;
        a[l].nodes = refs(j.get("nodes"))?.into_iter().map(NodeId).collect();
        a[l].props = load_props(j.get("props"), &cx)?;
    }
    for (name, j) in state.get("nodes").map(Json::as_obj).unwrap_or(&[]) {
        let n = NodeId(idx(name) as u32);
        let layer = r(j.get("layer"))?.map(|(_, x)| LayerId(x));
        a[n].layer = layer;
        // Java derives the graph from the layer when the node has none.
        a[n].graph = r(j.get("graph"))?.map(|(_, x)| GraphId(x));
        a[n].ty = j
            .get("type")
            .and_then(Json::as_str)
            .and_then(NodeType::from_name)
            .unwrap_or(NodeType::Normal);
        a[n].pos = v2(j.get("pos"))?;
        a[n].size = v2(j.get("size"))?;
        a[n].margin = p4(j.get("margin"))?;
        a[n].padding = p4(j.get("padding"))?;
        a[n].ports = refs(j.get("ports"))?.into_iter().map(PortId).collect();
        a[n].labels = refs(j.get("labels"))?.into_iter().map(LabelId).collect();
        a[n].nested = r(j.get("nested"))?.map(|(_, x)| GraphId(x));
        a[n].props = load_props(j.get("props"), &cx)?;
    }
    for (name, j) in state.get("ports").map(Json::as_obj).unwrap_or(&[]) {
        let p = PortId(idx(name) as u32);
        a[p].node = r(j.get("node"))?.map(|(_, x)| NodeId(x));
        a[p].side = j
            .get("side")
            .and_then(Json::as_str)
            .and_then(PortSide::from_name)
            .unwrap_or(PortSide::Undefined);
        a[p].pos = v2(j.get("pos"))?;
        a[p].size = v2(j.get("size"))?;
        a[p].anchor = v2(j.get("anchor"))?;
        a[p].explicit_anchor = j
            .get("explicitAnchor")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        a[p].connected_to_external_nodes = j
            .get("connectedToExternalNodes")
            .and_then(Json::as_bool)
            .unwrap_or(true);
        a[p].margin = p4(j.get("margin"))?;
        a[p].labels = refs(j.get("labels"))?.into_iter().map(LabelId).collect();
        a[p].incoming = refs(j.get("in"))?.into_iter().map(EdgeId).collect();
        a[p].outgoing = refs(j.get("out"))?.into_iter().map(EdgeId).collect();
        a[p].props = load_props(j.get("props"), &cx)?;
    }
    for (name, j) in state.get("edges").map(Json::as_obj).unwrap_or(&[]) {
        let e = EdgeId(idx(name) as u32);
        a[e].source = r(j.get("src"))?.map(|(_, x)| PortId(x));
        a[e].target = r(j.get("tgt"))?.map(|(_, x)| PortId(x));
        a[e].bends = j
            .get("bends")
            .map(Json::as_arr)
            .unwrap_or(&[])
            .iter()
            .map(vec2)
            .collect::<Result<_, _>>()?;
        a[e].labels = refs(j.get("labels"))?.into_iter().map(LabelId).collect();
        a[e].props = load_props(j.get("props"), &cx)?;
    }
    for (name, j) in state.get("labels").map(Json::as_obj).unwrap_or(&[]) {
        let l = LabelId(idx(name) as u32);
        a[l].text = j
            .get("text")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        a[l].pos = v2(j.get("pos"))?;
        a[l].size = v2(j.get("size"))?;
        a[l].props = load_props(j.get("props"), &cx)?;
    }
    Ok((a, cx))
}

fn load_props(j: Option<&Json>, cx: &LoadCx) -> Result<Props, String> {
    let mut p = Props::default();
    for (id, v) in j.map(Json::as_obj).unwrap_or(&[]) {
        let key = match key_by_id(id) {
            Some(k) => k,
            None => {
                cx.unknown.borrow_mut().insert(id.clone());
                opaque_key(id)
            }
        };
        let val = (key.0.from_json)(v, cx).map_err(|e| format!("property {id}: {e}"))?;
        p.set_boxed(key, val);
    }
    Ok(p)
}

/// A property no Rust code declares: kept as JSON so that it survives a
/// processor unchanged, with its element references followed.
#[derive(Clone, Debug)]
pub(crate) struct Opaque(Json);

thread_local! {
    static OPAQUE_KEYS: std::cell::RefCell<HashMap<String, Key>> = Default::default();
}

/// The key standing for an undeclared property id (leaked once per id; tests only).
fn opaque_key(id: &str) -> Key {
    OPAQUE_KEYS.with(|m| {
        *m.borrow_mut().entry(id.to_string()).or_insert_with(|| {
            Key(Box::leak(Box::new(super::props::KeyInfo {
                id: Box::leak(id.to_string().into_boxed_str()),
                from_json: |j, cx| {
                    <Opaque as JsonValue>::from_json(j, cx)
                        .map(|v| Box::new(v) as Box<dyn super::props::PropValue>)
                },
                to_json: |v, cx| {
                    <Opaque as JsonValue>::to_json(
                        v.as_any().downcast_ref::<Opaque>().expect("opaque"),
                        cx,
                    )
                },
            })))
        })
    })
}

impl JsonValue for Opaque {
    fn from_json(j: &Json, _: &LoadCx) -> Result<Self, String> {
        Ok(Opaque(j.clone()))
    }
    fn to_json(&self, cx: &DumpCx) -> Json {
        // The loaded names are arena indices; rename them canonically.
        fn walk(j: &Json, cx: &DumpCx) -> Json {
            match j {
                Json::Obj(m) if m.len() == 1 && m[0].0 == "ref" => {
                    let elem = match parse_ref(j) {
                        Ok(('g', n)) => Elem::Graph(GraphId(n)),
                        Ok(('y', n)) => Elem::Layer(LayerId(n)),
                        Ok(('n', n)) => Elem::Node(NodeId(n)),
                        Ok(('p', n)) => Elem::Port(PortId(n)),
                        Ok(('e', n)) => Elem::Edge(EdgeId(n)),
                        Ok(('l', n)) => Elem::Label(LabelId(n)),
                        _ => return j.clone(),
                    };
                    wrap("ref", Json::Str(cx.name(elem)))
                }
                // Objects are renumbered in dump order, like the Java dump.
                Json::Obj(m) if m.len() == 1 && m[0].0 == "objref" => {
                    let old = m[0].1.as_f64().unwrap_or(-1.0) as i64;
                    match cx.opaque_objs.borrow().get(&old) {
                        Some(&new) => wrap("objref", Json::Num(new as f64)),
                        None => j.clone(),
                    }
                }
                Json::Obj(m) => {
                    let mut out = Vec::with_capacity(m.len());
                    for (k, v) in m {
                        if k == "objid" {
                            let new = cx.next_objid();
                            let old = v.as_f64().unwrap_or(-1.0) as i64;
                            cx.opaque_objs.borrow_mut().insert(old, new);
                            out.push((k.clone(), Json::Num(new as f64)));
                        } else {
                            out.push((k.clone(), walk(v, cx)));
                        }
                    }
                    Json::Obj(out)
                }
                Json::Arr(a) => Json::Arr(a.iter().map(|v| walk(v, cx)).collect()),
                other => other.clone(),
            }
        }
        walk(&self.0, cx)
    }
}

// ----- compare ---------------------------------------------------------------

/// Differences between an expected (Java) and an actual (Rust) state, as
/// `path: expected != actual` lines. Properties whose id is in `ignore` are
/// skipped; numbers within `tolerance` are equal.
pub(crate) fn diff(
    expected: &Json,
    actual: &Json,
    ignore: &HashSet<String>,
    tolerance: f64,
) -> Vec<String> {
    let mut out = Vec::new();
    diff_at("", expected, actual, ignore, tolerance, &mut out);
    out
}

fn diff_at(
    path: &str,
    e: &Json,
    a: &Json,
    ignore: &HashSet<String>,
    tol: f64,
    out: &mut Vec<String>,
) {
    match (e, a) {
        (Json::Num(x), Json::Num(y)) => {
            let same = x == y || (x.is_nan() && y.is_nan()) || (x - y).abs() <= tol;
            if !same {
                out.push(format!("{path}: {x:?} != {y:?}"));
            }
        }
        (Json::Obj(xs), Json::Obj(ys)) => {
            let in_props = path.ends_with("/props");
            for (k, xv) in xs {
                if in_props && ignore.contains(k) {
                    continue;
                }
                // Object identities are numbered in dump order, not compared.
                if k == "objid" || k == "objref" {
                    continue;
                }
                match ys.iter().find(|(yk, _)| yk == k) {
                    Some((_, yv)) => diff_at(&format!("{path}/{k}"), xv, yv, ignore, tol, out),
                    // Gson leaves out null members.
                    None if matches!(xv, Json::Null) => {}
                    None => out.push(format!("{path}/{k}: {} != (missing)", short(xv))),
                }
            }
            for (k, yv) in ys {
                if (in_props && ignore.contains(k)) || k == "objid" || k == "objref" {
                    continue;
                }
                if !matches!(yv, Json::Null) && !xs.iter().any(|(xk, _)| xk == k) {
                    out.push(format!("{path}/{k}: (missing) != {}", short(yv)));
                }
            }
        }
        (Json::Arr(xs), Json::Arr(ys))
            if (path.ends_with("/map") || path.ends_with("/set"))
                && std::env::var("ELK_MAPSORT").is_ok()
                && xs.len() == ys.len() =>
        {
            let mut xs: Vec<String> = xs.iter().map(|x| x.to_string()).collect();
            let mut ys: Vec<String> = ys.iter().map(|x| x.to_string()).collect();
            xs.sort();
            ys.sort();
            if xs != ys {
                out.push(format!("{path}: {} != {} (sorted)", short(e), short(a)));
            }
        }
        (Json::Arr(xs), Json::Arr(ys)) => {
            if xs.len() != ys.len() {
                out.push(format!("{path}: {} != {}", short(e), short(a)));
                return;
            }
            for (i, (x, y)) in xs.iter().zip(ys).enumerate() {
                diff_at(&format!("{path}[{i}]"), x, y, ignore, tol, out);
            }
        }
        _ => {
            if e != a {
                out.push(format!("{path}: {} != {}", short(e), short(a)));
            }
        }
    }
}

fn short(j: &Json) -> String {
    let s = j.to_string();
    if s.len() > 200 {
        format!(
            "{}…",
            &s[..s.char_indices().nth(200).map_or(s.len(), |(i, _)| i)]
        )
    } else {
        s
    }
}
