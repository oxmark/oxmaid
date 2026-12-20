//! `selfLoops.ts`: a self-loop leaves and re-enters one side of its node, stacked
//! outward when the side already holds a loop, its lane widened to keep it inside.

use crate::grid::hash::{HashMap, HashSet};

use super::lane_fit::{grow_group_to_box, is_placed, widen_lane_side};
use super::lanes::LaneModel;
use super::{jmax, jmin, pt, Axis, Data, Node, Pt, RSide, Rect};
use crate::v13::core::layout::types::Dir;

const LOOP: f64 = 26.0;
const LABEL_CLEARANCE: f64 = 16.0;
const LABEL_GAP: f64 = 5.0;
const STACK_GAP: f64 = 12.0;
const LEG_STEP: f64 = 6.0;
const CORNER: f64 = 4.0;
const CLEAR_BUFFER: f64 = 3.0;
const SIDE_TOUCH: f64 = 1.0;
const LANE_MARGIN: f64 = 10.0;

fn box_from_center(c: Pt, w: f64, h: f64) -> Rect {
    Rect {
        left: c.x - w / 2.0,
        right: c.x + w / 2.0,
        top: c.y - h / 2.0,
        bottom: c.y + h / 2.0,
    }
}

fn rect_of(n: &Node) -> Rect {
    box_from_center(
        pt(n.x.unwrap_or(0.0), n.y.unwrap_or(0.0)),
        n.width.unwrap_or(0.0),
        n.height.unwrap_or(0.0),
    )
}

fn across(side: RSide) -> bool {
    side.horizontal()
}

fn to_point(side: RSide, u: f64, v: f64) -> Pt {
    if across(side) {
        pt(v, u)
    } else {
        pt(u, v)
    }
}

/// `selfLoopReach`: (standoff, reach).
fn self_loop_reach(label_out: Option<f64>, extra_out: f64) -> (f64, f64) {
    match label_out {
        None => (LOOP + extra_out, LOOP + extra_out),
        Some(l) => {
            let standoff = jmax(LOOP + extra_out, LABEL_CLEARANCE + extra_out + l / 2.0);
            (standoff, standoff + l / 2.0)
        }
    }
}

fn by_id(nodes: &[Node]) -> HashMap<&str, usize> {
    let mut m = HashMap::with_capacity_and_hasher(nodes.len(), Default::default());
    for (i, n) in nodes.iter().enumerate() {
        m.insert(n.id.as_str(), i);
    }
    m
}

/// `selfLoopRoomAcross`: the room each looped node needs across the flow.
pub(crate) fn self_loop_room_across(layout: &Data, is_horizontal: bool) -> HashMap<String, f64> {
    let ids = by_id(&layout.nodes);
    let mut room: HashMap<String, f64> = HashMap::default();
    for e in &layout.edges {
        if e.is_layout_only || e.start != e.end {
            continue;
        }
        let label = e
            .label_node_id
            .as_deref()
            .filter(|l| !l.is_empty())
            .and_then(|l| ids.get(l))
            .map(|&i| &layout.nodes[i]);
        let label_out =
            label.map(|l| if is_horizontal { l.height } else { l.width }.unwrap_or(0.0));
        let need = self_loop_reach(label_out, 0.0).1 + LANE_MARGIN;
        let cur = room.get(&e.start).copied().unwrap_or(0.0);
        room.insert(e.start.clone(), jmax(cur, need));
    }
    room
}

struct Candidate {
    points: Vec<Pt>,
    label_center: Option<Pt>,
    label_box: Option<Rect>,
    outer_edge: f64,
    reach: f64,
    bounds: Rect,
}

