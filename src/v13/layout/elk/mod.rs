//! Ports `packages/layout-elk` of Mermaid 13.0.0: the ELK layouts (`elk`, `elk.layered`,
//! `elk.stress`, `elk.force`, `elk.mrtree`, `elk.sporeOverlap`, `elk.box`, `elk.rectpacking`,
//! `elk.radial`). `adapter.ts` is this file: `LayoutGraph` → ELK graph → `layoutSync` →
//! `LayoutModel`; the passes it runs live beside it, one file per TS file.
//!
//! ELK runs on the crate's elkjs port (`crate::elk`, elkjs 0.12.0 as layout-elk uses), which has
//! ELK Layered, Box and Rectangle Packing. The other algorithms (stress, force, mrtree,
//! sporeOverlap, radial) are not ported: a graph that names one is laid out with core's
//! `layered`, as Mermaid does for `elk.radial` on a graph that is not one tree.

pub(crate) mod geometry;
pub(crate) mod graph;
pub(crate) mod heads;
pub(crate) mod options;
pub(crate) mod passes;
pub(crate) mod spread;
pub(crate) mod straighten;
pub(crate) mod titles;
pub(crate) mod tree;

#[cfg(test)]
pub(crate) mod tests;

use std::collections::{HashMap, HashSet};

use self::geometry::{side_of, Rect};
use self::graph::{JEdge, JGraph, JLabel, JNode, JPort, Options};
use self::heads::off_head;
use self::options::{group_options, root_options, ElkConfig};
use self::passes::{find_cyclic_entry_nodes, find_subgraph_feedback_edges};
use self::spread::{crowded_ends, End, Pinned, LAST_LEG};
use self::straighten::{movable, straighten_routes, Bx, RouteEdge};
use self::titles::{slide_off_titles, SlideEdge, SlideLabel, SlideNode};
use self::tree::{find_common_ancestor, order_nested_edge_ends, EdgeEnds, Tree, ROOT};
use crate::fdlibm::hypot;
use crate::v13::core::layout::box_exit::box_exit;
use crate::v13::core::layout::js_number;
use crate::v13::core::layout::layered::layered as layered_engine;
use crate::v13::core::layout::types::{
    Dir, IdMap, LayoutEdge, LayoutError, LayoutGraph, LayoutGroup, LayoutModel, LayoutModelEdge,
    LayoutModelGroup, LayoutModelNode, LayoutWarning, Point, RoutePoint, Side, TitlePosition,
};
use crate::v13::core::layout::units::PX_ENGINE;
use crate::v13::core::svg::escape::{js_max, js_min};

/// `ElkAlgorithm`: the ELK algorithms the package's layout names select (D171).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ElkAlgorithm {
    Layered,
    Stress,
    Force,
    Mrtree,
    SporeOverlap,
    Box,
    Rectpacking,
    Radial,
}

impl ElkAlgorithm {
    /// `NAMES` (`index.ts`): the algorithm a layout name selects, for the nine ELK names.
    pub(crate) fn of_layout(name: &str) -> Option<ElkAlgorithm> {
        Some(match name {
            "elk" | "elk.layered" => ElkAlgorithm::Layered,
            "elk.stress" => ElkAlgorithm::Stress,
            "elk.force" => ElkAlgorithm::Force,
            "elk.mrtree" => ElkAlgorithm::Mrtree,
            "elk.sporeOverlap" => ElkAlgorithm::SporeOverlap,
            "elk.box" => ElkAlgorithm::Box,
            "elk.rectpacking" => ElkAlgorithm::Rectpacking,
            "elk.radial" => ElkAlgorithm::Radial,
            _ => return None,
        })
    }

    /// The ELK id suffix (`elk.algorithm`).
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            ElkAlgorithm::Layered => "layered",
            ElkAlgorithm::Stress => "stress",
            ElkAlgorithm::Force => "force",
            ElkAlgorithm::Mrtree => "mrtree",
            ElkAlgorithm::SporeOverlap => "sporeOverlap",
            ElkAlgorithm::Box => "box",
            ElkAlgorithm::Rectpacking => "rectpacking",
            ElkAlgorithm::Radial => "radial",
        }
    }

    /// The algorithm of an ELK id suffix (the replay's recorded `algorithm`).
    #[cfg(test)]
    pub(crate) fn parse(s: &str) -> Option<ElkAlgorithm> {
        ElkAlgorithm::of_layout(&format!("elk.{s}"))
    }

    /// Whether the crate's ELK port has the algorithm.
    fn ported(self) -> bool {
        matches!(
            self,
            ElkAlgorithm::Layered | ElkAlgorithm::Box | ElkAlgorithm::Rectpacking
        )
    }
}

fn dir_name(d: Dir) -> &'static str {
    match d {
        Dir::TB => "DOWN",
        Dir::BT => "UP",
        Dir::LR => "RIGHT",
        Dir::RL => "LEFT",
    }
}

fn port_side(s: Side) -> &'static str {
    match s {
        Side::Top => "NORTH",
        Side::Bottom => "SOUTH",
        Side::Left => "WEST",
        Side::Right => "EAST",
    }
}

/// `padding(top, right, bottom, left)`.
fn padding(top: f64, right: f64, bottom: f64, left: f64) -> String {
    format!(
        "[top={},left={},bottom={},right={}]",
        js_number(top),
        js_number(left),
        js_number(bottom),
        js_number(right)
    )
}

/// `PORTS_SURROUNDING`.
const PORTS_SURROUNDING: &str = "[top=12,left=12,bottom=12,right=12]";

/// `CORNER`: ends on a side keep this far from its corners.
const CORNER: f64 = 12.0;

/// `FIXED_ROOT`.
const FIXED_ROOT: [(&str, &str); 6] = [
    ("elk.layered.unnecessaryBendpoints", "true"),
    ("elk.layered.wrapping.multiEdge.improveCuts", "true"),
    ("elk.layered.wrapping.multiEdge.improveWrappedEdges", "true"),
    ("elk.layered.edgeRouting.selfLoopDistribution", "EQUALLY"),
    ("elk.layered.mergeHierarchyEdges", "true"),
    ("elk.spacing.portsSurrounding", PORTS_SURROUNDING),
];

/// `FIXED_GROUP`.
const FIXED_GROUP: [(&str, &str); 2] = [
    (
        "elk.layered.nodePlacement.networkSimplex.nodeFlexibility",
        "PORT_POSITION",
    ),
    ("elk.spacing.portsSurrounding", PORTS_SURROUNDING),
];

/// The edge label kinds, as ELK label texts (`c`, `s`, `e`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Label,
    Start,
    End,
}

impl Kind {
    fn code(self) -> &'static str {
        match self {
            Kind::Label => "c",
            Kind::Start => "s",
            Kind::End => "e",
        }
    }
}

/// `portId`.
fn port_id(edge: &str, end: End) -> String {
    match end {
        End::Source => format!("{edge}\u{0}source"),
        End::Target => format!("{edge}\u{0}target"),
    }
}

