//! Ports `packages/core/src/layout/layered/compound-layer.ts` (Mermaid
//! 13.0.0): the graph `layered` gets for one level, the flat layout that
//! orders the levels together, and the cache of levels laid out.

use super::compound::{
    is_vertical, opposite, start_side, CNode, Compound, EndRoom, Far, Laid, LaidRef, Level,
    PortEdge, LEFT, TOP,
};
use super::compound_own::endpoint_below;
use super::layered::{
    layered, layout_inputs, ledge, lnode, LEdge, LNode, LayeredOptions, END_PORT, NODE, START_PORT,
};

/// The graph `layered` gets for a level, and for each port of the level the
/// dummy node that stands for it (-1 where it has none).
pub(crate) struct Layer {
    pub lnodes: Vec<LNode>,
    pub ledges: Vec<LEdge>,
    pub dummies: Vec<i32>,
}

/// The room an edge-end label takes along the flow of its level (D102).
fn end_room(size: Option<EndRoom>, vertical: bool) -> f64 {
    size.map_or(0.0, |s| {
        (if vertical { s.height } else { s.width }) + s.along
    })
}

fn held_end(c: &Compound, item: usize, ei: usize, out: bool) -> bool {
    c.nodes[item].is_group && endpoint_below(item, &c.edges[ei], out)
}

/// How far along the side of a group an edge's end sits from its middle.
fn end_offset(c: &Compound, level: &Level, sized: bool, item: usize, ei: usize, out: bool) -> f64 {
    let node = &c.nodes[item];
    if !sized || !node.is_group || !endpoint_below(item, &c.edges[ei], out) {
        return 0.0;
    }
    let port = c.order[c.level_of[item]].port(ei * 2 + usize::from(!out));
    if is_vertical(level.dir) {
        port.px - node.w / 2.0
    } else {
        port.py - node.h / 2.0
    }
}

fn bias_across(node: &CNode, vertical: bool) -> f64 {
    if vertical {
        node.bias_x
    } else {
        node.bias_y
    }
}

/// The layout node for the room laid out for `node`, across the flow first.
fn room_node(node: &CNode, vertical: bool) -> LNode {
    let sw = node.w + node.loop_w;
    let sh = node.h + node.loop_h;
    let mut ln = lnode(
        if vertical { sw } else { sh },
        if vertical { sh } else { sw },
        NODE,
    );
    ln.bias = bias_across(node, vertical);
    ln
}

fn layer_nodes(c: &mut Compound, q: usize, sized: bool) -> Vec<LNode> {
    let vertical = is_vertical(c.order[q].dir);
    let mut lnodes = Vec::with_capacity(c.order[q].items.len());
    for (i, &item) in c.order[q].items.iter().enumerate() {
        c.local[item] = i as i32;
        let node = &c.nodes[item];
        let mut ln = if sized {
            room_node(node, vertical)
        } else {
            lnode(0.0, 0.0, NODE)
        };
        // On the grid a group's ends may use its whole side off the corners, which it grows for.
        let inset = if c.opt.grid { c.m.corner } else { node.pad_x };
        ln.span = if node.is_group {
            super::layered::jmin(
                node.span,
                (if vertical { node.w } else { node.h }) - 2.0 * inset,
            )
        } else {
            node.span
        };
        ln.key = if c.keyed { c.key[item] } else { f64::NAN };
        lnodes.push(ln);
    }
    lnodes
}

fn layer_edges(c: &Compound, level: &Level, sized: bool) -> Vec<LEdge> {
    let vertical = is_vertical(level.dir);
    let mut ledges = Vec::with_capacity(level.edges.len() + level.ports.len());
    for le in &level.edges {
        let e = &c.edges[le.e];
        let mut edge = ledge(
            c.local[le.a] as usize,
            c.local[le.b] as usize,
            e.minlen,
            0.0,
            0.0,
        );
        if sized {
            edge.label_w = if vertical { e.label_w } else { e.label_h };
            edge.label_h = if vertical { e.label_h } else { e.label_w };
            edge.heads = e.heads.unwrap_or(1);
            let tail = if le.a == e.src { e.src_dx } else { None };
            let head = if le.b == e.dst { e.dst_dx } else { None };
            edge.tail_dx = tail.unwrap_or_else(|| end_offset(c, level, sized, le.a, le.e, true));
            edge.head_dx = head.unwrap_or_else(|| end_offset(c, level, sized, le.b, le.e, false));
            edge.tail_fixed = tail.is_some() || held_end(c, le.a, le.e, true);
            edge.port = tail.is_some() || head.is_some();
            edge.head_fixed = head.is_some() || held_end(c, le.b, le.e, false);
            if le.a == e.src {
                edge.tail_end = end_room(e.start, vertical);
            }
            if le.b == e.dst {
                edge.head_end = end_room(e.end, vertical);
            }
        }
        ledges.push(edge);
    }
    ledges
}

