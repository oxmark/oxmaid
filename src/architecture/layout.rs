//! Mermaid's `layoutArchitecture`: the spatial maps of the DB, the fcose
//! constraints derived from them, and the two seeded fcose runs on a
//! cytoscape graph, with the segment weights of bent edges updated between
//! the runs.

use std::collections::HashMap;

use super::cyto::{Bb, Cy, EdgeGeometry, EndCoord};
use super::fcose::{self, Constraints, Input, InputEdge, Mulberry32, Relative};
use super::{inter, AlignmentDirection, Architecture, Direction};

/// The `architecture` settings the layout reads.
#[derive(Clone, Copy, Debug)]
pub(super) struct Settings {
    pub padding: f64,
    pub icon_size: f64,
    pub font_size: f64,
    pub ideal_edge_length_multiplier: f64,
    pub edge_elasticity: f64,
    pub num_iter: f64,
    pub seed: f64,
}

/// The positions cytoscape holds once the layout has run.
pub(super) struct Layout {
    /// Position of each service and junction.
    pub nodes: HashMap<String, (f64, f64)>,
    /// `node.boundingBox()` of each group, in `chart.groups` order.
    pub groups: Vec<Bb>,
    /// The rendered geometry of each edge, in `chart.edges` order.
    pub edges: Vec<EdgeGeometry>,
}

fn endpoint(dir: Direction) -> [EndCoord; 2] {
    let px = |value| EndCoord {
        value,
        percent: false,
    };
    let pc = |value| EndCoord {
        value,
        percent: true,
    };
    match dir {
        Direction::Left => [px(0.0), pc(0.5)],
        Direction::Right => [pc(1.0), pc(0.5)],
        Direction::Top => [pc(0.5), px(0.0)],
        Direction::Bottom => [pc(0.5), pc(1.0)],
    }
}

fn is_xy(a: Direction, b: Direction) -> bool {
    a.horizontal() != b.horizontal()
}

/// `shiftPositionByArchitectureDirectionPair`.
fn shift((x, y): (i64, i64), lhs: Direction, rhs: Direction) -> (i64, i64) {
    use Direction::*;
    if lhs.horizontal() {
        let dx = if lhs == Left { -1 } else { 1 };
        if !rhs.horizontal() {
            (x + dx, y + if rhs == Top { 1 } else { -1 })
        } else {
            (x + dx, y)
        }
    } else {
        let dy = if lhs == Top { 1 } else { -1 };
        if rhs.horizontal() {
            (x + if rhs == Left { 1 } else { -1 }, y + dy)
        } else {
            (x, y + dy)
        }
    }
}

/// A `Map` that keeps insertion order, like JavaScript's.
struct OrderedMap<K, V> {
    entries: Vec<(K, V)>,
}

impl<K: PartialEq + Clone, V> OrderedMap<K, V> {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    fn get(&self, k: &K) -> Option<&V> {
        self.entries
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v)
    }

    fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        self.entries
            .iter_mut()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v)
    }

    fn set(&mut self, k: K, v: V) {
        match self.get_mut(&k) {
            Some(slot) => *slot = v,
            None => self.entries.push((k, v)),
        }
    }

    fn entry(&mut self, k: K, default: impl FnOnce() -> V) -> &mut V {
        if self.get(&k).is_none() {
            self.entries.push((k.clone(), default()));
        }
        self.get_mut(&k).unwrap()
    }
}

type SpatialMap = OrderedMap<String, (i64, i64)>;
/// The neighbours of a node by the direction pair of their edge.
type DirectionMap = OrderedMap<(Direction, Direction), String>;

