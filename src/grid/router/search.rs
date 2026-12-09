//! `routerSearch.ts`: lexicographic A* over (length, bends, boundary
//! transitions, endpoint rank) on a visibility graph.

use super::geom::js_min;
use super::topology::{Graph, DEFAULT_MAX_ROUTING_ESTIMATED_BYTES};
use super::types::{GridSide, Point};
use super::{LimitReason, RouteErr};

const DEFAULT_MAX_EDGE_STATES: f64 = 100_000.0;
const DEFAULT_MAX_INVOCATION_STATES: f64 = 2_000_000.0;

/// `RouterTupleCost`.
pub(crate) type Cost = [f64; 4];

/// `compareTupleCost`.
pub(crate) fn compare_cost(a: &Cost, b: &Cost) -> i32 {
    for i in 0..4 {
        if a[i] < b[i] {
            return -1;
        }
        if a[i] > b[i] {
            return 1;
        }
    }
    0
}

pub(crate) struct SearchResult {
    pub points: Vec<Point>,
    pub cost: Cost,
}

/// `RouterSearchWorkspace`: flat state arrays reused across searches.
pub(crate) struct Workspace {
    cap: usize,
    state_vertices: Vec<i32>,
    orientations: Vec<u8>,
    g_lengths: Vec<f64>,
    g_bends: Vec<f64>,
    g_boundary: Vec<f64>,
    f_lengths: Vec<f64>,
    f_bends: Vec<f64>,
    predecessors: Vec<i32>,
    depths: Vec<i32>,
    ancestor4: Vec<i32>,
    best: Vec<i32>,
    heap_children: Vec<i32>,
    heap_siblings: Vec<i32>,
    heap_pairs: Vec<i32>,
    touched: Vec<usize>,
    vertex_ids: Vec<i32>,
}

impl Default for Workspace {
    fn default() -> Self {
        let cap = 256;
        Workspace {
            cap,
            state_vertices: vec![0; cap],
            orientations: vec![0; cap],
            g_lengths: vec![0.0; cap],
            g_bends: vec![0.0; cap],
            g_boundary: vec![0.0; cap],
            f_lengths: vec![0.0; cap],
            f_bends: vec![0.0; cap],
            predecessors: vec![0; cap],
            depths: vec![0; cap],
            ancestor4: vec![0; cap],
            best: vec![-1; cap],
            heap_children: vec![0; cap],
            heap_siblings: vec![0; cap],
            heap_pairs: Vec::new(),
            touched: Vec::new(),
            vertex_ids: Vec::new(),
        }
    }
}

impl Workspace {
    fn reset(&mut self, vertex_count: usize) {
        let best_length = vertex_count * 3;
        if self.best.len() < best_length {
            self.best = vec![-1; best_length];
        } else {
            for &i in &self.touched {
                self.best[i] = -1;
            }
        }
        self.touched.clear();
        self.heap_pairs.clear();
    }

    #[inline]
    fn set_best(&mut self, index: usize, state: i32) {
        if self.best[index] < 0 {
            self.touched.push(index);
        }
        self.best[index] = state;
    }

    fn ensure_capacity(&mut self, required: usize) {
        if self.cap >= required {
            return;
        }
        let cap = required.max(self.cap * 2);
        self.cap = cap;
        self.state_vertices.resize(cap, 0);
        self.orientations.resize(cap, 0);
        self.g_lengths.resize(cap, 0.0);
        self.g_bends.resize(cap, 0.0);
        self.g_boundary.resize(cap, 0.0);
        self.f_lengths.resize(cap, 0.0);
        self.f_bends.resize(cap, 0.0);
        self.predecessors.resize(cap, 0);
        self.depths.resize(cap, 0);
        self.ancestor4.resize(cap, 0);
        self.heap_children.resize(cap, 0);
        self.heap_siblings.resize(cap, 0);
    }

    /// `estimatedBytes()`: the typed arrays' byte lengths plus 8 per
    /// pending heap pair and touched best index.
    fn estimated_bytes(&self) -> f64 {
        (self.cap * (4 + 1 + 8 * 5 + 4 * 3 + 4 * 2) + self.best.len() * 4) as f64
            + ((self.heap_pairs.len() + self.touched.len()) * 8) as f64
    }
}