/// What `toElkGraph` built.
struct Built<'g> {
    j: JGraph,
    layered: bool,
    /// JSON node of each id (`nodes`), the root under `ROOT`.
    nodes: HashMap<&'g str, usize>,
    /// JSON edge of each graph edge, in graph edge order.
    edges: Vec<usize>,
    /// Edges handed to ELK target first (`orientFeedbackEdges`), by graph edge index.
    reversed: Vec<bool>,
}

impl Built<'_> {
    fn node(&self, id: &str) -> &JNode {
        &self.j.nodes[self.nodes[id]]
    }
}

/// `treeOf`: parent group of every node and group.
fn tree_of(graph: &LayoutGraph) -> Tree<'_> {
    let mut tree = Tree::new();
    for n in &graph.nodes {
        if let Some(p) = n.parent.as_deref() {
            tree.insert(n.id.as_str(), p);
        }
    }
    for g in &graph.groups {
        if let Some(p) = g.parent.as_deref() {
            tree.insert(g.id.as_str(), p);
        }
    }
    tree
}

/// `containers`: the container chain of an id, innermost first, ending at `ROOT`.
fn chain_of<'a>(tree: &Tree<'a>, id: &str) -> Vec<&'a str> {
    let mut chain = Vec::new();
    let mut p = tree.get(id).copied();
    while let Some(i) = p {
        chain.push(i);
        p = tree.get(i).copied();
    }
    chain.push(ROOT);
    chain
}