/// `getDataStructures`: the spatial maps and how groups align.
fn data_structures(chart: &Architecture) -> (Vec<SpatialMap>, HashMap<String, Alignment>) {
    let group_of = |id: &str| -> Option<&str> {
        chart
            .services
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.parent.as_deref())
            .or_else(|| {
                chart
                    .junctions
                    .iter()
                    .find(|j| j.id == id)
                    .map(|j| j.parent.as_deref())
            })
            .flatten()
    };
    let mut group_alignments = HashMap::new();
    let mut adj: Vec<(String, DirectionMap)> = Vec::new();
    for id in &chart.node_order {
        let mut map = OrderedMap::new();
        for edge in &chart.edges {
            if edge.from.node != *id && edge.to.node != *id {
                continue;
            }
            let (lg, rg) = (group_of(&edge.from.node), group_of(&edge.to.node));
            if let (Some(lg), Some(rg)) = (lg, rg) {
                if lg != rg && !is_xy(edge.from.direction, edge.to.direction) {
                    let alignment = if edge.from.direction.horizontal() {
                        Alignment::Horizontal
                    } else {
                        Alignment::Vertical
                    };
                    group_alignments.insert(group_key(lg, rg), alignment);
                }
            }
            let (own, other, other_id) = if edge.from.node == *id {
                (edge.from.direction, edge.to.direction, &edge.to.node)
            } else {
                (edge.to.direction, edge.from.direction, &edge.from.node)
            };
            if own != other {
                map.set((own, other), other_id.clone());
            }
        }
        adj.push((id.clone(), map));
    }
    let adj_of = |id: &str| &adj.iter().find(|(k, _)| k == id).unwrap().1;
    let mut visited: Vec<String> = Vec::new();
    let mut not_visited: Vec<String> = chart.node_order.clone();
    let mut maps = Vec::new();
    while let Some(first) = not_visited.first().cloned() {
        let mut spatial: SpatialMap = OrderedMap::new();
        spatial.set(first.clone(), (0, 0));
        let mut queue = std::collections::VecDeque::from([first]);
        while let Some(id) = queue.pop_front() {
            if !visited.contains(&id) {
                visited.push(id.clone());
            }
            not_visited.retain(|v| *v != id);
            let pos = *spatial.get(&id).unwrap();
            for ((lhs, rhs), other) in &adj_of(&id).entries {
                if !visited.contains(other) {
                    spatial.set(other.clone(), shift(pos, *lhs, *rhs));
                    queue.push_back(other.clone());
                }
            }
        }
        maps.push(spatial);
    }
    (maps, group_alignments)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Alignment {
    Horizontal,
    Vertical,
}