fn build_candidate(
    node: &Node,
    side: RSide,
    label: Option<&Node>,
    extra_out: f64,
    nest_level: f64,
) -> Candidate {
    let r = rect_of(node);
    let edge = match side {
        RSide::Left => r.left,
        RSide::Right => r.right,
        RSide::Top => r.top,
        RSide::Bottom => r.bottom,
    };
    let (lo, hi) = if across(side) {
        (r.top, r.bottom)
    } else {
        (r.left, r.right)
    };
    let mid = (lo + hi) / 2.0;
    let out = if matches!(side, RSide::Right | RSide::Bottom) {
        1.0
    } else {
        -1.0
    };
    let label_out = label.map(|l| if across(side) { l.width } else { l.height }.unwrap_or(0.0));
    let label_across = label.map(|l| if across(side) { l.height } else { l.width }.unwrap_or(0.0));
    let (standoff, reach) = self_loop_reach(label_out, extra_out);
    let far = edge + out * standoff;
    // `legOffset`.
    let side_length = hi - lo;
    let most = jmax(0.0, side_length / 2.0 - CORNER);
    let base = match label_across {
        None => side_length / 4.0,
        Some(a) => a / 2.0 + LABEL_GAP,
    };
    let offset = jmin(base + nest_level * LEG_STEP, most);
    let (a, b) = (mid - offset, mid + offset);
    let points = vec![
        to_point(side, a, edge),
        to_point(side, a, far),
        to_point(side, b, far),
        to_point(side, b, edge),
    ];
    let label_center = label.map(|_| to_point(side, mid, far));
    let label_box = label
        .zip(label_center)
        .map(|(l, c)| box_from_center(c, l.width.unwrap_or(0.0), l.height.unwrap_or(0.0)));
    let mut bounds = Rect {
        left: f64::INFINITY,
        right: f64::NEG_INFINITY,
        top: f64::INFINITY,
        bottom: f64::NEG_INFINITY,
    };
    for p in &points {
        bounds.left = jmin(bounds.left, p.x);
        bounds.right = jmax(bounds.right, p.x);
        bounds.top = jmin(bounds.top, p.y);
        bounds.bottom = jmax(bounds.bottom, p.y);
    }
    if let Some(lb) = &label_box {
        bounds.left = jmin(bounds.left, lb.left);
        bounds.right = jmax(bounds.right, lb.right);
        bounds.top = jmin(bounds.top, lb.top);
        bounds.bottom = jmax(bounds.bottom, lb.bottom);
    }
    Candidate {
        points,
        label_center,
        label_box,
        outer_edge: edge + out * reach,
        reach,
        bounds,
    }
}

fn preferred_sides(direction: Dir) -> [RSide; 4] {
    use RSide::*;
    match direction {
        Dir::LR => [Bottom, Top, Left, Right],
        Dir::RL => [Bottom, Top, Right, Left],
        Dir::BT => [Right, Left, Bottom, Top],
        Dir::TB => [Right, Left, Top, Bottom],
    }
}

fn side_at(node: &Node, p: Pt) -> Option<RSide> {
    let r = rect_of(node);
    if (p.x - r.left).abs() <= SIDE_TOUCH {
        Some(RSide::Left)
    } else if (p.x - r.right).abs() <= SIDE_TOUCH {
        Some(RSide::Right)
    } else if (p.y - r.top).abs() <= SIDE_TOUCH {
        Some(RSide::Top)
    } else if (p.y - r.bottom).abs() <= SIDE_TOUCH {
        Some(RSide::Bottom)
    } else {
        None
    }
}

fn boxes_meet(a: &Rect, b: &Rect, buf: f64) -> bool {
    a.left - buf < b.right
        && b.left < a.right + buf
        && a.top - buf < b.bottom
        && b.top < a.bottom + buf
}

fn segment_box(a: Pt, b: Pt) -> Rect {
    Rect {
        left: jmin(a.x, b.x),
        right: jmax(a.x, b.x),
        top: jmin(a.y, b.y),
        bottom: jmax(a.y, b.y),
    }
}

fn shift_pt(p: Pt, axis: Axis, by: f64) -> Pt {
    if by == 0.0 {
        return p;
    }
    p.with(axis, p.get(axis) + by)
}

fn shift_box(b: Rect, axis: Axis, by: f64) -> Rect {
    if by == 0.0 {
        return b;
    }
    match axis {
        Axis::X => Rect {
            left: b.left + by,
            right: b.right + by,
            ..b
        },
        Axis::Y => Rect {
            top: b.top + by,
            bottom: b.bottom + by,
            ..b
        },
    }
}

