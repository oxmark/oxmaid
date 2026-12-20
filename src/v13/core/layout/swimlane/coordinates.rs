//! Phase 4, coordinates (`phase4.coordinates.ts`): lanes as columns across the flow, layers
//! along it, and edge labels in the rows or between the layers of their edges.

use crate::grid::hash::{HashMap, HashSet};

use super::direction::lr_transform::flow_axis_stretch;
use super::graph::{resolve_top_lane_order, Coords, GNode, Graph, Id, TopLanes};
use super::helpers::nested_title_room;
use super::self_loops::self_loop_room_across;
use super::{jmax, jmin, js_round, js_sort, Data, Node};
use crate::v13::core::layout::types::Dir;

const EDGE_LABEL_CLEARANCE: f64 = 16.0;
const NULL_LANE: &str = "null";

/// A lane as the phases key it: `null` for the nodes in none.
type Lane = Option<Id>;

fn lane_key(l: &Lane) -> &str {
    l.as_deref().unwrap_or(NULL_LANE)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowSide {
    Before,
    After,
}

impl RowSide {
    fn as_str(self) -> &'static str {
        match self {
            RowSide::Before => "before",
            RowSide::After => "after",
        }
    }
}

struct RowLabel {
    label: Id,
    rank: usize,
    lane: Lane,
    side: RowSide,
}

struct GapLabel {
    label: Id,
    start: Id,
    end: Id,
    gap: usize,
    crosses_lanes: bool,
}

/// `nestedTitleGaps`: for each layer gap, the room nested titles need there.
struct TitleGaps<'a> {
    nodes: &'a [Node],
    kids: HashMap<&'a str, Vec<usize>>,
    rank_of: &'a HashMap<Id, usize>,
    bt: bool,
    gap_cache: HashMap<&'a str, Option<i64>>,
    room_cache: HashMap<&'a str, f64>,
    visiting: HashSet<&'a str>,
}

impl<'a> TitleGaps<'a> {
    fn gap_of(&mut self, id: &'a str) -> Option<i64> {
        if let Some(&g) = self.gap_cache.get(id) {
            return g;
        }
        if self.visiting.contains(id) {
            return None;
        }
        self.visiting.insert(id);
        let mut best: Option<i64> = None;
        let kids = self.kids.get(id).cloned().unwrap_or_default();
        for k in kids {
            let n = &self.nodes[k];
            let g = if n.is_group {
                self.gap_of(n.id.as_str())
            } else {
                self.rank_of.get(n.id.as_str()).map(|&r| r as i64)
            };
            let Some(g) = g else { continue };
            let gap = if n.is_group || self.bt { g } else { g - 1 };
            if best.is_none_or(|b| if self.bt { gap > b } else { gap < b }) {
                best = Some(gap);
            }
        }
        self.visiting.remove(id);
        self.gap_cache.insert(id, best);
        best
    }

    fn room_at(&mut self, group: usize, gap: i64) -> f64 {
        let id = self.nodes[group].id.as_str();
        if let Some(&c) = self.room_cache.get(id) {
            return c;
        }
        if self.visiting.contains(id) {
            return 0.0;
        }
        self.visiting.insert(id);
        let mut inner: f64 = 0.0;
        let kids = self.kids.get(id).cloned().unwrap_or_default();
        for c in kids {
            if self.nodes[c].is_group && self.gap_of(self.nodes[c].id.as_str()) == Some(gap) {
                inner = jmax(inner, self.room_at(c, gap));
            }
        }
        self.visiting.remove(id);
        let total = nested_title_room(&self.nodes[group]) + inner;
        self.room_cache.insert(id, total);
        total
    }
}

struct GapRoom {
    room: f64,
    groups: HashSet<String>,
}

