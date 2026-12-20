//! Ports `packages/core/src/layout/layered/compound.ts` and
//! `compound-state.ts` (Mermaid 13.0.0): a graph whose nodes may be nested
//! in groups, laid out level by level with [`layered`](super::layered),
//! and the state record its phases share.

use super::super::types::Dir;
use super::super::units::LayoutMetrics;
use super::compound_layer::order_by_flat_layout;
use super::compound_levels::{assign_edges, budget_ports, levels_of};
use super::compound_own::{place_own_edges, place_own_labels, set_up_own_edges, OwnEdge};
use super::compound_place::{hint_ports, place};
use super::crossings::{route_crossings, style_of, Style};
use super::layered::{LEdge, LNode, LayeredOptions, LayeredResult};
use crate::grid::hash::HashMap;

#[derive(Clone, Debug)]
pub(crate) struct CNode {
    pub w: f64,
    pub h: f64,
    pub parent: i32,
    pub is_group: bool,
    pub dir: Option<Dir>,
    pub pad_x: f64,
    pub pad_top: f64,
    pub pad_bottom: f64,
    pub min_w: f64,
    /// A group's title in the bottom padding, not the top.
    pub title_low: bool,
    /// -1 at the left, 0 in the middle, 1 at the right.
    pub title_side: f64,
    /// Declaration order; a group takes the smallest value among its members.
    pub seq: f64,
    /// How much of a side its edges may spread along, across the flow.
    pub span: f64,
    /// Room kept clear around a group's box in its parent, each way.
    pub loop_w: f64,
    pub loop_h: f64,
    /// How far the middle of the room lies from the node's middle.
    pub bias_x: f64,
    pub bias_y: f64,
    pub x: f64,
    pub y: f64,
}

/// An edge-end label's size and the room before it along the edge.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EndRoom {
    pub width: f64,
    pub height: f64,
    pub along: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct CEdge {
    pub src: usize,
    pub dst: usize,
    pub minlen: f64,
    pub label_w: f64,
    pub label_h: f64,
    /// The ends with an arrowhead, as `LEdge.heads`; the target's when absent.
    pub heads: Option<u8>,
    pub start: Option<EndRoom>,
    pub end: Option<EndRoom>,
    /// Where an end with a port (D794) is held, off its node's middle.
    pub src_dx: Option<f64>,
    pub dst_dx: Option<f64>,
    /// x, y, axis triples; axis is 0 where the edge runs vertically into
    /// the point, 1 horizontally.
    pub route: Vec<f64>,
    pub label_x: f64,
    pub label_y: f64,
}