#[derive(Clone, Copy)]
struct Plan {
    axis: Axis,
    lo_side: bool,
    grow: f64,
    cut: f64,
    shift_candidate: f64,
}

fn shift_coord(p: Pt, plan: &Plan) -> Pt {
    if plan.grow > 0.0 && p.get(plan.axis) >= plan.cut {
        shift_pt(p, plan.axis, plan.grow)
    } else {
        p
    }
}

fn lane_widening(
    direction: Dir,
    lane: Option<&Node>,
    side: RSide,
    outer_edge: f64,
    nested_depth: usize,
) -> Plan {
    let sideways = matches!(direction, Dir::LR | Dir::RL);
    let axis = if sideways { Axis::Y } else { Axis::X };
    let cross = if sideways {
        matches!(side, RSide::Top | RSide::Bottom)
    } else {
        side.horizontal()
    };
    let Some(lane) = lane.filter(|l| cross && is_placed(l)) else {
        return Plan {
            axis,
            lo_side: false,
            grow: 0.0,
            cut: f64::INFINITY,
            shift_candidate: 0.0,
        };
    };
    let half = match axis {
        Axis::X => lane.width,
        Axis::Y => lane.height,
    }
    .unwrap_or(0.0)
        / 2.0;
    let center = lane.at(axis).unwrap_or(0.0);
    let margin = (nested_depth + 1) as f64 * LANE_MARGIN;
    if matches!(side, RSide::Left | RSide::Top) {
        let lo = center - half;
        let grow = jmax(0.0, lo + margin - outer_edge);
        return Plan {
            axis,
            lo_side: true,
            grow,
            cut: lo + 0.5,
            shift_candidate: grow,
        };
    }
    let hi = center + half;
    Plan {
        axis,
        lo_side: false,
        grow: jmax(0.0, outer_edge - (hi - margin)),
        cut: hi - 0.5,
        shift_candidate: 0.0,
    }
}

fn candidate_hits_box(points: &[Pt], label_box: Option<&Rect>, target: &Rect) -> bool {
    if label_box.is_some_and(|l| boxes_meet(l, target, CLEAR_BUFFER)) {
        return true;
    }
    (1..points.len())
        .any(|i| boxes_meet(&segment_box(points[i - 1], points[i]), target, CLEAR_BUFFER))
}

struct Ctx<'a> {
    data: &'a Data,
    edge: usize,
    node: usize,
    label: Option<usize>,
    lane: Option<usize>,
    nested_depth: usize,
    stack: &'a HashMap<(String, RSide), (f64, f64)>,
}