/// `architectureGroupAlignmentKey`: the sorted pair, JSON-quoted.
fn group_key(a: &str, b: &str) -> String {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    format!("{}-{}", json_string(lo), json_string(hi))
}

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `getAlignments`.
fn alignments(
    chart: &Architecture,
    maps: &[SpatialMap],
    group_alignments: &HashMap<String, Alignment>,
) -> (Vec<Vec<String>>, Vec<Vec<String>>) {
    let group_of = |id: &str| -> String {
        chart
            .services
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.parent.clone())
            .or_else(|| {
                chart
                    .junctions
                    .iter()
                    .find(|j| j.id == id)
                    .and_then(|j| j.parent.clone())
            })
            .unwrap_or_else(|| "default".to_string())
    };
    type AxisMap = OrderedMap<i64, OrderedMap<String, Vec<String>>>;
    let flatten = |map: &AxisMap, dir: Alignment| -> Vec<Vec<String>> {
        let mut flat: OrderedMap<String, Vec<String>> = OrderedMap::new();
        for (num, groups) in &map.entries {
            let key = num.to_string();
            let mut cnt = 0;
            let arr = &groups.entries;
            if arr.len() == 1 {
                flat.set(key, arr[0].1.clone());
                continue;
            }
            for i in 0..arr.len().saturating_sub(1) {
                for j in i + 1..arr.len() {
                    let (a_group, a_ids) = &arr[i];
                    let (b_group, b_ids) = &arr[j];
                    let alignment = group_alignments.get(&group_key(a_group, b_group));
                    if alignment == Some(&dir) || a_group == "default" || b_group == "default" {
                        let mut list = flat.get(&key).cloned().unwrap_or_default();
                        list.extend(a_ids.iter().cloned());
                        list.extend(b_ids.iter().cloned());
                        flat.set(key.clone(), list);
                    } else {
                        flat.set(format!("{key}-{cnt}"), a_ids.clone());
                        cnt += 1;
                        flat.set(format!("{key}-{cnt}"), b_ids.clone());
                        cnt += 1;
                    }
                }
            }
        }
        flat.entries
            .into_iter()
            .map(|(_, v)| v)
            .filter(|v| v.len() > 1)
            .collect()
    };
    let mut horizontal = Vec::new();
    let mut vertical = Vec::new();
    for map in maps {
        let mut horiz: AxisMap = OrderedMap::new();
        let mut vert: AxisMap = OrderedMap::new();
        for (id, (x, y)) in &map.entries {
            let group = group_of(id);
            horiz
                .entry(*y, OrderedMap::new)
                .entry(group.clone(), Vec::new)
                .push(id.clone());
            vert.entry(*x, OrderedMap::new)
                .entry(group, Vec::new)
                .push(id.clone());
        }
        horizontal.extend(flatten(&horiz, Alignment::Horizontal));
        vertical.extend(flatten(&vert, Alignment::Vertical));
    }
    let declared: Vec<&String> = chart.alignments.iter().flat_map(|a| &a.members).collect();
    let keep = |groups: Vec<Vec<String>>| -> Vec<Vec<String>> {
        groups
            .into_iter()
            .filter(|g| !g.iter().any(|id| declared.contains(&id)))
            .collect()
    };
    let mut horizontal = keep(horizontal);
    let mut vertical = keep(vertical);
    for hint in &chart.alignments {
        if hint.members.len() < 2 {
            continue;
        }
        match hint.direction {
            AlignmentDirection::Row => horizontal.push(hint.members.clone()),
            AlignmentDirection::Column => vertical.push(hint.members.clone()),
        }
    }
    (horizontal, vertical)
}

/// `getRelativeConstraints`.
fn relative_constraints(chart: &Architecture, maps: &[SpatialMap], gap: f64) -> Vec<Relative> {
    let mut out = Vec::new();
    let mut declared: Vec<(String, String)> = Vec::new();
    for hint in &chart.alignments {
        for pair in hint.members.windows(2) {
            let (a, b) = (pair[0].clone(), pair[1].clone());
            declared.push((a.clone(), b.clone()));
            declared.push((b.clone(), a.clone()));
            out.push(match hint.direction {
                AlignmentDirection::Row => Relative::Horizontal {
                    left: a,
                    right: b,
                    gap,
                },
                AlignmentDirection::Column => Relative::Vertical {
                    top: a,
                    bottom: b,
                    gap,
                },
            });
        }
    }
    for map in maps {
        let mut inverse: OrderedMap<(i64, i64), String> = OrderedMap::new();
        for (id, pos) in &map.entries {
            inverse.set(*pos, id.clone());
        }
        let mut queue = std::collections::VecDeque::from([(0i64, 0i64)]);
        let mut visited: Vec<(i64, i64)> = Vec::new();
        while let Some(curr) = queue.pop_front() {
            visited.push(curr);
            let Some(curr_id) = inverse.get(&curr).cloned() else {
                continue;
            };
            for (dir, (dx, dy)) in [
                (Direction::Left, (-1, 0)),
                (Direction::Right, (1, 0)),
                (Direction::Top, (0, 1)),
                (Direction::Bottom, (0, -1)),
            ] {
                let new_pos = (curr.0 + dx, curr.1 + dy);
                let Some(new_id) = inverse.get(&new_pos).cloned() else {
                    continue;
                };
                if visited.contains(&new_pos) {
                    continue;
                }
                queue.push_back(new_pos);
                if declared.contains(&(curr_id.clone(), new_id.clone())) {
                    continue;
                }
                out.push(match dir {
                    Direction::Left => Relative::Horizontal {
                        left: new_id,
                        right: curr_id.clone(),
                        gap,
                    },
                    Direction::Right => Relative::Horizontal {
                        left: curr_id.clone(),
                        right: new_id,
                        gap,
                    },
                    Direction::Top => Relative::Vertical {
                        top: new_id,
                        bottom: curr_id.clone(),
                        gap,
                    },
                    Direction::Bottom => Relative::Vertical {
                        top: curr_id.clone(),
                        bottom: new_id,
                        gap,
                    },
                });
            }
        }
    }
    out
}