fn nested_title_gaps(
    nodes: &[Node],
    rank_of: &HashMap<Id, usize>,
    bt: bool,
) -> HashMap<i64, GapRoom> {
    let mut kids: HashMap<&str, Vec<usize>> = HashMap::default();
    for (i, n) in nodes.iter().enumerate() {
        if let Some(p) = n.parent().filter(|p| !p.is_empty()) {
            kids.entry(p).or_default().push(i);
        }
    }
    let mut t = TitleGaps {
        nodes,
        kids,
        rank_of,
        bt,
        gap_cache: HashMap::default(),
        room_cache: HashMap::default(),
        visiting: HashSet::default(),
    };
    let mut gaps: HashMap<i64, GapRoom> = HashMap::default();
    for (i, group) in nodes.iter().enumerate() {
        if !group.is_group || group.parent().is_none_or(str::is_empty) {
            continue;
        }
        let Some(gap) = t.gap_of(group.id.as_str()) else {
            continue;
        };
        let room = t.room_at(i, gap);
        let at = gaps.entry(gap).or_insert_with(|| GapRoom {
            room: 0.0,
            groups: HashSet::default(),
        });
        at.room = jmax(at.room, room);
        at.groups.insert(group.id.clone());
    }
    gaps
}

/// `assignCoordinates`.
pub(crate) fn assign_coordinates(
    layers: &[Vec<Id>],
    g: &Graph,
    data: &Data,
    layer_gap: f64,
    node_gap: f64,
    lane_gap: f64,
    direction: Dir,
    lane_order: Option<&[String]>,
) -> Coords {
    let is_horizontal = matches!(direction, Dir::LR | Dir::RL);
    let mut x: HashMap<Id, f64> = HashMap::default();
    let mut y: HashMap<Id, f64> = HashMap::default();
    let mut label_by_id: HashMap<&str, usize> = HashMap::default();
    for (i, n) in data.nodes.iter().enumerate() {
        if n.is_edge_label {
            label_by_id.insert(n.id.as_str(), i);
        }
    }
    let get_node = |id: &str| -> Option<&Node> {
        if let Some(&i) = label_by_id.get(id) {
            return Some(&data.nodes[i]);
        }
        g.data_node(data, id)
    };
    let get_width = |id: &str| get_node(id).and_then(|n| n.width).unwrap_or(0.0);
    let get_height = |id: &str| get_node(id).and_then(|n| n.height).unwrap_or(0.0);
    let lanes = TopLanes::new(g, data);
    let lane_of_node = |id: &str| -> Lane { lanes.of(id).cloned() };
    let mut label_lane: HashMap<Id, Lane> = HashMap::default();
    let lane_order_global = resolve_top_lane_order(data, lane_order);
    let mut used: HashSet<Lane> = HashSet::default();
    for layer in layers {
        for id in layer {
            used.insert(lane_of_node(id));
        }
    }
    let has_null = used.contains(&None);
    let lanes_used: Vec<Lane> = lane_order_global
        .iter()
        .map(|l| Some(Id::from(l.as_str())))
        .filter(|l| used.contains(l))
        .collect();
    let mut columns: Vec<Lane> = Vec::with_capacity(lanes_used.len() + 1);
    if has_null {
        columns.push(None);
    }
    columns.extend(lanes_used.iter().cloned());
    let mut rank_of: HashMap<Id, usize> = HashMap::default();
    for (li, layer) in layers.iter().enumerate() {
        for id in layer {
            rank_of.insert(id.clone(), li);
        }
    }
    let mut row_labels: Vec<RowLabel> = Vec::new();
    let mut gap_labels: Vec<GapLabel> = Vec::new();
    let mut unranked: Vec<(Id, Id)> = Vec::new();
    let column_of = |l: &Lane| columns.iter().position(|c| c == l).map_or(-1, |p| p as i64);
    let global_index = |id: &str| {
        lane_order_global
            .iter()
            .position(|l| l == id)
            .map_or(-1, |p| p as i64)
    };
    for edge in &data.edges {
        let Some(label_id) = edge.label_node_id.as_deref() else {
            continue;
        };
        if label_id.is_empty() || !label_by_id.contains_key(label_id) || edge.start == edge.end {
            continue;
        }
        let label: Id = Id::from(label_id);
        let start: Id = Id::from(edge.start.as_str());
        let end: Id = Id::from(edge.end.as_str());
        let rs = rank_of.get(&start).copied();
        let rt = rank_of.get(&end).copied();
        let (Some(rs), Some(rt)) = (rs, rt) else {
            let near = if rs.is_none() {
                end.clone()
            } else {
                start.clone()
            };
            let Some(&near_rank) = rank_of.get(&near) else {
                unranked.push((label, near));
                continue;
            };
            let other = if near == start {
                end.clone()
            } else {
                start.clone()
            };
            let lane = lane_of_node(&near);
            label_lane.insert(label.clone(), lane.clone());
            let other_lane = lane_of_node(&other).unwrap_or_else(|| other.clone());
            let side = if global_index(&other_lane) < global_index(lane.as_deref().unwrap_or("")) {
                RowSide::Before
            } else {
                RowSide::After
            };
            row_labels.push(RowLabel {
                label,
                rank: near_rank,
                lane,
                side,
            });
            continue;
        };
        label_lane.insert(label.clone(), lane_of_node(&end));
        if rs == rt {
            let side = if column_of(&lane_of_node(&start)) < column_of(&lane_of_node(&end)) {
                RowSide::Before
            } else {
                RowSide::After
            };
            row_labels.push(RowLabel {
                label,
                rank: rt,
                lane: lane_of_node(&end),
                side,
            });
            continue;
        }
        let lo = rs.min(rt);
        let hi = rs.max(rt);
        gap_labels.push(GapLabel {
            crosses_lanes: lane_of_node(&start) != lane_of_node(&end),
            label,
            start,
            end,
            gap: lo + (hi - lo - 1) / 2,
        });
    }
    let lane_of = |id: &Id| -> Lane {
        match label_lane.get(id) {
            Some(l) => l.clone(),
            None => lane_of_node(id),
        }
    };
    let mut layer_heights: Vec<f64> = layers
        .iter()
        .map(|l| l.iter().fold(0.0, |m, v| jmax(m, get_height(v))))
        .collect();
    for r in &row_labels {
        layer_heights[r.rank] = jmax(layer_heights[r.rank], get_height(&r.label));
    }
    let mut extra: Vec<f64> = vec![0.0; layers.len()];
    if is_horizontal {
        for i in 0..layers.len().saturating_sub(1) {
            let this_w = layers[i].iter().fold(0.0, |m, v| jmax(m, get_width(v)));
            let next_w = layers[i + 1].iter().fold(0.0, |m, v| jmax(m, get_width(v)));
            let normal = layer_heights[i] / 2.0 + layer_heights[i + 1] / 2.0;
            let required = (this_w + next_w) / 2.0;
            extra[i] = jmax(0.0, required - normal - layer_gap);
        }
    }
    let stretch = if is_horizontal {
        flow_axis_stretch(data.nodes.iter())
    } else {
        1.0
    };
    let mut label_gap_need: Vec<f64> = vec![0.0; layers.len()];
    for l in &gap_labels {
        let extent = if is_horizontal {
            get_width(&l.label)
        } else {
            get_height(&l.label)
        };
        let need = (extent + 2.0 * EDGE_LABEL_CLEARANCE) / stretch;
        label_gap_need[l.gap] = jmax(label_gap_need[l.gap], need);
    }
    for (gap, need) in label_gap_need.iter().enumerate() {
        extra[gap] += need;
    }
    let loop_room = self_loop_room_across(data, is_horizontal);
    let mut cross_before: HashSet<&str> = HashSet::default();
    let mut cross_after: HashSet<&str> = HashSet::default();
    if !loop_room.is_empty() {
        let col = |id: &str| column_of(&lane_of_node(id));
        for e in &data.edges {
            if e.is_layout_only || e.start == e.end {
                continue;
            }
            let (cs, ct) = (col(&e.start), col(&e.end));
            if cs < 0 || ct < 0 || cs == ct {
                continue;
            }
            if ct < cs {
                cross_before.insert(&e.start);
            }
            if ct > cs {
                cross_after.insert(&e.start);
            }
            if cs < ct {
                cross_before.insert(&e.end);
            }
            if cs > ct {
                cross_after.insert(&e.end);
            }
        }
    }
    // `titleRoomBetween`'s nested groups above a node.
    let index_of = |id: &str| match g.node_by_id.get(id) {
        Some(GNode::Data(i)) => Some(*i),
        _ => None,
    };
    let groups_of = |id: &str| -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        let parent = index_of(id)
            .and_then(|i| data.nodes[i].parent())
            .unwrap_or("");
        let mut n = index_of(parent);
        while let Some(i) = n {
            let node = &data.nodes[i];
            if node.parent().is_none_or(str::is_empty) || out.contains(&i) {
                break;
            }
            out.push(i);
            n = index_of(node.parent().unwrap_or(""));
        }
        out
    };
    let gap_at = |ids: &[Id], i: usize| -> f64 {
        let base = if loop_room.is_empty() {
            node_gap
        } else {
            let left = &ids[i];
            let right = &ids[i + 1];
            let left_need = if i > 0 || cross_before.contains(&**left) {
                loop_room.get(&**left).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            let right_need = if i + 1 < ids.len() - 1 || cross_after.contains(&**right) {
                loop_room.get(&**right).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            jmax(jmax(node_gap, left_need), right_need)
        };
        let titles = if is_horizontal {
            let above = groups_of(&ids[i]);
            groups_of(&ids[i + 1])
                .into_iter()
                .filter(|n| !above.contains(n))
                .fold(0.0, |sum, n| sum + nested_title_room(&data.nodes[n]))
        } else {
            0.0
        };
        base + titles
    };
    let row_width = |ids: &[Id]| -> f64 {
        let mut total = 0.0;
        for i in 0..ids.len() {
            total += get_width(&ids[i]);
            if i + 1 < ids.len() {
                total += gap_at(ids, i);
            }
        }
        total
    };
    let mut lane_width: HashMap<String, f64> = HashMap::default();
    for l in &lanes_used {
        lane_width.insert(lane_key(l).to_string(), 0.0);
    }
    if has_null {
        lane_width.insert(NULL_LANE.to_string(), 0.0);
    }
    for layer in layers {
        let mut per_lane: Vec<(Id, Vec<Id>)> = Vec::new();
        let mut slot: HashMap<Id, usize> = HashMap::default();
        let mut null_ids: Vec<Id> = Vec::new();
        for id in layer {
            match lane_of(id) {
                None => null_ids.push(id.clone()),
                Some(l) => {
                    let k = *slot.entry(l.clone()).or_insert_with(|| {
                        per_lane.push((l.clone(), Vec::new()));
                        per_lane.len() - 1
                    });
                    per_lane[k].1.push(id.clone());
                }
            }
        }
        for (l, ids) in &per_lane {
            let total = row_width(ids);
            let w = lane_width.entry(l.to_string()).or_insert(0.0);
            *w = jmax(*w, total);
        }
        if has_null && !null_ids.is_empty() {
            let total = row_width(&null_ids);
            let w = lane_width.entry(NULL_LANE.to_string()).or_insert(0.0);
            *w = jmax(*w, total);
        }
    }
    let mut gap_groups: Vec<Vec<usize>> = Vec::new();
    let mut gap_slot: HashMap<String, usize> = HashMap::default();
    for (i, l) in gap_labels.iter().enumerate() {
        let key = format!("{}:{}", l.gap, lane_key(&lane_of(&l.label)));
        let k = *gap_slot.entry(key).or_insert_with(|| {
            gap_groups.push(Vec::new());
            gap_groups.len() - 1
        });
        gap_groups[k].push(i);
    }
    for group in &gap_groups {
        if let Some(l) = lane_of(&gap_labels[group[0]].label) {
            let mut span = 0.0;
            for (i, &k) in group.iter().enumerate() {
                span = span + get_width(&gap_labels[k].label) + if i > 0 { node_gap } else { 0.0 };
            }
            let w = lane_width.entry(l.to_string()).or_insert(0.0);
            *w = jmax(*w, span);
        }
    }
    let row_key = |rank: usize, lane: &Lane, side: RowSide| {
        format!("{rank}:{}:{}", lane_key(lane), side.as_str())
    };
    let mut row_spans: HashMap<String, f64> = HashMap::default();
    for r in &row_labels {
        let span = row_spans
            .entry(row_key(r.rank, &r.lane, r.side))
            .or_insert(0.0);
        *span = *span + node_gap + get_width(&r.label);
    }
    for r in &row_labels {
        let row_ids: Vec<Id> = layers[r.rank]
            .iter()
            .filter(|id| lane_of(id) == r.lane)
            .cloned()
            .collect();
        let nodes_width = row_width(&row_ids);
        let before = row_spans
            .get(&row_key(r.rank, &r.lane, RowSide::Before))
            .copied()
            .unwrap_or(0.0);
        let after = row_spans
            .get(&row_key(r.rank, &r.lane, RowSide::After))
            .copied()
            .unwrap_or(0.0);
        let side = jmax(before, after);
        let w = lane_width
            .entry(lane_key(&r.lane).to_string())
            .or_insert(0.0);
        *w = jmax(*w, nodes_width + 2.0 * side);
    }
    let mut center_x: HashMap<Lane, f64> = HashMap::default();
    {
        let widths: Vec<f64> = columns
            .iter()
            .map(|l| lane_width.get(lane_key(l)).copied().unwrap_or(0.0))
            .collect();
        let total = widths.iter().fold(0.0, |a, b| a + b)
            + lane_gap * (columns.len().saturating_sub(1)) as f64;
        let mut cursor = -total / 2.0;
        for (i, l) in columns.iter().enumerate() {
            let w = widths[i];
            center_x.insert(l.clone(), cursor + w / 2.0);
            cursor += w;
            if i + 1 < columns.len() {
                cursor += lane_gap;
            }
        }
    }
    let title_gaps = if is_horizontal {
        HashMap::default()
    } else {
        nested_title_gaps(&data.nodes, &rank_of, direction == Dir::BT)
    };
    for (&gap, at) in &title_gaps {
        if gap >= 0 && ((gap + 1) as usize) < layers.len() {
            extra[gap as usize] += at.room;
        }
    }
    let mut gap_center_y: Vec<f64> = vec![0.0; layers.len()];
    let mut y_offset = 0.0;
    for (li, layer) in layers.iter().enumerate() {
        let layer_h = layer_heights[li];
        let mut by_lane: HashMap<Lane, Vec<Id>> = HashMap::default();
        for id in layer {
            by_lane.entry(lane_of(id)).or_default().push(id.clone());
        }
        for l in &columns {
            let Some(nodes) = by_lane.get(l).filter(|n| !n.is_empty()) else {
                continue;
            };
            let cx = center_x.get(l).copied().unwrap_or(f64::NAN);
            if nodes.len() == 1 {
                x.insert(nodes[0].clone(), cx);
                y.insert(nodes[0].clone(), y_offset + layer_h / 2.0);
            } else {
                let total = row_width(nodes);
                let mut start = cx - total / 2.0;
                for (i, id) in nodes.iter().enumerate() {
                    let w = get_width(id);
                    x.insert(id.clone(), start + w / 2.0);
                    y.insert(id.clone(), y_offset + layer_h / 2.0);
                    start += w + if i + 1 < nodes.len() {
                        gap_at(nodes, i)
                    } else {
                        0.0
                    };
                }
            }
        }
        let gap_size = layer_gap + extra[li];
        gap_center_y[li] = y_offset + layer_h + gap_size / 2.0;
        y_offset += layer_h + gap_size;
    }
    let xv = |x: &HashMap<Id, f64>, id: &str| x.get(id).copied().unwrap_or(f64::NAN);
    let mut row_edge: HashMap<String, f64> = HashMap::default();
    for r in &row_labels {
        let key = row_key(r.rank, &r.lane, r.side);
        if !row_edge.contains_key(&key) {
            let mut edge = if r.side == RowSide::Before {
                f64::INFINITY
            } else {
                f64::NEG_INFINITY
            };
            for id in layers[r.rank].iter().filter(|id| lane_of(id) == r.lane) {
                if r.side == RowSide::Before {
                    edge = jmin(edge, xv(&x, id) - get_width(id) / 2.0);
                } else {
                    edge = jmax(edge, xv(&x, id) + get_width(id) / 2.0);
                }
            }
            row_edge.insert(key.clone(), edge);
        }
        let w = get_width(&r.label);
        let dir = if r.side == RowSide::Before { -1.0 } else { 1.0 };
        let at = row_edge[&key] + dir * (node_gap + w / 2.0);
        x.insert(r.label.clone(), at);
        if let Some(first) = layers[r.rank].iter().find(|id| lane_of(id) == r.lane) {
            if let Some(&fy) = y.get(first) {
                y.insert(r.label.clone(), fy);
            } else {
                y.remove(&r.label);
            }
        }
        row_edge.insert(key, at + dir * (w / 2.0));
    }
    for group in &gap_groups {
        let wanted: Vec<f64> = group
            .iter()
            .map(|&k| {
                let l = &gap_labels[k];
                if l.crosses_lanes {
                    xv(&x, &l.end)
                } else {
                    (x.get(&l.start).copied().unwrap_or(0.0)
                        + x.get(&l.end).copied().unwrap_or(0.0))
                        / 2.0
                }
            })
            .collect();
        let mut order: Vec<usize> = (0..group.len()).collect();
        js_sort(&mut order, |&a, &b| {
            let d = wanted[a] - wanted[b];
            if d != 0.0 && !d.is_nan() {
                super::ord(d)
            } else {
                a.cmp(&b)
            }
        });
        let mut placed = vec![0.0; group.len()];
        let mut right = f64::NEG_INFINITY;
        for &i in &order {
            let w = get_width(&gap_labels[group[i]].label);
            placed[i] = jmax(wanted[i], right + node_gap + w / 2.0);
            right = placed[i] + w / 2.0;
        }
        let mean = |v: &[f64]| v.iter().fold(0.0, |a, b| a + b) / v.len() as f64;
        let shift = mean(&wanted) - mean(&placed);
        for (i, &k) in group.iter().enumerate() {
            let l = &gap_labels[k];
            x.insert(l.label.clone(), placed[i] + shift);
            let off = match title_gaps.get(&(l.gap as i64)) {
                None => 0.0,
                Some(t) => {
                    let mut around: HashSet<&str> = HashSet::default();
                    let mut p = get_node(&l.label).and_then(|n| n.parent());
                    while let Some(gid) = p.filter(|g| !g.is_empty() && !around.contains(g)) {
                        around.insert(gid);
                        p = get_node(gid).and_then(|n| n.parent());
                    }
                    let inside = t.groups.iter().any(|id| around.contains(id.as_str()));
                    (if inside == (direction == Dir::BT) {
                        -t.room
                    } else {
                        t.room
                    }) / 2.0
                }
            };
            y.insert(l.label.clone(), gap_center_y[l.gap] + off);
        }
    }
    for (label, near) in &unranked {
        let nx = x.get(near).copied().unwrap_or(0.0);
        let ny = y.get(near).copied().unwrap_or(0.0);
        x.insert(label.clone(), nx);
        y.insert(label.clone(), ny);
    }
    let mut by_ref: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut ref_slot: HashMap<&str, usize> = HashMap::default();
    for (i, e) in g.edges.iter().enumerate() {
        let rid = data.edges[e.rf].id.as_str();
        let k = *ref_slot.entry(rid).or_insert_with(|| {
            by_ref.push((e.rf, Vec::new()));
            by_ref.len() - 1
        });
        by_ref[k].1.push(i);
    }
    for (rf, chain) in &by_ref {
        let src = data.edges[*rf].start.as_str();
        let dst = data.edges[*rf].end.as_str();
        let mid_x = js_round(
            (x.get(src).copied().unwrap_or(0.0) + x.get(dst).copied().unwrap_or(0.0)) / 2.0,
        );
        for &e in chain {
            for vid in [&g.edges[e].src, &g.edges[e].dst] {
                if &**vid == src || &**vid == dst {
                    continue;
                }
                let dummy = match g.node_by_id.get(vid) {
                    Some(GNode::Dummy) => true,
                    Some(GNode::Data(i)) => data.nodes[*i].is_dummy,
                    None => false,
                };
                if dummy {
                    x.insert(vid.clone(), mid_x);
                }
            }
        }
    }
    Coords { x, y }
}