impl Ctx<'_> {
    fn node(&self) -> &Node {
        &self.data.nodes[self.node]
    }

    fn label(&self) -> Option<&Node> {
        self.label.map(|l| &self.data.nodes[l])
    }

    fn lane(&self) -> Option<&Node> {
        self.lane.map(|l| &self.data.nodes[l])
    }

    fn candidate(&self, side: RSide, extra_out: f64, nest_level: f64) -> Candidate {
        build_candidate(self.node(), side, self.label(), extra_out, nest_level)
    }

    fn plan(&self, side: RSide, c: &Candidate) -> Plan {
        lane_widening(
            self.data.direction,
            self.lane(),
            side,
            c.outer_edge,
            self.nested_depth,
        )
    }

    fn shifted(&self, c: &Candidate, plan: &Plan) -> (Vec<Pt>, Option<Rect>) {
        (
            c.points
                .iter()
                .map(|&p| shift_pt(p, plan.axis, plan.shift_candidate))
                .collect(),
            c.label_box
                .map(|b| shift_box(b, plan.axis, plan.shift_candidate)),
        )
    }

    fn hits_other_node(&self, pts: &[Pt], lbox: Option<&Rect>, plan: &Plan) -> bool {
        self.data.nodes.iter().enumerate().any(|(i, n)| {
            if i == self.node || Some(i) == self.label || n.is_group {
                return false;
            }
            let (Some(_), Some(_)) = (n.x, n.y) else {
                return false;
            };
            let by = if plan.grow > 0.0 && n.at(plan.axis).is_some_and(|v| v >= plan.cut) {
                plan.grow
            } else {
                0.0
            };
            candidate_hits_box(pts, lbox, &shift_box(rect_of(n), plan.axis, by))
        })
    }

    fn some_edge_segment(&self, plan: &Plan, mut pred: impl FnMut(&Rect) -> bool) -> bool {
        for (k, e) in self.data.edges.iter().enumerate() {
            let Some(p) = &e.points else { continue };
            if k == self.edge || e.is_layout_only || p.len() < 2 {
                continue;
            }
            for j in 1..p.len() {
                if pred(&segment_box(
                    shift_coord(p[j - 1], plan),
                    shift_coord(p[j], plan),
                )) {
                    return true;
                }
            }
        }
        false
    }

    fn clear_with_shift(&self, c: &Candidate, plan: &Plan, label_only: bool) -> bool {
        let (pts, lbox) = self.shifted(c, plan);
        if self.hits_other_node(&pts, lbox.as_ref(), plan) {
            return false;
        }
        if label_only && lbox.is_none() {
            return true;
        }
        !self.some_edge_segment(plan, |seg| {
            if label_only {
                boxes_meet(lbox.as_ref().expect("checked above"), seg, CLEAR_BUFFER)
            } else {
                candidate_hits_box(&pts, lbox.as_ref(), seg)
            }
        })
    }

    fn extra_to_clear_label(&self, side: RSide, c: &Candidate, plan: &Plan) -> f64 {
        let (_, lbox) = self.shifted(c, plan);
        let Some(l) = lbox else { return 0.0 };
        let mut extra = 0.0;
        self.some_edge_segment(plan, |seg| {
            if boxes_meet(&l, seg, CLEAR_BUFFER) {
                let past = match side {
                    RSide::Right => seg.right + CLEAR_BUFFER - l.left,
                    RSide::Left => l.right - (seg.left - CLEAR_BUFFER),
                    RSide::Bottom => seg.bottom + CLEAR_BUFFER - l.top,
                    RSide::Top => l.bottom - (seg.top - CLEAR_BUFFER),
                };
                extra = jmax(extra, past);
            }
            false
        });
        extra
    }

    /// `stackedChoice`: (side, extra out, nest level).
    fn stacked(&self, side: RSide, use_stack: bool) -> (RSide, f64, f64) {
        let entry = if use_stack {
            self.stack.get(&(self.node().id.clone(), side))
        } else {
            None
        };
        match entry {
            Some(&(reach, count)) => (side, reach + STACK_GAP, count),
            None => (side, 0.0, 0.0),
        }
    }

    fn first_clear_side(&self, sides: &[RSide], use_stack: bool) -> Option<(RSide, f64, f64)> {
        for &side in sides {
            let choice = self.stacked(side, use_stack);
            let c = self.candidate(side, choice.1, choice.2);
            let plan = self.plan(side, &c);
            if self.clear_with_shift(&c, &plan, false) {
                return Some(choice);
            }
        }
        None
    }

    fn first_label_side(&self, sides: &[RSide]) -> Option<(RSide, f64, f64)> {
        for &side in sides {
            let (_, extra_out, nest) = self.stacked(side, true);
            let c = self.candidate(side, extra_out, nest);
            let plan = self.plan(side, &c);
            let bump = self.extra_to_clear_label(side, &c, &plan);
            let total = extra_out + bump;
            let next = if bump > 0.0 {
                self.candidate(side, total, nest)
            } else {
                c
            };
            let next_plan = self.plan(side, &next);
            if self.clear_with_shift(&next, &next_plan, true) {
                return Some((side, total, nest));
            }
        }
        None
    }

    fn pick_side(&self) -> (RSide, f64, f64) {
        let sides = preferred_sides(self.data.direction);
        let mut by_other = HashSet::default();
        let mut by_loop = HashSet::default();
        let node = self.node();
        for (k, e) in self.data.edges.iter().enumerate() {
            let Some(p) = e.points.as_deref().filter(|p| !p.is_empty()) else {
                continue;
            };
            if k == self.edge || e.is_layout_only {
                continue;
            }
            let bucket = if e.start == e.end {
                &mut by_loop
            } else {
                &mut by_other
            };
            if e.start == node.id {
                bucket.extend(side_at(node, p[0]));
            }
            if e.end == node.id {
                bucket.extend(side_at(node, p[p.len() - 1]));
            }
        }
        let non_other: Vec<RSide> = sides
            .iter()
            .copied()
            .filter(|s| !by_other.contains(s))
            .collect();
        let free: Vec<RSide> = non_other
            .iter()
            .copied()
            .filter(|s| !by_loop.contains(s))
            .collect();
        let looped: Vec<RSide> = non_other
            .iter()
            .copied()
            .filter(|s| by_loop.contains(s))
            .collect();
        self.first_clear_side(&free, false)
            .or_else(|| self.first_clear_side(&looped, true))
            .or_else(|| self.first_label_side(&non_other))
            .or_else(|| non_other.first().map(|&s| self.stacked(s, true)))
            .or_else(|| self.first_clear_side(&sides, true))
            .unwrap_or_else(|| self.stacked(sides[0], true))
    }
}