/// `checkTree`: refuses a group that sits inside itself.
fn check_tree(graph: &LayoutGraph, tree: &Tree<'_>) -> Result<(), LayoutError> {
    let mut seen: HashSet<&str> = HashSet::new();
    // The tree's keys in insertion order (nodes, then groups), as the TS `Map` walks them.
    let keys = graph
        .nodes
        .iter()
        .filter(|n| n.parent.is_some())
        .map(|n| n.id.as_str())
        .chain(
            graph
                .groups
                .iter()
                .filter(|g| g.parent.is_some())
                .map(|g| g.id.as_str()),
        );
    for start in keys {
        seen.clear();
        seen.insert(start);
        let mut at = tree.get(start).copied();
        while let Some(a) = at {
            if !seen.insert(a) {
                return Err(LayoutError::new(format!(
                    "layout: group '{a}' is inside itself"
                )));
            }
            at = tree.get(a).copied();
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Handling {
    Separate,
    Include,
}

/// `hierarchyHandling`.
fn hierarchy_handling<'a>(graph: &'a LayoutGraph, tree: &Tree<'a>) -> HashMap<&'a str, Handling> {
    let mut handling = HashMap::new();
    for g in &graph.groups {
        if g.direction.is_some() {
            handling.insert(g.id.as_str(), Handling::Separate);
        }
    }
    let groups: HashSet<&str> = graph.groups.iter().map(|g| g.id.as_str()).collect();
    for e in &graph.edges {
        if tree.get(e.source.as_str()) == tree.get(e.target.as_str()) {
            continue;
        }
        let ancestor = find_common_ancestor(&e.source, &e.target, tree);
        for end in [e.source.as_str(), e.target.as_str()] {
            let mut id = Some(end);
            while let Some(i) = id {
                if groups.contains(i) {
                    handling.insert(i, Handling::Include);
                }
                if i == ancestor {
                    break;
                }
                id = tree.get(i).copied();
            }
        }
    }
    handling
}

fn downstream(d: Dir) -> Side {
    match d {
        Dir::TB => Side::Bottom,
        Dir::BT => Side::Top,
        Dir::LR => Side::Right,
        Dir::RL => Side::Left,
    }
}

fn upstream(d: Dir) -> Side {
    match d {
        Dir::TB => Side::Top,
        Dir::BT => Side::Bottom,
        Dir::LR => Side::Left,
        Dir::RL => Side::Right,
    }
}

/// `fixedAt`: where the `i`th of `k` ports on `side` of a box sits under `FIXED_POS`.
fn fixed_at(
    side: Side,
    i: usize,
    k: usize,
    width: f64,
    height: f64,
    anchor_y: f64,
    step: f64,
) -> (f64, f64) {
    let (i, k) = (i as f64, k as f64);
    if matches!(side, Side::Top | Side::Bottom) {
        let m = js_min(CORNER, width / 2.0);
        return (
            m + ((width - 2.0 * m) * (i + 1.0)) / (k + 1.0),
            if side == Side::Top { 0.0 } else { height },
        );
    }
    let m = js_min(CORNER, height / 2.0);
    let gap = if k > 1.0 {
        js_min(step, (height - 2.0 * m) / (k - 1.0))
    } else {
        0.0
    };
    let run = gap * (k - 1.0);
    let first = if k > 1.0 {
        js_min(js_max(anchor_y - run / 2.0, m), height - m - run)
    } else {
        anchor_y
    };
    (
        if side == Side::Left { 0.0 } else { width },
        first + gap * i,
    )
}

/// `checkAnchors`: `layered`'s refusal of an `anchorY`, on every node.
fn check_anchors(graph: &LayoutGraph) -> Result<(), LayoutError> {
    for n in &graph.nodes {
        let Some(a) = n.anchor_y else {
            continue;
        };
        if !a.is_finite() || a < 0.0 {
            return Err(LayoutError::new(format!(
                "layout: anchorY of node '{}' must be a finite number >= 0, got {}",
                n.id,
                js_number(a)
            )));
        }
        if a > n.height {
            return Err(LayoutError::new(format!(
                "layout: anchorY of node '{}' lies below its box",
                n.id
            )));
        }
    }
    Ok(())
}

type EndSides = Vec<[Option<Side>; 2]>;

/// `endSides`: the side each edge end meets under ELK layered, and the `FIXED_POS` nodes.
fn end_sides<'a>(
    graph: &'a LayoutGraph,
    tree: &Tree<'a>,
    layered: bool,
    flow_of: &mut dyn FnMut(Option<&str>) -> Dir,
) -> (EndSides, HashSet<&'a str>) {
    let groups: HashSet<&str> = graph.groups.iter().map(|g| g.id.as_str()).collect();
    let own = |e: &LayoutEdge| {
        (groups.contains(e.source.as_str())
            && chain_of(tree, &e.target).contains(&e.source.as_str()))
            || (groups.contains(e.target.as_str())
                && chain_of(tree, &e.source).contains(&e.target.as_str()))
    };
    let mut sides: EndSides = graph
        .edges
        .iter()
        .map(|e| match e.sides {
            Some(s) if layered && !own(e) => [s.source, s.target],
            _ => [None, None],
        })
        .collect();
    let anchored: HashSet<&str> = graph
        .nodes
        .iter()
        .filter(|n| n.anchor_y.is_some())
        .map(|n| n.id.as_str())
        .collect();
    let mut fixed: HashSet<&str> = HashSet::new();
    for (e, s) in graph.edges.iter().zip(&sides) {
        for (j, side) in s.iter().enumerate() {
            let id = if j == 0 {
                e.source.as_str()
            } else {
                e.target.as_str()
            };
            if matches!(side, Some(Side::Left | Side::Right)) && anchored.contains(id) {
                fixed.insert(id);
            }
        }
    }
    let mut parent: HashMap<&str, Option<&str>> = HashMap::new();
    for n in &graph.nodes {
        parent.insert(n.id.as_str(), n.parent.as_deref());
    }
    for (e, s) in graph.edges.iter().zip(sides.iter_mut()) {
        if s[0].is_none() && fixed.contains(e.source.as_str()) {
            s[0] = Some(downstream(flow_of(
                parent.get(e.source.as_str()).copied().flatten(),
            )));
        }
        if s[1].is_none() && fixed.contains(e.target.as_str()) {
            s[1] = Some(upstream(flow_of(
                parent.get(e.target.as_str()).copied().flatten(),
            )));
        }
    }
    (sides, fixed)
}

/// `sidePorts`: gives each edge end with a side its own port, and the node `FIXED_SIDE` or
/// `FIXED_POS`. Returns the ids each edge leaves from and enters in ELK, `turned` ends swapped.
fn side_ports(
    graph: &LayoutGraph,
    j: &mut JGraph,
    nodes: &HashMap<&str, usize>,
    (sides, fixed): &(EndSides, HashSet<&str>),
    turned: &[bool],
    pins: &Pinned,
) -> Result<Vec<(String, String)>, LayoutError> {
    // JSON node → the sides of its ports, in first-port order.
    let mut on_side: Vec<(usize, Vec<Side>)> = Vec::new();
    let lookup = |id: &str| {
        nodes
            .get(id)
            .copied()
            .ok_or_else(|| LayoutError::new(format!("Referenced shape does not exist: {id}")))
    };
    let mut ends = Vec::with_capacity(graph.edges.len());
    for (index, e) in graph.edges.iter().enumerate() {
        let mut pair: [String; 2] = [String::new(), String::new()];
        for (k, end) in [End::Source, End::Target].into_iter().enumerate() {
            let at = if k == 0 {
                e.source.as_str()
            } else {
                e.target.as_str()
            };
            let pin = pins
                .iter()
                .find(|(id, _)| id == at)
                .and_then(|(_, list)| list.iter().find(|p| p.edge == e.id && p.end == end));
            if let Some(pin) = pin {
                let n = lookup(at)?;
                let id = port_id(&e.id, end);
                let mut options = Options::default();
                options.set("elk.port.side", port_side(pin.side).into());
                j.nodes[n].ports.push(JPort {
                    id: id.clone(),
                    at: Some((pin.x, pin.y)),
                    options,
                });
                j.nodes[n]
                    .options
                    .set("elk.portConstraints", "FIXED_POS".into());
                pair[k] = id;
                continue;
            }
            let Some(side) = sides[index][k] else {
                pair[k] = at.to_string();
                continue;
            };
            let n = lookup(at)?;
            let id = port_id(&e.id, end);
            let mut options = Options::default();
            options.set("elk.port.side", port_side(side).into());
            j.nodes[n].ports.push(JPort {
                id: id.clone(),
                at: None,
                options,
            });
            match on_side.iter_mut().find(|(x, _)| *x == n) {
                Some((_, list)) => list.push(side),
                None => on_side.push((n, vec![side])),
            }
            pair[k] = id;
        }
        let [source, target] = pair;
        ends.push(if turned[index] {
            (target, source)
        } else {
            (source, target)
        });
    }
    for (n, list) in &on_side {
        let id = j.nodes[*n].id.clone();
        let pinned = fixed.contains(id.as_str());
        j.nodes[*n].options.set(
            "elk.portConstraints",
            if pinned { "FIXED_POS" } else { "FIXED_SIDE" }.into(),
        );
        if !pinned {
            continue;
        }
        let Some(shape) = graph.nodes.iter().find(|x| x.id == id) else {
            continue;
        };
        let anchor_y = shape.anchor_y.unwrap_or(f64::NAN);
        let mut seen: Vec<(Side, usize)> = Vec::new();
        let count = j.nodes[*n].ports.len();
        for i in 0..count {
            // `list[i]`: the TS indexes the side list by port index.
            let Some(&side) = list.get(i) else {
                continue;
            };
            let k = list.iter().filter(|&&s| s == side).count();
            let at = match seen.iter_mut().find(|(s, _)| *s == side) {
                Some((_, c)) => {
                    let v = *c;
                    *c += 1;
                    v
                }
                None => {
                    seen.push((side, 1));
                    0
                }
            };
            let (x, y) = fixed_at(
                side,
                at,
                k,
                shape.width,
                shape.height,
                anchor_y,
                graph.spacing.edge,
            );
            j.nodes[*n].ports[i].at = Some((x, y));
        }
    }
    Ok(ends)
}

/// `Again`: what a first layout found for the second.
#[derive(Default)]
struct Again {
    /// Room each titled group with ports needs on either side (`titleRoom`).
    grow: Vec<(String, f64)>,
    /// The nodes whose ends are pinned (`crowding`).
    pins: Pinned,
}

/// `clearEdgeLength`: the edge length stress and radial need to keep nodes apart (#417).
fn clear_edge_length(graph: &LayoutGraph) -> f64 {
    let widest = graph.nodes.iter().fold(0.0, |m, n| js_max(m, n.width));
    let tallest = graph.nodes.iter().fold(0.0, |m, n| js_max(m, n.height));
    let pitch = widest + tallest + graph.spacing.node;
    let mut degree: HashMap<&str, usize> = HashMap::new();
    for e in &graph.edges {
        for end in [e.source.as_str(), e.target.as_str()] {
            *degree.entry(end).or_insert(0) += 1;
        }
    }
    let most = degree.values().copied().max().unwrap_or(0);
    if most > 2 {
        js_max(
            pitch,
            pitch / (2.0 * crate::fdlibm::sin(std::f64::consts::PI / most as f64)),
        )
    } else {
        pitch
    }
}

/// `loopRoom`: self-loops under ELK layered get the graph's `loop` reach (D719).
fn loop_room(graph: &LayoutGraph, j: &mut JGraph, nodes: &HashMap<&str, usize>, layered: bool) {
    if !layered {
        return;
    }
    let m = graph.metrics.unwrap_or(PX_ENGINE);
    let mut looped: Vec<&str> = Vec::new();
    for e in &graph.edges {
        if e.source == e.target && !looped.contains(&e.source.as_str()) {
            looped.push(e.source.as_str());
        }
    }
    for id in looped {
        let Some(&n) = nodes.get(id) else {
            continue;
        };
        let o = &mut j.nodes[n].options;
        o.set(
            "elk.spacing.individual",
            format!(
                "spacing.nodeSelfLoop:{};,;spacing.edgeLabel:{}",
                js_number(m.r#loop),
                js_number(m.loop_gap)
            ),
        );
        o.set("elk.portAlignment.north", "JUSTIFIED".into());
        o.set("elk.portAlignment.south", "JUSTIFIED".into());
    }
}

fn title_low(g: &LayoutGroup) -> bool {
    g.title_position.is_some_and(TitlePosition::low)
}

/// `titleHeights`: the room a group's title takes above and below its content.
fn title_heights(g: &LayoutGroup) -> (f64, f64) {
    let height = g.title.map_or(0.0, |t| t.height);
    if title_low(g) {
        (0.0, height)
    } else {
        (height, 0.0)
    }
}

/// `toElkGraph`: builds the ELK graph for `graph`. A second pass gets what the first found.
fn to_elk_graph<'g>(
    graph: &'g LayoutGraph,
    algorithm: ElkAlgorithm,
    elk: &ElkConfig,
    again: &Again,
) -> Result<Built<'g>, LayoutError> {
    check_anchors(graph)?;
    let layered = algorithm == ElkAlgorithm::Layered;
    let tree = tree_of(graph);
    check_tree(graph, &tree)?;
    let mut spacing = Options::default();
    spacing.set("elk.algorithm", algorithm.as_str().into());
    spacing.set("elk.spacing.nodeNode", js_number(graph.spacing.node));
    spacing.set(
        "elk.layered.spacing.nodeNodeBetweenLayers",
        js_number(graph.spacing.rank),
    );
    spacing.set("elk.spacing.edgeEdge", js_number(graph.spacing.edge));
    spacing.set(
        "elk.layered.spacing.edgeNodeBetweenLayers",
        js_number(LAST_LEG),
    );
    match algorithm {
        ElkAlgorithm::Stress => spacing.set(
            "elk.stress.desiredEdgeLength",
            js_number(clear_edge_length(graph)),
        ),
        ElkAlgorithm::Radial => {
            spacing.set("elk.radial.radius", js_number(clear_edge_length(graph)))
        }
        _ => {}
    }
    let pad = graph.diagram_padding.unwrap_or(0.0);
    let mut root_opts = spacing.clone();
    root_opts.set("elk.direction", dir_name(graph.direction).into());
    root_opts.set("elk.hierarchyHandling", "INCLUDE_CHILDREN".into());
    for (k, v) in root_options(elk) {
        root_opts.set_opt(k, v);
    }
    for (k, v) in FIXED_ROOT {
        root_opts.set(k, v.into());
    }
    root_opts.set("elk.json.shapeCoords", "ROOT".into());
    root_opts.set("elk.json.edgeCoords", "ROOT".into());
    root_opts.set("elk.padding", padding(pad, pad, pad, pad));
    let mut j = JGraph::default();
    j.nodes.push(JNode {
        id: ROOT.into(),
        group: true,
        options: root_opts,
        ..JNode::default()
    });
    let mut nodes: HashMap<&str, usize> = HashMap::new();
    nodes.insert(ROOT, 0);
    let handling = hierarchy_handling(graph, &tree);
    let by_id: HashMap<&str, &LayoutGroup> =
        graph.groups.iter().map(|g| (g.id.as_str(), g)).collect();
    // The direction a group's contents run in.
    let mut flow: HashMap<&str, Dir> = HashMap::new();
    let mut flow_of = |id: Option<&str>| -> Dir {
        let mut chain: Vec<&str> = Vec::new();
        let mut at = id;
        let mut dir = graph.direction;
        // Walk up until a known or own direction, bounded by the tree size.
        while let Some(i) = at {
            if let Some(&d) = flow.get(i) {
                dir = d;
                break;
            }
            let Some((&key, g)) = by_id.get_key_value(i) else {
                break;
            };
            if handling.get(i) == Some(&Handling::Separate) {
                if let Some(d) = g.direction {
                    chain.push(key);
                    dir = d;
                    break;
                }
            }
            chain.push(key);
            if chain.len() > graph.groups.len() + 1 {
                break;
            }
            at = g.parent.as_deref();
        }
        for i in chain {
            flow.entry(i).or_insert(dir);
        }
        dir
    };
    let separate = |id: Option<&str>| -> bool {
        let mut at = id;
        let mut steps = 0;
        while let Some(i) = at {
            match handling.get(i) {
                Some(h) => return *h == Handling::Separate,
                None => {
                    steps += 1;
                    if steps > graph.groups.len() + 1 {
                        return false;
                    }
                    at = by_id.get(i).and_then(|g| g.parent.as_deref());
                }
            }
        }
        false
    };
    for g in &graph.groups {
        let tw = g.title.map_or(0.0, |t| t.width);
        let p = g.padding;
        let (above, below) = title_heights(g);
        let extra = again
            .grow
            .iter()
            .find(|(id, _)| *id == g.id)
            .map_or(0.0, |(_, v)| *v);
        let mut o = spacing.clone();
        o.set("elk.direction", dir_name(flow_of(Some(&g.id))).into());
        if let Some(h) = handling.get(g.id.as_str()) {
            o.set(
                "elk.hierarchyHandling",
                match h {
                    Handling::Separate => "SEPARATE_CHILDREN",
                    Handling::Include => "INCLUDE_CHILDREN",
                }
                .into(),
            );
        }
        for (k, v) in group_options(elk, separate(Some(&g.id))) {
            o.set_opt(k, v);
        }
        for (k, v) in FIXED_GROUP {
            o.set(k, v.into());
        }
        o.set(
            "elk.padding",
            padding(
                p.top + above,
                p.right + extra,
                p.bottom + below,
                p.left + extra,
            ),
        );
        if tw > 0.0 {
            o.set("elk.nodeSize.constraints", "[MINIMUM_SIZE]".into());
            o.set(
                "elk.nodeSize.minimum",
                format!("({}, 0)", js_number(tw + p.left + p.right)),
            );
        }
        nodes.insert(g.id.as_str(), j.nodes.len());
        j.nodes.push(JNode {
            id: g.id.clone(),
            group: true,
            options: o,
            ..JNode::default()
        });
    }
    for n in &graph.nodes {
        nodes.insert(n.id.as_str(), j.nodes.len());
        j.nodes.push(JNode {
            id: n.id.clone(),
            width: Some(n.width),
            height: Some(n.height),
            ..JNode::default()
        });
    }
    // Children in input order: groups first, then nodes.
    let items = graph
        .groups
        .iter()
        .map(|g| (g.id.as_str(), g.parent.as_deref()))
        .chain(
            graph
                .nodes
                .iter()
                .map(|n| (n.id.as_str(), n.parent.as_deref())),
        )
        .collect::<Vec<_>>();
    for &(id, parent) in &items {
        let p = *nodes
            .get(parent.unwrap_or(ROOT))
            .ok_or_else(|| LayoutError::new(format!("layout: unknown parent of '{id}'")))?;
        if !j.nodes[p].group {
            return Err(LayoutError::new(format!(
                "layout: the parent of '{id}' is no group"
            )));
        }
        let c = nodes[id];
        j.nodes[p].children.push(c);
    }

    if elk
        .keep_entry_node_on_top
        .as_ref()
        .is_some_and(|v| v.truthy())
    {
        let ends: Vec<EdgeEnds<'_>> = graph
            .edges
            .iter()
            .map(|e| EdgeEnds {
                source: &e.source,
                target: &e.target,
            })
            .collect();
        let entries = find_cyclic_entry_nodes(&items, &ends);
        // In declaration order, so the options keep the TS insertion order.
        for &(id, _) in &items {
            if entries.contains(id) {
                let n = nodes[id];
                j.nodes[n]
                    .options
                    .set("elk.layered.layering.layerConstraint", "FIRST".into());
            }
        }
    }

    let plain: Vec<EdgeEnds<'_>> = graph
        .edges
        .iter()
        .map(|e| EdgeEnds {
            source: &e.source,
            target: &e.target,
        })
        .collect();
    let flags = if matches!(
        elk.orient_feedback_edges,
        Some(crate::v13::core::config::Value::Bool(false))
    ) {
        vec![false; graph.edges.len()]
    } else {
        find_subgraph_feedback_edges(&plain, &tree)
    };
    let ends: Vec<EdgeEnds<'_>> = plain
        .iter()
        .zip(&flags)
        .map(|(e, &f)| {
            if f {
                EdgeEnds {
                    source: e.target,
                    target: e.source,
                }
            } else {
                *e
            }
        })
        .collect();

    let sides = end_sides(graph, &tree, layered, &mut flow_of);
    let elk_ends = side_ports(graph, &mut j, &nodes, &sides, &flags, &again.pins)?;
    loop_room(graph, &mut j, &nodes, layered);

    let mut edge_of = vec![0; graph.edges.len()];
    for index in order_nested_edge_ends(&ends, &tree) {
        let e = &graph.edges[index];
        let turned = flags[index];
        let mut labels = Vec::new();
        for (kind, size) in [
            (Kind::Label, e.label),
            (Kind::Start, e.start_label),
            (Kind::End, e.end_label),
        ] {
            let Some(size) = size else {
                continue;
            };
            let marker = match kind {
                Kind::Label => None,
                Kind::Start => e.start_marker,
                Kind::End => e.end_marker,
            };
            let room = marker.map_or(0.0, |m| m.width);
            let placement = match (kind, turned) {
                (Kind::Label, _) => "CENTER",
                (Kind::Start, false) | (Kind::End, true) => "TAIL",
                (Kind::End, false) | (Kind::Start, true) => "HEAD",
            };
            let mut options = Options::default();
            options.set("elk.edgeLabels.placement", placement.into());
            if kind == Kind::Label {
                options.set("elk.edgeLabels.inline", "true".into());
            }
            labels.push(JLabel {
                text: kind.code(),
                width: size.width + room,
                height: size.height + room,
                options,
                laid: None,
            });
        }
        let (source, target) = elk_ends[index].clone();
        let ji = j.edges.len();
        j.edges.push(JEdge {
            id: e.id.clone(),
            source,
            target,
            labels,
            sections: Vec::new(),
        });
        let holder = find_common_ancestor(&e.source, &e.target, &tree);
        let h = *nodes
            .get(holder)
            .ok_or_else(|| LayoutError::new(format!("layout: unknown group '{holder}'")))?;
        j.nodes[h].edges.push(ji);
        edge_of[index] = ji;
    }
    Ok(Built {
        j,
        layered,
        nodes,
        edges: edge_of,
        reversed: flags,
    })
}

fn centre(r: &Rect) -> Point {
    Point {
        x: r.x + r.width / 2.0,
        y: r.y + r.height / 2.0,
    }
}

/// `border`: where the segment from the centre of `r` towards `to` leaves `r`.
fn border(r: &Rect, to: Point) -> Point {
    let c = centre(r);
    let dx = to.x - c.x;
    let dy = to.y - c.y;
    if dx == 0.0 && dy == 0.0 {
        return Point {
            x: c.x,
            y: r.y + r.height,
        };
    }
    let t = box_exit(r.width / 2.0, r.height / 2.0, dx, dy);
    Point {
        x: c.x + dx * t,
        y: c.y + dy * t,
    }
}

/// `routePoints`: the route's points, each with the axis the route runs along into it.
fn route_points(points: &[Point]) -> Vec<RoutePoint> {
    // `!(|dy| >= |dx|)`: also horizontal where either is NaN.
    let axis_h = |a: Point, b: Point| {
        !matches!(
            (b.y - a.y).abs().partial_cmp(&(b.x - a.x).abs()),
            Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
        )
    };
    (0..points.len())
        .map(|i| {
            let (a, b) = if i == 0 {
                (points[0], points[1.min(points.len() - 1)])
            } else {
                (points[i - 1], points[i])
            };
            RoutePoint {
                x: points[i].x,
                y: points[i].y,
                h: axis_h(a, b),
            }
        })
        .collect()
}

/// `pointAlong`: a point `along` (0–1) the polyline, by length.
fn point_along(points: &[Point], along: f64) -> Point {
    let lengths: Vec<f64> = points
        .windows(2)
        .map(|w| hypot(w[1].x - w[0].x, w[1].y - w[0].y))
        .collect();
    let mut left = lengths.iter().fold(0.0, |a, b| a + b) * along;
    for (i, &len) in lengths.iter().enumerate() {
        if left <= len && len > 0.0 {
            let (a, b) = (points[i], points[i + 1]);
            return Point {
                x: a.x + ((b.x - a.x) * left) / len,
                y: a.y + ((b.y - a.y) * left) / len,
            };
        }
        left -= len;
    }
    points[points.len() - 1]
}

fn near(r: &Rect, p: Point) -> bool {
    let slack = 1.0;
    p.x >= r.x - slack
        && p.x <= r.x + r.width + slack
        && p.y >= r.y - slack
        && p.y <= r.y + r.height + slack
}

/// `elkRoute`: the route ELK gave the edge, every section joined, source to target.
fn elk_route(built: &Built<'_>, index: usize) -> Vec<Point> {
    let je = &built.j.edges[built.edges[index]];
    let mut points: Vec<Point> = Vec::new();
    for (i, s) in je.sections.iter().enumerate() {
        points.extend_from_slice(if i == 0 { &s[..] } else { &s[1..] });
    }
    if built.reversed[index] {
        points.reverse();
    }
    points
}

/// `joins`: whether `points` is a route from the box `from` to the box `to`.
fn joins(points: &[Point], from: Option<&Rect>, to: Option<&Rect>) -> bool {
    points.len() >= 2
        && from.is_none_or(|r| near(r, points[0]))
        && to.is_none_or(|r| near(r, points[points.len() - 1]))
}

/// `innermostFirst`: group ids, innermost first (a stable sort by depth).
fn innermost_first<'a>(graph: &'a LayoutGraph, tree: &Tree<'a>) -> Vec<&'a str> {
    let mut v: Vec<(&str, usize)> = graph
        .groups
        .iter()
        .map(|g| (g.id.as_str(), chain_of(tree, &g.id).len()))
        .collect();
    v.sort_by_key(|b| std::cmp::Reverse(b.1));
    v.into_iter().map(|(id, _)| id).collect()
}

/// `widenForTitles`: widens frames narrower than their titles (or a grown child frame), about
/// their centres. Returns each widened group's frame before it grew.
fn widen_for_titles<'a>(
    graph: &'a LayoutGraph,
    rects: &mut HashMap<&'a str, Rect>,
    tree: &Tree<'a>,
) -> HashMap<&'a str, Rect> {
    let mut before = HashMap::new();
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for (id, parent) in graph
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.parent.as_deref()))
        .chain(
            graph
                .groups
                .iter()
                .map(|g| (g.id.as_str(), g.parent.as_deref())),
        )
    {
        if let Some(p) = parent {
            children.entry(p).or_default().push(id);
        }
    }
    for id in innermost_first(graph, tree) {
        let Some(g) = graph.groups.iter().find(|x| x.id == id) else {
            continue;
        };
        let Some(&r) = rects.get(id) else {
            continue;
        };
        let (left, right) = (g.padding.left, g.padding.right);
        let need = g.title.map_or(0.0, |t| t.width) + left + right;
        let mid = r.x + r.width / 2.0;
        let mut x0 = js_min(r.x, mid - need / 2.0);
        let mut x1 = js_max(r.x + r.width, mid + need / 2.0);
        for c in children.get(id).map(Vec::as_slice).unwrap_or(&[]) {
            let Some(cr) = rects.get(c) else {
                continue;
            };
            x0 = js_min(x0, cr.x - left);
            x1 = js_max(x1, cr.x + cr.width + right);
        }
        if x0 < r.x || x1 > r.x + r.width {
            before.insert(id, r);
            rects.insert(
                id,
                Rect {
                    x: x0,
                    width: x1 - x0,
                    ..r
                },
            );
        }
    }
    before
}