/// `getSegmentWeights`.
fn segment_weights(s: (f64, f64), t: (f64, f64), px: f64, py: f64) -> (f64, f64) {
    let (sx, sy) = s;
    let (tx, ty) = t;
    let ratio = (sy - ty) / (sx - tx);
    let mut d = (py - sy + ((sx - px) * (sy - ty)) / (sx - tx)) / (1.0 + ratio * ratio).sqrt();
    let mut w = ((py - sy) * (py - sy) + (px - sx) * (px - sx) - d * d).sqrt();
    let dist = ((tx - sx) * (tx - sx) + (ty - sy) * (ty - sy)).sqrt();
    w /= dist;
    let delta1 = if (tx - sx) * (py - sy) - (ty - sy) * (px - sx) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let delta2 = if (tx - sx) * (px - sx) + (ty - sy) * (py - sy) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    d = d.abs() * delta1;
    w *= delta2;
    (d, w)
}

/// Runs Mermaid's layout.
pub(super) fn run(chart: &Architecture, settings: &Settings) -> Layout {
    let group_index: HashMap<&str, usize> = chart
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id.as_str(), i))
        .collect();
    let parent_of = |p: &Option<String>| p.as_deref().and_then(|p| group_index.get(p).copied());
    let mut nodes = Vec::new();
    let mut ids = Vec::new();
    let mut parents = Vec::new();
    for g in &chart.groups {
        ids.push(g.id.clone());
        parents.push(g.parent.clone());
        nodes.push(super::cyto::Node {
            parent: parent_of(&g.parent),
            width: 30.0,
            height: 30.0,
            padding: settings.padding,
            label: None,
            x: 0.0,
            y: 0.0,
        });
    }
    for s in &chart.services {
        ids.push(s.id.clone());
        parents.push(s.parent.clone());
        let label = s.title.as_deref().filter(|t| !t.is_empty()).map(|t| {
            (
                inter::width(t, settings.font_size).ceil(),
                settings.font_size,
            )
        });
        nodes.push(super::cyto::Node {
            parent: parent_of(&s.parent),
            width: settings.icon_size,
            height: settings.icon_size,
            padding: 0.0,
            label,
            x: 0.0,
            y: 0.0,
        });
    }
    for j in &chart.junctions {
        ids.push(j.id.clone());
        parents.push(j.parent.clone());
        nodes.push(super::cyto::Node {
            parent: parent_of(&j.parent),
            width: settings.icon_size,
            height: settings.icon_size,
            padding: 0.0,
            label: None,
            x: 0.0,
            y: 0.0,
        });
    }
    let index_of = |id: &str| ids.iter().position(|i| i == id).unwrap();
    let mut edges = Vec::new();
    for e in &chart.edges {
        edges.push(super::cyto::Edge {
            source: index_of(&e.from.node),
            target: index_of(&e.to.node),
            source_endpoint: endpoint(e.from.direction),
            target_endpoint: endpoint(e.to.direction),
            segments: is_xy(e.from.direction, e.to.direction),
            segment_weight: 0.0,
            segment_distance: 0.5,
            label: e
                .title
                .as_deref()
                .filter(|t| !t.is_empty())
                .map(|t| (inter::width(t, 16.0).ceil(), 16.0)),
        });
    }
    let mut cy = Cy::new(nodes, edges);

    let (maps, group_alignments) = data_structures(chart);
    let (horizontal, vertical) = alignments(chart, &maps, &group_alignments);
    let gap = settings.ideal_edge_length_multiplier * settings.icon_size;
    let relative = relative_constraints(chart, &maps, gap);
    let some = |v: Vec<Vec<String>>| (!v.is_empty()).then_some(v);
    let constraints = || Constraints {
        horizontal: some(horizontal.clone()),
        vertical: some(vertical.clone()),
        relative: (!relative.is_empty()).then(|| relative.clone()),
    };
    let input_edges: Vec<InputEdge> = cy
        .edges
        .iter()
        .map(|e| {
            let same = parents[e.source] == parents[e.target];
            InputEdge {
                source: e.source,
                target: e.target,
                ideal_length: if same { gap } else { 0.5 * settings.icon_size },
                elasticity: if same {
                    settings.edge_elasticity
                } else {
                    0.001
                },
            }
        })
        .collect();
    // Seed 0 means `Math.random` itself; any seed stands in for it.
    let seed = if settings.seed == 0.0 {
        1
    } else {
        settings.seed as i64 as u32
    };

    if cy.nodes.is_empty() {
        return Layout {
            nodes: HashMap::new(),
            groups: Vec::new(),
            edges: Vec::new(),
        };
    }

    for pass in 0..2 {
        if pass == 1 {
            for e in 0..cy.edges.len() {
                let (s, t) = (cy.edges[e].source, cy.edges[e].target);
                let (sp, tp) = (cy.position(s), cy.position(t));
                if sp.0 != tp.0 && sp.1 != tp.1 {
                    let g = cy.edge_geometry(e);
                    let source_dir = chart.edges[e].from.direction;
                    let (px, py) = if !source_dir.horizontal() {
                        (g.start.0, g.end.1)
                    } else {
                        (g.end.0, g.start.1)
                    };
                    let (d, w) = segment_weights(g.start, g.end, px, py);
                    cy.edges[e].segment_distance = d;
                    cy.edges[e].segment_weight = w;
                }
            }
        }
        let bb = cy.bounding_box();
        let center = (bb.x1 + bb.w() / 2.0, bb.y1 + bb.h() / 2.0);
        let inputs: Vec<Input> = (0..cy.nodes.len())
            .map(|n| {
                let (x, y) = cy.position(n);
                let (w, h) = cy.outer(n);
                Input {
                    id: ids[n].clone(),
                    parent: cy.nodes[n].parent,
                    x,
                    y,
                    w,
                    h,
                    padding: cy.nodes[n].padding.trunc(),
                }
            })
            .collect();
        let mut rects = fcose::run(
            &inputs,
            &input_edges,
            constraints(),
            settings.num_iter,
            Mulberry32::new(seed),
        );
        // relocateComponent
        let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
        for r in &rects {
            min_x = min_x.min(r.x);
            max_x = max_x.max(r.x + r.width);
            min_y = min_y.min(r.y);
            max_y = max_y.max(r.y + r.height);
        }
        let dx = center.0 - (max_x + min_x) / 2.0;
        let dy = center.1 - (max_y + min_y) / 2.0;
        for r in &mut rects {
            let (cx, cy) = (r.center_x() + dx, r.center_y() + dy);
            r.x = cx - r.width / 2.0;
            r.y = cy - r.height / 2.0;
        }
        for (n, r) in rects.iter().enumerate() {
            if !cy.is_parent(n) {
                cy.nodes[n].x = r.center_x();
                cy.nodes[n].y = r.center_y();
            }
        }
        cy.update_compounds();
    }

    Layout {
        nodes: (chart.groups.len()..cy.nodes.len())
            .map(|n| (ids[n].clone(), cy.position(n)))
            .collect(),
        groups: (0..chart.groups.len()).map(|n| cy.node_bb(n)).collect(),
        edges: (0..cy.edges.len()).map(|e| cy.edge_geometry(e)).collect(),
    }
}