/// The edge from a port's dummy node `d` to the item the port is on.
fn port_edge(c: &Compound, level: &Level, sized: bool, port: &PortEdge, d: usize) -> LEdge {
    let vertical = is_vertical(level.dir);
    let inner = c.local[port.inner] as usize;
    let mut edge = if port.out {
        ledge(inner, d, 1.0, 0.0, 0.0)
    } else {
        ledge(d, inner, 1.0, 0.0, 0.0)
    };
    let e = &c.edges[port.e];
    // An end with a port (D794) on the item, held where its plan puts it.
    let (item, dx) = if port.out {
        (e.src, e.src_dx)
    } else {
        (e.dst, e.dst_dx)
    };
    let held = if sized && port.inner == item {
        dx
    } else {
        None
    };
    if port.out {
        edge.tail_dx =
            held.unwrap_or_else(|| end_offset(c, level, sized, port.inner, port.e, true));
        edge.tail_fixed = held.is_some() || held_end(c, port.inner, port.e, true);
        if sized && port.inner == e.src {
            edge.tail_end = end_room(e.start, vertical);
        }
    } else {
        edge.head_dx =
            held.unwrap_or_else(|| end_offset(c, level, sized, port.inner, port.e, false));
        edge.head_fixed = held.is_some() || held_end(c, port.inner, port.e, false);
        if sized && port.inner == e.dst {
            edge.head_end = end_room(e.end, vertical);
        }
    }
    edge
}

/// The flat layout's hint for a far port (`farHint`).
fn far_hint(c: &Compound, level: &Level, port: &PortEdge) -> f64 {
    let Some(far) = c.far.as_ref() else {
        return f64::NAN;
    };
    let le = far.ledge_of[port.e];
    if le < 0 || level.id < 0 || !port.out || port.side != opposite(start_side(level.dir)) {
        return f64::NAN;
    }
    let points = &far.points[le as usize];
    let mut inside = c.key[c.edges[port.e].src];
    let mut outside = 0.0;
    let last = far.last[level.id as usize] as f64;
    let mut k = 0;
    while k + 1 < points.len() {
        if points[k] == last {
            inside = points[k + 1];
        }
        if points[k] == last + 1.0 {
            outside = points[k + 1];
        }
        k += 2;
    }
    inside + outside * NEXT_RANK_WEIGHT
}

/// Adds a dummy node and edge for each port on a side the level's flow runs
/// through, and pins the item of any other.
fn layer_ports(
    c: &Compound,
    level: &Level,
    sized: bool,
    lnodes: &mut Vec<LNode>,
    ledges: &mut Vec<LEdge>,
) -> Vec<i32> {
    let start = start_side(level.dir);
    let mut dummies = vec![-1i32; level.ports.len()];
    for (i, port) in level.ports.iter().enumerate() {
        if port.side == start || port.side == opposite(start) {
            let d = lnodes.len();
            let mut ln = lnode(
                0.0,
                0.0,
                if port.side == start {
                    START_PORT
                } else {
                    END_PORT
                },
            );
            ln.key = if c.keyed {
                let e = &c.edges[port.e];
                c.key[if port.out { e.dst } else { e.src }]
            } else {
                f64::NAN
            };
            ln.hint = if port.hint.is_nan() && c.keyed && c.far.is_some() {
                far_hint(c, level, port)
            } else {
                port.hint
            };
            lnodes.push(ln);
            dummies[i] = d as i32;
            ledges.push(port_edge(c, level, sized, port, d));
        } else {
            lnodes[c.local[port.inner] as usize].pin = if port.side == TOP || port.side == LEFT {
                -1.0
            } else {
                1.0
            };
        }
    }
    dummies
}

/// The graph of level `q` for `layered`; `sized` gives the items their
/// boxes and the edges their labels, as against only the ranks.
pub(crate) fn build_layer(c: &mut Compound, q: usize, sized: bool) -> Layer {
    let mut lnodes = layer_nodes(c, q, sized);
    let level = &c.order[q];
    let mut ledges = layer_edges(c, level, sized);
    let dummies = layer_ports(c, level, sized, &mut lnodes, &mut ledges);
    Layer {
        lnodes,
        ledges,
        dummies,
    }
}

/// How much the place at the next rank counts in a far port's hint.
const NEXT_RANK_WEIGHT: f64 = 1e-6;