/// `extendEnd`: moves a route end that sat on a widened frame's old side out to the new one.
fn extend_end(points: &mut Vec<Point>, start: bool, old: Option<&Rect>, now: &Rect) {
    let Some(old) = old else {
        return;
    };
    let i = if start { 0 } else { points.len() - 1 };
    let p = points[i];
    let x = if (p.x - old.x).abs() < 0.5 {
        now.x
    } else if (p.x - (old.x + old.width)).abs() < 0.5 {
        now.x + now.width
    } else {
        return;
    };
    let stub = Point { x, y: p.y };
    if start {
        points.insert(0, stub);
    } else {
        points.push(stub);
    }
}

/// `elkLabel`: the centre of an edge label as ELK placed it, root coordinates.
fn elk_label(built: &Built<'_>, index: usize, kind: Kind) -> Option<Point> {
    let je = &built.j.edges[built.edges[index]];
    let l = je.labels.iter().find(|l| l.text == kind.code())?;
    let (x, y, w, h) = l.laid?;
    Some(Point {
        x: x + w / 2.0,
        y: y + h / 2.0,
    })
}

struct Route {
    points: Vec<Point>,
    placed_by_elk: bool,
}

/// `titleCentre`: where a group's title is drawn.
fn title_centre(g: &LayoutGroup, r: &Rect) -> Point {
    let p = g.padding;
    let (width, height) = g.title.map_or((0.0, 0.0), |t| (t.width, t.height));
    let low = title_low(g);
    let drop = (if low { p.bottom } else { p.top }) / 2.0 + height / 2.0;
    let mut x = r.x + r.width / 2.0;
    if matches!(
        g.title_position,
        Some(TitlePosition::TopLeft | TitlePosition::BottomLeft)
    ) {
        x = r.x + p.left + width / 2.0;
    }
    if matches!(
        g.title_position,
        Some(TitlePosition::TopRight | TitlePosition::BottomRight)
    ) {
        x = r.x + r.width - p.right - width / 2.0;
    }
    Point {
        x,
        y: if low {
            r.y + r.height - drop
        } else {
            r.y + drop
        },
    }
}