/// Remembers `arcAllowed` per base arc while the predicate is unchanged
/// (one candidate pass over one container), across its searches.
#[derive(Default)]
pub(crate) struct ArcMemo {
    stamps: Vec<u32>,
    generation: u32,
}

impl ArcMemo {
    /// Starts a pass over a topology with `arc_count` base arcs.
    pub(crate) fn begin(&mut self, arc_count: usize) {
        if self.stamps.len() < arc_count {
            self.stamps.resize(arc_count, 0);
        }
        self.generation += 1;
        if self.generation >= 1 << 30 {
            self.stamps.iter_mut().for_each(|s| *s = 0);
            self.generation = 1;
        }
    }
}

/// `assertSearchBudgetAvailable` with default caps.
pub(crate) fn assert_budget(budget: f64) -> Result<(), RouteErr> {
    if budget < DEFAULT_MAX_INVOCATION_STATES {
        Ok(())
    } else {
        Err(RouteErr::Limit {
            reason: LimitReason::SearchState,
            invocation: true,
        })
    }
}

/// `RouterSearchOptions`, as the sparse router passes them.
pub(crate) struct SearchOptions {
    pub endpoint_rank: f64,
    /// 0 none, 1 H, 2 V.
    pub initial_orientation: u8,
    pub initial_side: Option<GridSide>,
    pub initial_length: f64,
    pub target_orientation: u8,
    pub target_side: Option<GridSide>,
    pub target_length: f64,
    pub estimated_bytes_base: f64,
}

#[inline]
fn b(v: bool) -> f64 {
    if v {
        1.0
    } else {
        0.0
    }
}

/// `minimumBends`; orientations are 0 (none), 1 (H) or 2 (V).
#[inline]
fn minimum_bends(dx: f64, dy: f64, incoming: u8, target: u8) -> f64 {
    let ne = |o: u8, want: u8| if o != 0 { b(o != want) } else { 0.0 };
    if dx == 0.0 && dy == 0.0 {
        return if incoming != 0 && target != 0 {
            b(incoming != target)
        } else {
            0.0
        };
    }
    if dx == 0.0 {
        return ne(incoming, 2) + ne(target, 2);
    }
    if dy == 0.0 {
        return ne(incoming, 1) + ne(target, 1);
    }
    js_min(
        ne(incoming, 1) + 1.0 + ne(target, 2),
        ne(incoming, 2) + 1.0 + ne(target, 1),
    )
}

#[inline]
fn moves_toward_owner(from: Point, to: Point, side: GridSide) -> bool {
    match side {
        GridSide::Left => from.y == to.y && to.x > from.x,
        GridSide::Right => from.y == to.y && to.x < from.x,
        GridSide::Top => from.x == to.x && to.y > from.y,
        GridSide::Bottom => from.x == to.x && to.y < from.y,
    }
}

/// `a || b || ...` over comparator differences, as one number.
#[inline]
fn chain(values: &[f64]) -> f64 {
    for &v in values {
        if v != 0.0 && !v.is_nan() {
            return v;
        }
    }
    *values.last().unwrap()
}

struct S<'w> {
    ws: &'w mut Workspace,
}