/// `ancestryOf`: the node's lane and the groups between it and the lane.
fn ancestry_of(
    data: &Data,
    node: usize,
    ids: &HashMap<&str, usize>,
    lanes: &LaneModel,
) -> (Option<usize>, Vec<usize>) {
    let n = &data.nodes[node];
    if n.is_group && lanes.is_lane(&n.id) {
        return (None, Vec::new());
    }
    let mut nested = Vec::new();
    let mut seen: HashSet<&str> = HashSet::default();
    seen.insert(n.id.as_str());
    let mut p = n.parent_id.as_deref();
    while let Some(id) = p {
        if seen.contains(id) {
            break;
        }
        seen.insert(id);
        let Some(&g) = ids.get(id) else { break };
        let group = &data.nodes[g];
        if !group.is_group {
            break;
        }
        if lanes.is_lane(&group.id) {
            return (Some(g), nested);
        }
        nested.push(g);
        p = group.parent_id.as_deref();
    }
    (None, nested)
}

/// `routeSelfLoops`.
pub(crate) fn route_self_loops(data: &mut Data) {
    let ids: HashMap<String, usize> = by_id(&data.nodes)
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    let lanes = LaneModel::new(&data.nodes);
    let mut stack: HashMap<(String, RSide), (f64, f64)> = HashMap::default();
    let id_refs: HashMap<&str, usize> = ids.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    for k in 0..data.edges.len() {
        let e = &data.edges[k];
        if e.is_layout_only || e.start != e.end {
            continue;
        }
        let Some(&node) = ids.get(&e.start) else {
            continue;
        };
        let label = e
            .label_node_id
            .as_deref()
            .filter(|l| !l.is_empty())
            .and_then(|l| ids.get(l))
            .copied();
        let (lane, nested) = ancestry_of(data, node, &id_refs, &lanes);
        let (side, extra_out, nest) = Ctx {
            data,
            edge: k,
            node,
            label,
            lane,
            nested_depth: nested.len(),
            stack: &stack,
        }
        .pick_side();
        let label_node = |d: &Data| label.map(|l| d.nodes[l].clone());
        let mut c = build_candidate(
            &data.nodes[node],
            side,
            label_node(data).as_ref(),
            extra_out,
            nest,
        );
        let plan = lane_widening(
            data.direction,
            lane.map(|l| &data.nodes[l]),
            side,
            c.outer_edge,
            nested.len(),
        );
        if let (true, Some(l)) = (plan.grow > 0.0, lane) {
            widen_lane_side(data, l, plan.axis, plan.lo_side, plan.grow);
            c = build_candidate(
                &data.nodes[node],
                side,
                label_node(data).as_ref(),
                extra_out,
                nest,
            );
        }
        data.edges[k].points = Some(c.points.clone());
        if let (Some(l), Some(center)) = (label, c.label_center) {
            data.nodes[l].x = Some(center.x);
            data.nodes[l].y = Some(center.y);
        }
        stack.insert((data.nodes[node].id.clone(), side), (c.reach, nest + 1.0));
        let mut b = c.bounds;
        for g in nested {
            grow_group_to_box(data, g, b, LANE_MARGIN);
            b = rect_of(&data.nodes[g]);
        }
    }
}