/// `FLAT`: node shapes whose top and bottom are straight.
fn flat(shape: Option<&str>) -> bool {
    matches!(shape, None | Some("rect" | "rounded"))
}

fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

fn read_model(graph: &LayoutGraph, built: &Built<'_>, elk: &ElkConfig) -> LayoutModel {
    let tree = tree_of(graph);
    let mut rects: HashMap<&str, Rect> = HashMap::new();
    for (&id, &n) in &built.nodes {
        if id != ROOT {
            let (x, y, w, h) = built.j.nodes[n].laid;
            rects.insert(
                id,
                Rect {
                    x,
                    y,
                    width: w,
                    height: h,
                },
            );
        }
    }
    let elk_rects = rects.clone();
    let widened = widen_for_titles(graph, &mut rects, &tree);

    let mut routes: Vec<Route> = Vec::with_capacity(graph.edges.len());
    for (i, e) in graph.edges.iter().enumerate() {
        let from = elk_rects.get(e.source.as_str());
        let to = elk_rects.get(e.target.as_str());
        let elk_points = elk_route(built, i);
        let routed = joins(&elk_points, from, to);
        let mut points = if routed {
            elk_points
        } else {
            let (Some(from), Some(to)) = (from, to) else {
                routes.push(Route {
                    points: vec![Point::default(), Point::default()],
                    placed_by_elk: false,
                });
                continue;
            };
            vec![border(from, centre(to)), border(to, centre(from))]
        };
        if let Some(now) = rects.get(e.source.as_str()) {
            extend_end(&mut points, true, widened.get(e.source.as_str()), now);
        }
        if let Some(now) = rects.get(e.target.as_str()) {
            extend_end(&mut points, false, widened.get(e.target.as_str()), now);
        }
        routes.push(Route {
            points,
            placed_by_elk: routed && built.layered,
        });
    }

    // `straighten`.
    let jogs = !matches!(
        elk.straighten_edges,
        Some(crate::v13::core::config::Value::Bool(false))
    );
    let mut label_moved: HashMap<usize, Point> = {
        let mut items: Vec<RouteEdge<'_>> = graph
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let r = &routes[i];
                let c = if r.placed_by_elk && e.label.is_some() {
                    elk_label(built, i, Kind::Label)
                } else {
                    None
                };
                RouteEdge {
                    source: &e.source,
                    target: &e.target,
                    points: r.points.clone(),
                    label: match (c, e.label) {
                        (Some(c), Some(l)) => Some((c, l.width, l.height)),
                        _ => None,
                    },
                    fixed: !r.placed_by_elk || e.source == e.target,
                    start_label: e.start_label.is_some(),
                    end_label: e.end_label.is_some(),
                }
            })
            .collect();
        let free = |id: &str| {
            built.nodes.get(id).is_some_and(|&n| {
                let jn = &built.j.nodes[n];
                movable(
                    jn.group,
                    jn.options.get("elk.portConstraints") == Some("FIXED_POS"),
                )
            })
        };
        let moved = straighten_routes(
            &mut items,
            jogs,
            graph.spacing.edge,
            &mut rects,
            &free,
            CORNER,
        );
        for (r, item) in routes.iter_mut().zip(items) {
            r.points = item.points;
        }
        moved
    };

    // `offTitles`.
    if built.layered {
        let titles: Vec<Bx> = graph
            .groups
            .iter()
            .filter_map(|g| {
                let t = g.title?;
                if !truthy(t.width) || !truthy(t.height) {
                    return None;
                }
                let c = title_centre(g, rects.get(g.id.as_str())?);
                let (w, h) = (t.width / 2.0, t.height / 2.0);
                Some(Bx {
                    x1: c.x - w,
                    y1: c.y - h,
                    x2: c.x + w,
                    y2: c.y + h,
                })
            })
            .collect();
        if !titles.is_empty() {
            let nodes: Vec<SlideNode<'_>> = graph
                .nodes
                .iter()
                .map(|n| {
                    let r = rects.get(n.id.as_str()).copied().unwrap_or_default();
                    SlideNode {
                        id: &n.id,
                        bx: Bx {
                            x1: r.x,
                            y1: r.y,
                            x2: r.x + r.width,
                            y2: r.y + r.height,
                        },
                        flat: flat(n.shape.as_deref()),
                    }
                })
                .collect();
            let mut index: Vec<usize> = Vec::new();
            let mut edges: Vec<SlideEdge<'_>> = Vec::new();
            for (i, e) in graph.edges.iter().enumerate() {
                if !routes[i].placed_by_elk {
                    continue;
                }
                let c = if e.label.is_some() {
                    label_moved
                        .get(&i)
                        .copied()
                        .or_else(|| elk_label(built, i, Kind::Label))
                } else {
                    None
                };
                index.push(i);
                edges.push(SlideEdge {
                    source: &e.source,
                    target: &e.target,
                    points: routes[i].points.clone(),
                    label: match (c, e.label) {
                        (Some(c), Some(l)) => Some(SlideLabel {
                            x: c.x,
                            y: c.y,
                            width: l.width,
                            height: l.height,
                        }),
                        _ => None,
                    },
                });
            }
            for k in slide_off_titles(&mut edges, &titles, &nodes) {
                let i = index[k];
                routes[i].points = std::mem::take(&mut edges[k].points);
                if let Some(l) = edges[k].label {
                    label_moved.insert(i, Point { x: l.x, y: l.y });
                }
            }
        }
    }

    // `extent`.
    let pad = graph.diagram_padding.unwrap_or(0.0);
    let mut min_x = pad;
    let mut min_y = pad;
    let mut max_x = 0.0;
    let mut max_y = 0.0;
    let mut take = |x: f64, y: f64| {
        min_x = js_min(min_x, x);
        min_y = js_min(min_y, y);
        max_x = js_max(max_x, x);
        max_y = js_max(max_y, y);
    };
    for r in rects.values() {
        take(r.x, r.y);
        take(r.x + r.width, r.y + r.height);
    }
    for (i, e) in graph.edges.iter().enumerate() {
        if let (Some(c), Some(l)) = (label_moved.get(&i), e.label) {
            let x = c.x - l.width / 2.0;
            let y = c.y - l.height / 2.0;
            take(x, y);
            take(x + l.width, y + l.height);
        }
    }
    for r in &routes {
        for p in &r.points {
            take(p.x, p.y);
        }
    }
    let dx = pad - min_x;
    let dy = pad - min_y;
    let root = &built.j.nodes[0];
    let width = js_max(root.laid.2, max_x + pad) + dx;
    let height = js_max(root.laid.3, max_y + pad) + dy;
    let at = |p: Point| Point {
        x: p.x + dx,
        y: p.y + dy,
    };

    let mut nodes = IdMap::with_capacity(graph.nodes.len());
    for n in &graph.nodes {
        let r = rects.get(n.id.as_str()).copied().unwrap_or_default();
        let c = at(centre(&r));
        nodes.set(
            &n.id,
            LayoutModelNode {
                x: c.x,
                y: c.y,
                width: r.width,
                height: r.height,
            },
        );
    }
    let mut groups = IdMap::with_capacity(graph.groups.len());
    for g in &graph.groups {
        let r = rects.get(g.id.as_str()).copied().unwrap_or_default();
        let c = at(centre(&r));
        groups.set(
            &g.id,
            LayoutModelGroup {
                x: c.x,
                y: c.y,
                width: r.width,
                height: r.height,
                title: at(title_centre(g, &r)),
            },
        );
    }
    let mut edges = IdMap::with_capacity(graph.edges.len());
    for (i, e) in graph.edges.iter().enumerate() {
        let Route {
            points,
            placed_by_elk,
        } = &routes[i];
        let placed =
            |kind: Kind, size: Option<crate::v13::core::layout::types::Size>, along: f64| {
                size?;
                let by_elk = if *placed_by_elk {
                    (if kind == Kind::Label {
                        label_moved.get(&i).copied()
                    } else {
                        None
                    })
                    .or_else(|| elk_label(built, i, kind))
                } else {
                    None
                };
                let c = by_elk.unwrap_or_else(|| point_along(points, along));
                Some(at(if kind == Kind::Label {
                    off_head(points, c, graph.head_room.unwrap_or(0.0) / 2.0, e.heads)
                } else {
                    c
                }))
            };
        let named = if *placed_by_elk { e.sides } else { None };
        let side_at = |id: &str, p: Point| rects.get(id).map_or(Side::Top, |r| side_of(r, p));
        let ports = (
            named
                .and_then(|n| n.source)
                .unwrap_or_else(|| side_at(&e.source, points[0])),
            named
                .and_then(|n| n.target)
                .unwrap_or_else(|| side_at(&e.target, points[points.len() - 1])),
        );
        let shifted: Vec<Point> = points.iter().map(|&p| at(p)).collect();
        edges.set(
            &e.id,
            LayoutModelEdge {
                points: route_points(&shifted),
                label: placed(Kind::Label, e.label, 0.5),
                start_label: placed(Kind::Start, e.start_label, 0.1),
                end_label: placed(Kind::End, e.end_label, 0.9),
                ports,
                curve: None,
                radius: None,
            },
        );
    }
    LayoutModel {
        width,
        height,
        nodes,
        edges,
        groups,
        direction: graph.direction,
    }
}