/// The leaves and groups of the nodes as a flat graph, laid out ordering
/// only. Nodes then take their mean x as `c.key`, and a group's far ports a
/// `far_hint`.
fn flat_layout(c: &mut Compound) {
    let vertical = is_vertical(c.root_dir);
    let n = c.nodes.len();
    let nodes = &c.nodes;
    let mut leaf = vec![-1i32; n];
    let mut group = vec![-1i32; n];
    let mut parent: Vec<i32> = Vec::new();
    for i in 0..n {
        if !nodes[i].is_group {
            continue;
        }
        group[i] = parent.len() as i32;
        parent.push(-1);
    }
    let mut lnodes: Vec<LNode> = Vec::new();
    let mut of: Vec<i32> = Vec::new();
    for i in 0..n {
        let p = nodes[i].parent;
        if nodes[i].is_group {
            parent[group[i] as usize] = if p >= 0 { group[p as usize] } else { -1 };
        } else {
            leaf[i] = lnodes.len() as i32;
            let node = &nodes[i];
            let mut ln = lnode(
                if vertical { node.w } else { node.h },
                if vertical { node.h } else { node.w },
                NODE,
            );
            ln.bias = bias_across(node, vertical);
            lnodes.push(ln);
            of.push(if p >= 0 { group[p as usize] } else { -1 });
        }
    }
    let mut ledges: Vec<LEdge> = Vec::new();
    let mut ledge_of = vec![-1i32; c.edges.len()];
    for (ei, e) in c.edges.iter().enumerate() {
        if e.src == e.dst || leaf[e.src] < 0 || leaf[e.dst] < 0 {
            continue;
        }
        ledge_of[ei] = ledges.len() as i32;
        ledges.push(ledge(
            leaf[e.src] as usize,
            leaf[e.dst] as usize,
            e.minlen,
            if vertical { e.label_w } else { e.label_h },
            if vertical { e.label_h } else { e.label_w },
        ));
    }
    let flat_opt = LayeredOptions {
        groups: Some((of, parent)),
        order_only: true,
        ..c.opt.clone()
    };
    let laid = layered(&mut lnodes, &mut ledges, &flat_opt);
    c.flat_crossings = super::layered::jmin(laid.crossings, laid.declared);
    // Each node's key is its x in the flat layout, a group's the mean of its leaves'.
    let mut sum = vec![0f64; n];
    let mut count = vec![0i32; n];
    let mut last = vec![-1i32; n];
    for i in 0..n {
        if leaf[i] < 0 {
            continue;
        }
        let ln = &lnodes[leaf[i] as usize];
        c.key[i] = ln.x;
        let mut p = c.nodes[i].parent;
        while p >= 0 {
            sum[p as usize] += c.key[i];
            count[p as usize] += 1;
            last[p as usize] = last[p as usize].max(ln.rank);
            p = c.nodes[p as usize].parent;
        }
    }
    for i in 0..n {
        if count[i] > 0 {
            c.key[i] = sum[i] / count[i] as f64;
        }
    }
    c.far = Some(Far {
        ledge_of,
        points: ledges.into_iter().map(|e| e.points).collect(),
        last,
    });
}

/// Use a flat layout to coordinate node and port order across groups.
pub(crate) fn order_by_flat_layout(c: &mut Compound) {
    if c.flat {
        flat_layout(c);
    }
}

fn same_inputs(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()))
}

/// Lays out level `q`, reusing an earlier layout of the same inputs when the
/// levels are laid out more than once.
pub(crate) fn lay_out_level(
    c: &mut Compound,
    q: usize,
    mut lnodes: Vec<LNode>,
    mut ledges: Vec<LEdge>,
) -> LaidRef {
    if !c.ordered {
        let size = layered(&mut lnodes, &mut ledges, c.opt);
        return LaidRef::Owned(Laid {
            given: Vec::new(),
            lnodes,
            ledges,
            size,
        });
    }
    let id = c.order[q].id;
    let given = layout_inputs(&lnodes, &ledges);
    let past = c.laid.entry(id).or_default();
    if let Some(i) = past.iter().position(|p| same_inputs(&p.given, &given)) {
        return LaidRef::Cached(i);
    }
    let size = layered(&mut lnodes, &mut ledges, c.opt);
    past.push(Laid {
        given,
        lnodes,
        ledges,
        size,
    });
    LaidRef::Cached(past.len() - 1)
}

/// The laid-out graph a [`LaidRef`] names, for level id `id`.
pub(crate) fn laid_of<'a>(c: &'a Compound, id: i32, r: &'a LaidRef) -> &'a Laid {
    match r {
        LaidRef::Owned(l) => l,
        LaidRef::Cached(i) => &c.laid[&id][*i],
    }
}