impl CEdge {
    pub fn new(src: usize, dst: usize) -> CEdge {
        CEdge {
            src,
            dst,
            minlen: 1.0,
            label_w: 0.0,
            label_h: 0.0,
            heads: None,
            start: None,
            end: None,
            src_dx: None,
            dst_dx: None,
            route: Vec::new(),
            label_x: 0.0,
            label_y: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CompoundResult {
    pub width: f64,
    pub height: f64,
}

pub(crate) fn cnode(w: f64, h: f64) -> CNode {
    CNode {
        w,
        h,
        parent: -1,
        is_group: false,
        dir: None,
        pad_x: 0.0,
        pad_top: 0.0,
        pad_bottom: 0.0,
        min_w: 0.0,
        title_low: false,
        title_side: 0.0,
        seq: 0.0,
        span: 0.0,
        loop_w: 0.0,
        loop_h: 0.0,
        bias_x: 0.0,
        bias_y: 0.0,
        x: 0.0,
        y: 0.0,
    }
}

/// Match Mermaid: groups crossed by edges inherit their parent's direction.
pub(crate) fn inherit_crossed_directions(nodes: &mut [CNode], ends: &[(usize, usize)]) {
    let ancestors = |nodes: &[CNode], i: usize| -> Vec<usize> {
        let mut set: Vec<usize> = Vec::new();
        let mut p = nodes[i].parent;
        while p >= 0 && !set.contains(&(p as usize)) {
            set.push(p as usize);
            p = nodes[p as usize].parent;
        }
        set
    };
    for &(src, dst) in ends {
        if src == dst || nodes[src].parent == nodes[dst].parent {
            continue;
        }
        let a = ancestors(nodes, src);
        let b = ancestors(nodes, dst);
        for &g in &a {
            if !b.contains(&g) {
                nodes[g].dir = None;
            }
        }
        for &g in &b {
            if !a.contains(&g) {
                nodes[g].dir = None;
            }
        }
    }
}

pub(crate) type Side = u8;
pub(crate) const TOP: Side = 0;
pub(crate) const RIGHT: Side = 1;
pub(crate) const BOTTOM: Side = 2;
pub(crate) const LEFT: Side = 3;

#[derive(Clone, Debug)]
pub(crate) struct PortEdge {
    pub e: usize,
    pub inner: usize,
    pub out: bool,
    pub side: Side,
    /// 1 for the top port of an edge between this level's group and its own
    /// member (#415).
    pub below: bool,
    /// Cross-flow position outside the group from a previous layout; NaN if unknown.
    pub hint: f64,
    pub px: f64,
    pub py: f64,
    pub route: Vec<f64>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct LevelEdge {
    pub e: usize,
    pub a: usize,
    pub b: usize,
}

/// Where a level's layout is: in the cache of laid-out levels, or its own.
#[derive(Debug)]
pub(crate) enum LaidRef {
    Cached(usize),
    Owned(Laid),
}

/// What `place` needs of a level laid out in its box.
#[derive(Debug)]
pub(crate) struct Frame {
    pub vertical: bool,
    pub flip: bool,
    pub size: LayeredResult,
    pub off_x: f64,
    pub off_y: f64,
    pub laid: LaidRef,
}

#[derive(Debug)]
pub(crate) struct Level {
    pub id: i32,
    pub dir: Dir,
    pub items: Vec<usize>,
    pub edges: Vec<LevelEdge>,
    pub ports: Vec<PortEdge>,
    /// `ei * 2 + (out ? 0 : 1)` → index in `ports`.
    pub port_of: HashMap<usize, usize>,
    pub fit: Option<Frame>,
    /// Edges between the level's group and its own member (#405, #415).
    pub own: Vec<LevelEdge>,
    pub x: f64,
    pub y: f64,
}

impl Level {
    pub fn new(id: i32, dir: Dir) -> Level {
        Level {
            id,
            dir,
            items: Vec::new(),
            edges: Vec::new(),
            ports: Vec::new(),
            port_of: HashMap::default(),
            fit: None,
            own: Vec::new(),
            x: 0.0,
            y: 0.0,
        }
    }

    pub fn port(&self, key: usize) -> &PortEdge {
        &self.ports[self.port_of[&key]]
    }
}

/// A level laid out before, to reuse it when its inputs are the same.
#[derive(Debug)]
pub(crate) struct Laid {
    pub given: Vec<f64>,
    pub lnodes: Vec<LNode>,
    pub ledges: Vec<LEdge>,
    pub size: LayeredResult,
}

/// The flat layout's port hints (`farHint`).
pub(crate) struct Far {
    pub ledge_of: Vec<i32>,
    pub points: Vec<Vec<f64>>,
    pub last: Vec<i32>,
}

/// What one `compound_layout` call works on, built up by its phases.
pub(crate) struct Compound<'a> {
    pub nodes: Vec<CNode>,
    pub edges: Vec<CEdge>,
    pub root_dir: Dir,
    pub opt: &'a LayeredOptions,
    pub m: LayoutMetrics,
    /// Index in `order` of each group's level, the root's at `nodes.len()`.
    pub level_of: Vec<usize>,
    /// The root level, then each group's, outermost first.
    pub order: Vec<Level>,
    pub depth: Vec<i32>,
    pub ports: i64,
    pub loops: Vec<usize>,
    pub stray: Vec<usize>,
    pub own_edges: Vec<OwnEdge>,
    /// Group → indices in `own_edges`, in insertion order.
    pub own_by_group: Vec<(usize, Vec<usize>)>,
    pub own_gap_x: f64,
    pub own_gap_y: f64,
    pub local: Vec<i32>,
    pub ordered: bool,
    pub key: Vec<f64>,
    pub keyed: bool,
    pub flat: bool,
    pub flat_crossings: f64,
    pub far: Option<Far>,
    pub laid: HashMap<i32, Vec<Laid>>,
    pub total: CompoundResult,
}

impl Compound<'_> {
    /// The level of group `id`, or the root's for -1.
    #[inline]
    pub fn level_index(&self, id: i32) -> usize {
        if id < 0 {
            self.level_of[self.nodes.len()]
        } else {
            self.level_of[id as usize]
        }
    }

    pub fn own_of(&self, group: usize) -> Option<&[usize]> {
        self.own_by_group
            .iter()
            .find(|(g, _)| *g == group)
            .map(|(_, v)| v.as_slice())
    }

    /// The edges of the level's layout.
    pub fn frame_ledges(&self, q: usize) -> &[LEdge] {
        let level = &self.order[q];
        match &level.fit.as_ref().expect("placed level").laid {
            LaidRef::Owned(l) => &l.ledges,
            LaidRef::Cached(i) => &self.laid[&level.id][*i].ledges,
        }
    }
}

/// A level's offset and its ports' positions.
type LevelSnapshot = (f64, f64, Vec<(f64, f64)>);

pub(crate) struct Snapshot {
    nodes: Vec<[f64; 4]>,
    edges: Vec<(Vec<f64>, f64, f64)>,
    levels: Vec<LevelSnapshot>,
    total: CompoundResult,
}

pub(crate) fn snapshot(c: &Compound) -> Snapshot {
    Snapshot {
        nodes: c.nodes.iter().map(|n| [n.x, n.y, n.w, n.h]).collect(),
        edges: c
            .edges
            .iter()
            .map(|e| (e.route.clone(), e.label_x, e.label_y))
            .collect(),
        levels: c
            .order
            .iter()
            .map(|l| (l.x, l.y, l.ports.iter().map(|p| (p.px, p.py)).collect()))
            .collect(),
        total: c.total,
    }
}

pub(crate) fn restore(s: Snapshot, c: &mut Compound) -> CompoundResult {
    for (n, &[x, y, w, h]) in c.nodes.iter_mut().zip(&s.nodes) {
        n.x = x;
        n.y = y;
        n.w = w;
        n.h = h;
    }
    for (e, (route, lx, ly)) in c.edges.iter_mut().zip(s.edges) {
        e.route = route;
        e.label_x = lx;
        e.label_y = ly;
    }
    for (level, (x, y, ports)) in c.order.iter_mut().zip(s.levels) {
        level.x = x;
        level.y = y;
        for (port, (px, py)) in level.ports.iter_mut().zip(ports) {
            port.px = px;
            port.py = py;
        }
    }
    s.total
}

/// Appends the point unless it repeats the point the route ends at.
#[inline]
pub(crate) fn append_point(route: &mut Vec<f64>, x: f64, y: f64, a: f64) {
    let len = route.len();
    if len >= 3 && (route[len - 3] - x).abs() < 0.01 && (route[len - 2] - y).abs() < 0.01 {
        return;
    }
    route.extend_from_slice(&[x, y, a]);
}

/// Appends `part`, offset by (`ox`, `oy`), without repeating the point it ends at.
pub(crate) fn append_route(route: &mut Vec<f64>, part: &[f64], ox: f64, oy: f64) {
    let mut i = 0;
    while i + 2 < part.len() {
        append_point(route, part[i] + ox, part[i + 1] + oy, part[i + 2]);
        i += 3;
    }
}

pub(crate) fn start_side(dir: Dir) -> Side {
    match dir {
        Dir::TB => TOP,
        Dir::BT => BOTTOM,
        Dir::LR => LEFT,
        Dir::RL => RIGHT,
    }
}

pub(crate) fn opposite(side: Side) -> Side {
    (side + 2) & 3
}

pub(crate) fn is_vertical(dir: Dir) -> bool {
    matches!(dir, Dir::TB | Dir::BT)
}

/// A port in level `q` where edge `e` crosses the border of `inner`.
pub(crate) fn add_port(level: &mut Level, e: usize, inner: usize, out: bool, a: usize, b: usize) {
    let mut side = TOP;
    if a == b {
        side = if out {
            opposite(start_side(level.dir))
        } else {
            start_side(level.dir)
        };
    }
    let below = a == b && level.id == a as i32 && side == TOP;
    level.ports.push(PortEdge {
        e,
        inner,
        out,
        side,
        below,
        hint: f64::NAN,
        px: 0.0,
        py: 0.0,
        route: Vec::new(),
    });
    level
        .port_of
        .insert(e * 2 + usize::from(!out), level.ports.len() - 1);
}

const MAX_ORDERED_PORTS: i64 = 400;
const MAX_ORDERED_EDGES: usize = 500;
const FLAT_SLACK: f64 = 1.5;
const FLAT_SPARE: f64 = 4.0;

fn is_ordered(c: &Compound) -> bool {
    c.ports > 1 && c.ports <= MAX_ORDERED_PORTS && c.edges.len() <= MAX_ORDERED_EDGES
}

/// Places the levels with the order a flat layout gives, and again with
/// their own when that has fewer crossings. Returns the crossings of what is
/// kept, or -1 where none were counted.
fn choose_order(c: &mut Compound, style: Style) -> i64 {
    c.keyed = c.flat;
    place(c);
    if !c.flat {
        return -1;
    }
    let fan = c.m.fan;
    let mut crossings = route_crossings(&c.nodes, &c.edges, style, fan);
    if crossings as f64 > c.flat_crossings * FLAT_SLACK + FLAT_SPARE {
        let first = snapshot(c);
        c.keyed = false;
        place(c);
        let own = route_crossings(&c.nodes, &c.edges, style, fan);
        if own >= crossings {
            c.keyed = true;
            c.total = restore(first, c);
        } else {
            crossings = own;
        }
    }
    crossings
}

/// Refines port order using routes outside each group.
fn refine_port_order(c: &mut Compound, style: Style, crossings: i64) {
    if !hint_ports(c) {
        return;
    }
    let fan = c.m.fan;
    let before = if crossings >= 0 {
        crossings
    } else {
        route_crossings(&c.nodes, &c.edges, style, fan)
    };
    if before <= 0 {
        return;
    }
    let first = snapshot(c);
    place(c);
    if route_crossings(&c.nodes, &c.edges, style, fan) >= before {
        c.total = restore(first, c);
    }
}

/// A self-loop's label sits right of its node.
fn place_loop_labels(c: &mut Compound) {
    for &ei in &c.loops {
        let node = &c.nodes[c.edges[ei].src];
        let (x, y, w) = (node.x, node.y, node.w);
        let e = &mut c.edges[ei];
        e.label_x = x + w / 2.0 + c.m.loop_label + e.label_w / 2.0;
        e.label_y = y;
    }
}

/// Lays out a graph whose nodes may be nested in groups. Each group is laid
/// out on its own, in its own direction, and then placed in its parent as a
/// single box.
pub(crate) fn compound_layout(
    nodes: &mut Vec<CNode>,
    edges: &mut Vec<CEdge>,
    root_dir: Dir,
    opt: &LayeredOptions,
) -> CompoundResult {
    let n = nodes.len();
    let (level_of, order, depth) = levels_of(nodes, root_dir);
    let mut c = Compound {
        nodes: std::mem::take(nodes),
        edges: std::mem::take(edges),
        root_dir,
        opt,
        m: opt.metrics,
        level_of,
        order,
        depth,
        ports: 0,
        loops: Vec::new(),
        stray: Vec::new(),
        own_edges: Vec::new(),
        own_by_group: Vec::new(),
        own_gap_x: 0.0,
        own_gap_y: 0.0,
        local: vec![0; n],
        ordered: false,
        key: vec![f64::NAN; n],
        keyed: false,
        flat: false,
        flat_crossings: 0.0,
        far: None,
        laid: HashMap::default(),
        total: CompoundResult::default(),
    };
    c.ports = budget_ports(&mut c);
    assign_edges(&mut c);
    set_up_own_edges(&mut c);
    c.ordered = is_ordered(&c);
    c.flat = c.order.len() > 1 && c.ordered && c.order.iter().all(|l| l.dir == root_dir);
    order_by_flat_layout(&mut c);
    let style = style_of(opt);
    let crossings = choose_order(&mut c, style);
    if c.keyed == c.flat && c.ordered {
        refine_port_order(&mut c, style, crossings);
    }
    place_own_edges(&mut c);
    place_own_labels(&mut c);
    place_loop_labels(&mut c);
    *nodes = std::mem::take(&mut c.nodes);
    *edges = std::mem::take(&mut c.edges);
    c.total
}