/// `titleRoom`: groups with ports that ELK laid out narrower than their titles.
fn title_room(graph: &LayoutGraph, built: &Built<'_>) -> Vec<(String, f64)> {
    let mut grow = Vec::new();
    for g in &graph.groups {
        let n = built.node(&g.id);
        let need = g.title.map_or(0.0, |t| t.width) + g.padding.left + g.padding.right - n.laid.2;
        if !n.ports.is_empty() && need > 0.0 {
            match grow
                .iter_mut()
                .find(|(id, _): &&mut (String, f64)| *id == g.id)
            {
                Some((_, v)) => *v = need / 2.0,
                None => grow.push((g.id.clone(), need / 2.0)),
            }
        }
    }
    grow
}

/// `crowding`: the nodes whose ends ELK laid out too close for their arrowheads.
fn crowding(graph: &LayoutGraph, built: &Built<'_>) -> Pinned {
    if !built.layered {
        return Pinned::new();
    }
    let mut skip: HashSet<&str> = graph.groups.iter().map(|g| g.id.as_str()).collect();
    let mut boxes: HashMap<&str, Rect> = HashMap::new();
    for n in &graph.nodes {
        let laid = built.node(&n.id);
        if !laid.ports.is_empty() {
            skip.insert(n.id.as_str());
        }
        boxes.insert(
            n.id.as_str(),
            Rect {
                x: laid.laid.0,
                y: laid.laid.1,
                width: n.width,
                height: n.height,
            },
        );
    }
    let mut routes: HashMap<&str, Vec<Point>> = HashMap::new();
    for (i, e) in graph.edges.iter().enumerate() {
        let points = elk_route(built, i);
        if joins(
            &points,
            boxes.get(e.source.as_str()),
            boxes.get(e.target.as_str()),
        ) {
            routes.insert(e.id.as_str(), points);
        }
    }
    crowded_ends(&graph.edges, &boxes, &routes, &skip)
}