impl S<'_> {
    #[inline]
    fn compare_states(&self, a: i32, b: i32) -> f64 {
        let w = &*self.ws;
        let (a, b) = (a as usize, b as usize);
        let d = w.f_lengths[a] - w.f_lengths[b];
        if d != 0.0 && !d.is_nan() {
            return d;
        }
        let d = w.f_bends[a] - w.f_bends[b];
        if d != 0.0 && !d.is_nan() {
            return d;
        }
        let d = w.g_boundary[a] - w.g_boundary[b];
        if d != 0.0 && !d.is_nan() {
            return d;
        }
        // nonCostOrder
        let d = w.state_vertices[a] - w.state_vertices[b];
        if d != 0 {
            return d as f64;
        }
        let d = w.orientations[a] as i32 - w.orientations[b] as i32;
        if d != 0 {
            return d as f64;
        }
        let d = w.predecessors[a] - w.predecessors[b];
        if d != 0 {
            return d as f64;
        }
        a as f64 - b as f64
    }

    fn compare_chains(&self, a: i32, b: i32) -> i32 {
        if a == b {
            return 0;
        }
        if a < 0 {
            return -1;
        }
        if b < 0 {
            return 1;
        }
        let w = &*self.ws;
        let depths = &w.depths;
        let pred = &w.predecessors;
        let anc = &w.ancestor4;
        let a_depth = depths[a as usize];
        let b_depth = depths[b as usize];
        let mut aa = a;
        let mut bb = b;
        while depths[aa as usize] > depths[bb as usize] {
            aa = pred[aa as usize];
        }
        while depths[bb as usize] > depths[aa as usize] {
            bb = pred[bb as usize];
        }
        if aa == bb {
            return a_depth - b_depth;
        }
        while anc[aa as usize] >= 0 && anc[bb as usize] >= 0 && anc[aa as usize] != anc[bb as usize]
        {
            aa = anc[aa as usize];
            bb = anc[bb as usize];
        }
        while pred[aa as usize] != pred[bb as usize] {
            aa = pred[aa as usize];
            bb = pred[bb as usize];
        }
        let d = w.state_vertices[aa as usize] - w.state_vertices[bb as usize];
        if d != 0 {
            return d;
        }
        w.orientations[aa as usize] as i32 - w.orientations[bb as usize] as i32
    }

    #[inline]
    fn meld(&mut self, first: i32, second: i32) -> i32 {
        if first < 0 {
            return second;
        }
        if second < 0 {
            return first;
        }
        if self.compare_states(first, second) <= 0.0 {
            let w = &mut *self.ws;
            w.heap_siblings[second as usize] = w.heap_children[first as usize];
            w.heap_children[first as usize] = second;
            return first;
        }
        let w = &mut *self.ws;
        w.heap_siblings[first as usize] = w.heap_children[second as usize];
        w.heap_children[second as usize] = first;
        second
    }
}