/// `isOneTree`: whether `elk.radial` can lay the graph out.
fn is_one_tree(graph: &LayoutGraph) -> bool {
    if !graph.groups.is_empty() {
        return false;
    }
    let mut parent: HashMap<&str, &str> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    for e in &graph.edges {
        if e.source == e.target || parent.contains_key(e.target.as_str()) {
            return false;
        }
        parent.insert(e.target.as_str(), e.source.as_str());
        order.push(e.target.as_str());
    }
    for start in order {
        let mut seen: HashSet<&str> = HashSet::new();
        seen.insert(start);
        let mut at = parent.get(start).copied();
        while let Some(a) = at {
            if !seen.insert(a) {
                return false;
            }
            at = parent.get(a).copied();
        }
    }
    graph.nodes.len() as f64 - graph.edges.len() as f64 <= 1.0
}

/// `ELK_RADIAL_NOT_A_TREE`.
pub(crate) const ELK_RADIAL_NOT_A_TREE: &str = "elk.radial needs one tree (connected, no cycle, one parent per node, no subgraph), and this graph is not one, so it is drawn with layered.";

/// `elkEngine(algorithm)`: lays `graph` out with ELK and the `elk` config section `elk`.
/// Where Mermaid falls back to core's `layered` (`elk.radial` on a graph that is not one tree)
/// a warning goes to `warnings`; an algorithm the crate's ELK port lacks is laid out with
/// `layered` too.
pub(crate) fn elk_engine(
    graph: &LayoutGraph,
    algorithm: ElkAlgorithm,
    elk: &ElkConfig,
    warnings: &mut Vec<LayoutWarning>,
) -> Result<LayoutModel, LayoutError> {
    if algorithm == ElkAlgorithm::Radial && !is_one_tree(graph) {
        if !warnings.iter().any(|w| w.code == "ELK_RADIAL_NOT_A_TREE") {
            warnings.push(LayoutWarning {
                code: "ELK_RADIAL_NOT_A_TREE",
                message: ELK_RADIAL_NOT_A_TREE.into(),
            });
        }
        return layered_engine(graph);
    }
    if !algorithm.ported() {
        return fall_back(graph);
    }
    let mut built = to_elk_graph(graph, algorithm, elk, &Again::default())?;
    if !supported(&built) || !run(&mut built)? {
        return fall_back(graph);
    }
    let grow = title_room(graph, &built);
    let pins = crowding(graph, &built);
    if !grow.is_empty() || !pins.is_empty() {
        built = to_elk_graph(graph, algorithm, elk, &Again { grow, pins })?;
        if !run(&mut built)? {
            return fall_back(graph);
        }
    }
    Ok(read_model(graph, &built, elk))
}

#[cfg(test)]
thread_local! {
    /// Set when the last call fell back to core's `layered` for want of an ELK part.
    pub(crate) static FELL_BACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Core's `layered`, for a graph that needs a part of ELK the crate's port lacks.
fn fall_back(graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    #[cfg(test)]
    FELL_BACK.with(|f| f.set(true));
    layered_engine(graph)
}

/// Whether the crate's ELK Layered port has the strategies the graph's options select: it has
/// depth-first cycle breaking, network-simplex layering, layer-sweep crossing minimisation and
/// Brandes-Koepf placement, without merged edges or node model order in crossing
/// minimisation (the `default` preset's choices).
fn supported(built: &Built<'_>) -> bool {
    use crate::elk::layered::options::{
        CrossingMinimizationStrategy, CycleBreakingStrategy, LayeringStrategy,
        NodePlacementStrategy,
    };
    use crate::elk::layered::props::{
        ConsiderModelOrderCrossingCounterNodeInfluence,
        ConsiderModelOrderCrossingCounterPortInfluence, CrossingMinimizationForceNodeModelOrder,
        CrossingMinimizationStrategyProp, CycleBreakingStrategyProp, LayeringStrategyProp,
        MergeEdges, NodePlacementStrategyProp, Props,
    };
    if !built.layered {
        return true;
    }
    // North/south ports (a port across the flow: top or bottom in `LR`, left or right in `TB`)
    // need ELK's north/south port dummies, and a group laid out on its own with ports and a
    // minimum size the importer's size computation for compound nodes; the port has neither.
    let j = &built.j;
    let mut parent = vec![0usize; j.nodes.len()];
    for (i, n) in j.nodes.iter().enumerate() {
        for &c in &n.children {
            parent[c] = i;
        }
    }
    let across = |dir: Option<&str>, side: &str| match dir {
        Some("RIGHT" | "LEFT") => side == "NORTH" || side == "SOUTH",
        Some("DOWN" | "UP") => side == "EAST" || side == "WEST",
        _ => false,
    };
    let root_dir = j.nodes[0].options.get("elk.direction");
    for (i, n) in j.nodes.iter().enumerate() {
        if n.ports.is_empty() {
            continue;
        }
        if i > 0
            && n.options.get("elk.hierarchyHandling") == Some("SEPARATE_CHILDREN")
            && n.options.get("elk.nodeSize.constraints").is_some()
        {
            return false;
        }
        let dir = j.nodes[parent[i]].options.get("elk.direction");
        for p in &n.ports {
            if let Some(side) = p.options.get("elk.port.side") {
                if across(dir, side) || across(root_dir, side) {
                    return false;
                }
            }
        }
    }
    built.j.nodes.iter().filter(|n| n.group).all(|n| {
        let mut props = Props::default();
        for (k, v) in &n.options.0 {
            crate::elk::mermaid::elk_options::set_option(&mut props, k, v);
        }
        props.get::<CycleBreakingStrategyProp>() == CycleBreakingStrategy::DepthFirst
            && props.get::<LayeringStrategyProp>() == LayeringStrategy::NetworkSimplex
            && props.get::<CrossingMinimizationStrategyProp>()
                == CrossingMinimizationStrategy::LayerSweep
            && props.get::<NodePlacementStrategyProp>() == NodePlacementStrategy::BrandesKoepf
            && !props.get::<MergeEdges>()
            && !props.get::<CrossingMinimizationForceNodeModelOrder>()
            && props.get::<ConsiderModelOrderCrossingCounterNodeInfluence>() == 0.0
            && props.get::<ConsiderModelOrderCrossingCounterPortInfluence>() == 0.0
    })
}

/// `layoutSync`, with the crate's ELK port: `Ok(false)` when the graph needs a part of ELK
/// Layered the port lacks (north/south port dummies, hyperedge merging), which it reports by
/// panicking; the caller then lays the graph out with core's `layered`.
fn run(built: &mut Built<'_>) -> Result<bool, LayoutError> {
    let j = &mut built.j;
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| graph::layout_sync(j))) {
        Ok(r) => r.map(|()| true).map_err(LayoutError::new),
        Err(_) => Ok(false),
    }
}