/// `findShortestRoute` with the options the sparse router uses.
/// `budget` is the invocation's `searchBudget.expandedStates`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn find_shortest_route(
    graph: &Graph,
    source_id: u32,
    target_id: u32,
    options: &SearchOptions,
    ws: &mut Workspace,
    budget: &mut f64,
    mut arc_allowed: Option<&mut dyn FnMut(Point, Point) -> bool>,
    mut memo: Option<&mut ArcMemo>,
) -> Result<Option<SearchResult>, RouteErr> {
    let source = graph.point(source_id);
    let target = graph.point(target_id);
    assert_budget(*budget)?;
    ws.reset(graph.vertex_count());
    let mut s = S { ws };
    let mut state_count: usize = 1;
    let rank = options.endpoint_rank;
    let edge_cap = DEFAULT_MAX_EDGE_STATES;
    let invocation_cap = DEFAULT_MAX_INVOCATION_STATES;
    let invocation_start = *budget;
    let max_bytes = DEFAULT_MAX_ROUTING_ESTIMATED_BYTES;
    let record_bytes = |w: &Workspace| -> Result<(), RouteErr> {
        let total = options.estimated_bytes_base + w.estimated_bytes();
        if total > max_bytes {
            return Err(RouteErr::Limit {
                reason: LimitReason::EstimatedMemory,
                invocation: false,
            });
        }
        Ok(())
    };
    record_bytes(s.ws)?;
    let mut expanded: f64 = 0.0;

    let mut heap_root: i32 = -1;
    let mut heap_size: usize = 0;
    macro_rules! heap_push {
        ($v:expr) => {{
            let v: i32 = $v;
            s.ws.heap_children[v as usize] = -1;
            s.ws.heap_siblings[v as usize] = -1;
            heap_root = s.meld(heap_root, v);
            heap_size += 1;
        }};
    }

    {
        let w = &mut *s.ws;
        w.state_vertices[0] = source_id as i32;
        w.orientations[0] = options.initial_orientation;
        w.g_lengths[0] = options.initial_length;
        w.g_bends[0] = 0.0;
        w.g_boundary[0] = 0.0;
        let dx = (source.x - target.x).abs();
        let dy = (source.y - target.y).abs();
        w.f_lengths[0] = options.initial_length + (dx + dy);
        w.f_bends[0] = minimum_bends(
            dx,
            dy,
            options.initial_orientation,
            options.target_orientation,
        );
        w.predecessors[0] = -1;
        w.depths[0] = 1;
        w.ancestor4[0] = -1;
        w.set_best(
            source_id as usize * 3 + options.initial_orientation as usize,
            0,
        );
    }
    heap_push!(0);

    let mut best_goal_state: i32 = -1;
    let mut best_goal_cost: Option<Cost> = None;

    while heap_size > 0 {
        let next = heap_root as usize;
        if let Some(goal) = best_goal_cost {
            let w = &*s.ws;
            let v = chain(&[
                w.f_lengths[next] - goal[0],
                w.f_bends[next] - goal[1],
                w.g_boundary[next] - goal[2],
                rank - goal[3],
            ]);
            if v > 0.0 {
                break;
            }
        }
        // heapPop
        let current = heap_root;
        {
            let mut pairs = std::mem::take(&mut s.ws.heap_pairs);
            pairs.clear();
            let mut child = s.ws.heap_children[current as usize];
            while child >= 0 {
                let nx = s.ws.heap_siblings[child as usize];
                s.ws.heap_siblings[child as usize] = -1;
                pairs.push(child);
                child = nx;
            }
            let len = pairs.len();
            let mut index = 0;
            while index + 1 < len {
                pairs[index >> 1] = s.meld(pairs[index], pairs[index + 1]);
                index += 2;
            }
            let mut pair_count = len.div_ceil(2);
            if len % 2 != 0 {
                pairs[pair_count - 1] = pairs[len - 1];
            }
            heap_root = -1;
            while pair_count > 0 {
                pair_count -= 1;
                heap_root = s.meld(pairs[pair_count], heap_root);
            }
            heap_size -= 1;
            s.ws.heap_pairs = pairs;
        }
        let cur = current as usize;
        let vertex = s.ws.state_vertices[cur];
        if s.ws.best[vertex as usize * 3 + s.ws.orientations[cur] as usize] != current {
            continue;
        }
        if expanded >= edge_cap || invocation_start + expanded >= invocation_cap {
            *budget += expanded;
            if best_goal_state >= 0 {
                if let Some(cost) = best_goal_cost {
                    return Ok(Some(reconstruct(s.ws, graph, best_goal_state, cost)));
                }
            }
            return Err(RouteErr::Limit {
                reason: LimitReason::SearchState,
                invocation: invocation_start + expanded >= invocation_cap,
            });
        }
        expanded += 1.0;

        if vertex as u32 == target_id {
            // considerGoal
            let w = &*s.ws;
            let o = w.orientations[cur];
            let completed: Cost = [
                w.g_lengths[cur] + options.target_length,
                w.g_bends[cur]
                    + b(options.target_orientation != 0
                        && o != 0
                        && options.target_orientation != o),
                w.g_boundary[cur],
                rank,
            ];
            let better = match &best_goal_cost {
                None => true,
                Some(goal) => {
                    let c = compare_cost(&completed, goal);
                    c < 0 || (c == 0 && s.compare_chains(current, best_goal_state) < 0)
                }
            };
            if better {
                best_goal_state = current;
                best_goal_cost = Some(completed);
            }
            continue;
        }

        let current_point = graph.point(vertex as u32);
        let (arcs, base_index) = graph.arcs_indexed(vertex as u32);
        for (ai, arc) in arcs.iter().enumerate() {
            // relaxArc
            let to = arc.to;
            let orientation = arc.ori;
            let next_point = graph.point(to);
            if let Some(f) = arc_allowed.as_mut() {
                let allowed = match memo.as_mut() {
                    Some(m) if base_index != u32::MAX => {
                        let i = base_index as usize + ai;
                        let stamp = m.stamps[i];
                        if stamp >> 1 == m.generation {
                            stamp & 1 == 1
                        } else {
                            let allowed = f(current_point, next_point);
                            m.stamps[i] = (m.generation << 1) | allowed as u32;
                            allowed
                        }
                    }
                    _ => f(current_point, next_point),
                };
                if !allowed {
                    continue;
                }
            }
            if let Some(side) = options.initial_side {
                if s.ws.predecessors[cur] < 0 && moves_toward_owner(current_point, next_point, side)
                {
                    continue;
                }
            }
            if let Some(side) = options.target_side {
                if to == target_id && moves_toward_owner(target, current_point, side) {
                    continue;
                }
            }
            let index = to as usize * 3 + orientation as usize;
            let w = &*s.ws;
            let previous = w.best[index];
            let length = w.g_lengths[cur] + arc.len;
            let co = w.orientations[cur];
            let bends = w.g_bends[cur] + b(co != 0 && co != orientation);
            let next_boundary = w.g_boundary[cur];
            if previous >= 0 {
                let p = previous as usize;
                let cmp = chain(&[
                    length - w.g_lengths[p],
                    bends - w.g_bends[p],
                    next_boundary - w.g_boundary[p],
                ]);
                if cmp > 0.0 || (cmp == 0.0 && s.compare_chains(current, w.predecessors[p]) >= 0) {
                    continue;
                }
            }
            let candidate = state_count;
            state_count += 1;
            if state_count > s.ws.cap {
                s.ws.ensure_capacity(state_count);
                // An exception here skips `commitExpandedStates`.
                record_bytes(s.ws)?;
            }
            let w = &mut *s.ws;
            w.state_vertices[candidate] = to as i32;
            w.orientations[candidate] = orientation;
            w.g_lengths[candidate] = length;
            w.g_bends[candidate] = bends;
            w.g_boundary[candidate] = next_boundary;
            let dx = (next_point.x - target.x).abs();
            let dy = (next_point.y - target.y).abs();
            w.f_lengths[candidate] = length + (dx + dy);
            w.f_bends[candidate] =
                bends + minimum_bends(dx, dy, orientation, options.target_orientation);
            w.predecessors[candidate] = current;
            w.depths[candidate] = w.depths[cur] + 1;
            let parent2 = w.predecessors[cur];
            let parent3 = if parent2 >= 0 {
                w.predecessors[parent2 as usize]
            } else {
                -1
            };
            w.ancestor4[candidate] = if parent3 >= 0 {
                w.predecessors[parent3 as usize]
            } else {
                -1
            };
            w.set_best(index, candidate as i32);
            heap_push!(candidate as i32);
        }
    }

    *budget += expanded;
    match best_goal_cost {
        Some(cost) if best_goal_state >= 0 => {
            Ok(Some(reconstruct(s.ws, graph, best_goal_state, cost)))
        }
        _ => Ok(None),
    }
}

fn reconstruct(ws: &mut Workspace, graph: &Graph, state: i32, cost: Cost) -> SearchResult {
    let ids = &mut ws.vertex_ids;
    ids.clear();
    let mut current = state;
    while current >= 0 {
        ids.push(ws.state_vertices[current as usize]);
        current = ws.predecessors[current as usize];
    }
    ids.reverse();
    // normalizePoints
    let mut result: Vec<Point> = Vec::with_capacity(ids.len());
    for &id in ids.iter() {
        let point = graph.point(id as u32);
        let n = result.len();
        if n >= 1 && result[n - 1].x == point.x && result[n - 1].y == point.y {
            continue;
        }
        if n >= 2 {
            let (bp, p) = (result[n - 2], result[n - 1]);
            if (bp.x == p.x && p.x == point.x) || (bp.y == p.y && p.y == point.y) {
                result[n - 1] = point;
                continue;
            }
        }
        result.push(point);
    }
    SearchResult {
        points: result,
        cost,
    }
}
