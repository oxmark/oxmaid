//! Ports `packages/layout-grid/src/search.ts` (Mermaid 13.0.0): A* over the lattice, from any
//! port of the source to any port of the target. A state is a crossing and the direction the
//! route arrived in (`crossing * 4 + direction`), so a turn has a price. Each expanded state
//! counts against a budget; nothing reads a clock.

use crate::grid::hash::HashMap;

use super::edges::Rect;
use super::lattice::Lattice;
use super::lines::STUB;
use crate::v13::core::svg::escape::js_max;

/// `COST`: what a route pays for, in px of length.
pub(crate) mod cost {
    pub const TURN: f64 = 30.0;
    pub const STUB: f64 = 120.0;
    pub const TOUCH: f64 = 20.0;
    pub const CROSS: f64 = 20.0;
    pub const SHARE: f64 = 150.0;
    pub const SHARE_PX: f64 = 3.0;
    pub const LABEL: f64 = 400.0;
}

/// `Port`: a place a route may start or end, a crossing and the direction the route runs there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Port {
    pub at: usize,
    /// 0 right, 1 down, 2 left, 3 up.
    pub dir: usize,
    pub cost: f64,
}

/// `Query`.
pub(crate) struct Query<'a> {
    pub from: &'a [Port],
    pub to: &'a [Port],
    /// The target's box, which the search steers by.
    pub goal: Rect,
    /// The route ends on the inside of `goal`: any run reaches it straight.
    pub inside: bool,
    /// 1 + the edge's index: the label it may run through.
    pub self_: i32,
    /// Where the route may turn, when not everywhere.
    pub turns: Option<&'a [Rect]>,
}

/// `Budget`: the work a layout may still do, in expanded states.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Budget {
    pub total: f64,
    pub search: f64,
    pub enough: f64,
}

/// `Workspace`: arrays over every state, kept for all the searches of one layout.
pub(crate) struct Workspace {
    pub cost: Vec<f64>,
    pub parent: Vec<i32>,
    pub epoch: Vec<u32>,
    /// `Float32Array`: a run's length is kept in single precision.
    pub run: Vec<f32>,
    pub flags: Vec<u8>,
    pub now: u32,
    /// For each box (by 1 + its index), the search that may run through it.
    pub open: Vec<u32>,
}

/// `workspace`.
pub(crate) fn workspace(l: &Lattice, boxes: usize) -> Workspace {
    let states = l.count * 4;
    Workspace {
        cost: vec![0.0; states],
        parent: vec![0; states],
        epoch: vec![0; states],
        run: vec![0.0; states],
        flags: vec![0; states],
        now: 0,
        open: vec![0; boxes + 1],
    }
}

const CLOSED: u8 = 1;
/// The route has not turned yet.
const FIRST: u8 = 2;
const GOAL: u8 = 4;
/// A port of the source: the route leaves it straight.
const START: u8 = 8;

/// `Heap`: a binary heap of states by estimated cost, then by distance left, then first in
/// first out.
#[derive(Default)]
struct Heap {
    /// `(f, h, n, state)`.
    items: Vec<(f64, f64, u64, usize)>,
    count: u64,
}

fn less(a: &(f64, f64, u64, usize), b: &(f64, f64, u64, usize)) -> bool {
    if a.0 != b.0 {
        return a.0 < b.0;
    }
    if a.1 != b.1 {
        return a.1 < b.1;
    }
    a.2 < b.2
}

impl Heap {
    fn len(&self) -> usize {
        self.items.len()
    }

    fn push(&mut self, f: f64, h: f64, state: usize) {
        let mut i = self.items.len();
        self.items.push((f, h, self.count, state));
        self.count += 1;
        while i > 0 {
            let up = (i - 1) >> 1;
            if !less(&self.items[i], &self.items[up]) {
                break;
            }
            self.items.swap(i, up);
            i = up;
        }
    }

    fn pop(&mut self) -> usize {
        let top = self.items[0].3;
        let last = self.items.len() - 1;
        self.items.swap(0, last);
        self.items.pop();
        let mut i = 0;
        loop {
            let a = 2 * i + 1;
            if a >= last {
                break;
            }
            let least = if a + 1 < last && less(&self.items[a + 1], &self.items[a]) {
                a + 1
            } else {
                a
            };
            if !less(&self.items[least], &self.items[i]) {
                break;
            }
            self.items.swap(i, least);
            i = least;
        }
        top
    }
}

/// `Run`: one search.
struct Run<'a, 'q> {
    l: &'a Lattice,
    ws: &'a mut Workspace,
    q: &'a Query<'q>,
    heap: Heap,
    goals: HashMap<usize, f64>,
    /// The cheapest state so far that ends the route.
    best: Option<usize>,
}

/// `left`: the least a route that runs in direction `dir` at crossing `v` still costs.
fn left(l: &Lattice, q: &Query<'_>, v: usize, dir: usize) -> f64 {
    if q.inside {
        return 0.0;
    }
    let g = &q.goal;
    let x = l.x[v];
    let y = l.y[v];
    let dx = js_max(js_max(g.x0 - x, 0.0), x - g.x1);
    let dy = js_max(js_max(g.y0 - y, 0.0), y - g.y1);
    let level = dir & 1 == 0;
    let forward = dir < 2;
    let (at, lo, hi, across) = if level {
        (x, g.x0, g.x1, dy)
    } else {
        (y, g.y0, g.y1, dx)
    };
    let behind = if forward { at > hi } else { at < lo };
    let mut turns = 2.0;
    if across == 0.0 {
        turns = if behind { 2.0 } else { 0.0 };
    } else if !behind {
        turns = 1.0;
    }
    dx + dy + turns * cost::TURN
}

/// `crossed`: whether a line crosses the run at crossing `v`.
fn crossed(l: &Lattice, v: usize, dir: usize) -> bool {
    l.next[v * 4 + ((dir + 1) & 3)] >= 0 || l.next[v * 4 + ((dir + 3) & 3)] >= 0
}

/// `traffic`: what the move along `arc` to crossing `to` costs beyond its length and turn.
fn traffic(r: &Run<'_, '_>, level: bool, arc: usize, to: usize, length: f64) -> f64 {
    let l = r.l;
    let mut c = 0.0;
    if (if level { l.used_h[arc] } else { l.used_v[arc] }) > 0 {
        c += cost::SHARE + cost::SHARE_PX * length;
    }
    let label = if level {
        l.label_h[arc]
    } else {
        l.label_v[arc]
    };
    if label != 0 && label != r.q.self_ {
        c += cost::LABEL;
    }
    if (if level {
        l.upright_at[to]
    } else {
        l.level_at[to]
    }) > 0
    {
        c += cost::CROSS;
    }
    c
}

/// `mayTurn`.
fn may_turn(r: &Run<'_, '_>, v: usize) -> bool {
    let Some(turns) = r.q.turns else {
        return true;
    };
    let x = r.l.x[v];
    let y = r.l.y[v];
    turns
        .iter()
        .any(|t| x >= t.x0 && x <= t.x1 && y >= t.y0 && y <= t.y1)
}

/// `reach`: writes a cheaper way to `target` and queues it.
fn reach(r: &mut Run<'_, '_>, target: usize, from: usize, c: f64, run: f64, flags: u8) {
    let now = r.ws.now;
    if r.ws.epoch[target] == now && ((r.ws.flags[target] & CLOSED) != 0 || r.ws.cost[target] <= c) {
        return;
    }
    r.ws.epoch[target] = now;
    r.ws.cost[target] = c;
    r.ws.parent[target] = from as i32;
    r.ws.run[target] = run as f32;
    r.ws.flags[target] = flags;
    if (flags & GOAL) != 0 && r.best.is_none_or_cheaper(&r.ws.cost, c) {
        r.best = Some(target);
    }
    let h = if (flags & GOAL) != 0 {
        0.0
    } else {
        left(r.l, r.q, target >> 2, target & 3)
    };
    r.heap.push(c + h, h, target);
}

trait Best {
    fn is_none_or_cheaper(&self, cost: &[f64], c: f64) -> bool;
}

impl Best for Option<usize> {
    fn is_none_or_cheaper(&self, cost: &[f64], c: f64) -> bool {
        match self {
            None => true,
            Some(b) => c < cost[*b],
        }
    }
}

/// `turnCost`.
fn turn_cost(r: &Run<'_, '_>, state: usize) -> f64 {
    let at = state >> 2;
    let mut c = cost::TURN;
    if (r.ws.flags[state] & FIRST) != 0 && f64::from(r.ws.run[state]) < STUB {
        c += cost::STUB;
    }
    if r.l.level_at[at] > 0 || r.l.upright_at[at] > 0 {
        c += cost::TOUCH;
    }
    c
}

/// `passable`: the arc is in no group that is shut to this edge.
fn passable(r: &Run<'_, '_>, level: bool, arc: usize) -> bool {
    let owner = if level {
        r.l.box_h[arc]
    } else {
        r.l.box_v[arc]
    };
    owner == 0 || r.ws.open[owner as usize] == r.ws.now
}

/// `arrive`: reaches `target` from `state` if the route can end or turn there.
fn arrive(r: &mut Run<'_, '_>, state: usize, target: usize, c: f64, run: f64, flags: u8) -> bool {
    if let Some(&goal) = r.goals.get(&target) {
        let stub = if run < STUB { cost::STUB } else { 0.0 };
        reach(r, target, state, c + goal + stub, run, GOAL);
        return true;
    }
    if !crossed(r.l, target >> 2, target & 3) || !may_turn(r, target >> 2) {
        return false;
    }
    reach(r, target, state, c, run, flags);
    true
}

/// `follow`: follows the run out of `state` in direction `dir` to the next crossing where the
/// route can end or turn, and reaches that.
fn follow(r: &mut Run<'_, '_>, state: usize, dir: usize) {
    let l = r.l;
    let turn = dir != (state & 3);
    let level = dir & 1 == 0;
    let flags = if turn { 0 } else { r.ws.flags[state] & FIRST };
    let mut at = state >> 2;
    let mut c = r.ws.cost[state] + if turn { turn_cost(r, state) } else { 0.0 };
    let mut run = if turn {
        0.0
    } else {
        f64::from(r.ws.run[state])
    };
    loop {
        let to = l.next[at * 4 + dir];
        if to < 0 {
            return;
        }
        let to = to as usize;
        let arc = if dir < 2 { at } else { to };
        if !passable(r, level, arc) {
            return;
        }
        let length = if level {
            (l.x[to] - l.x[at]).abs()
        } else {
            (l.y[to] - l.y[at]).abs()
        };
        at = to;
        c += length + traffic(r, level, arc, at, length);
        run += length;
        if arrive(r, state, at * 4 + dir, c, run, flags) {
            return;
        }
    }
}

/// `expand`: relaxes the three or fewer runs out of `state`.
fn expand(r: &mut Run<'_, '_>, state: usize) {
    let dir = state & 3;
    let start = (r.ws.flags[state] & START) != 0;
    for next in 0..4 {
        if next == (dir ^ 2) || (start && next != dir) {
            continue;
        }
        follow(r, state, next);
    }
}

/// `trace`: the crossings from the port the route left to `state`, one per arc.
fn trace(l: &Lattice, ws: &Workspace, state: usize) -> Vec<i32> {
    let mut out: Vec<i32> = vec![(state >> 2) as i32];
    let mut s = state;
    while ws.parent[s] >= 0 {
        let p = ws.parent[s] as usize;
        let to = p >> 2;
        let back = (s & 3) ^ 2;
        let mut v = s >> 2;
        while v != to {
            v = l.next[v * 4 + back] as usize;
            out.push(v as i32);
        }
        s = p;
    }
    out.reverse();
    out
}

/// `seed`: queues the ports the route may leave from.
fn seed(r: &mut Run<'_, '_>) {
    for p in r.q.from {
        let state = p.at * 4 + p.dir;
        if r.ws.epoch[state] == r.ws.now && r.ws.cost[state] <= p.cost {
            continue;
        }
        r.ws.epoch[state] = r.ws.now;
        r.ws.cost[state] = p.cost;
        r.ws.parent[state] = -1;
        r.ws.run[state] = 0.0;
        r.ws.flags[state] = FIRST | START;
        let h = left(r.l, r.q, p.at, p.dir);
        r.heap.push(p.cost + h, h, state);
    }
}

/// What `search` found.
pub(crate) enum Found {
    Path(Vec<i32>),
    None,
    Budget,
}

/// `search`: the cheapest route for `q` as its crossings, one per arc. The caller sets
/// `ws.open` for the boxes the edge may run through, with the value `ws.now + 1`.
pub(crate) fn search(l: &Lattice, ws: &mut Workspace, q: &Query<'_>, budget: &mut Budget) -> Found {
    ws.now = ws.now.wrapping_add(1);
    let mut r = Run {
        l,
        ws,
        q,
        heap: Heap::default(),
        goals: HashMap::with_capacity_and_hasher(q.to.len(), Default::default()),
        best: None,
    };
    for p in q.to {
        r.goals.insert(p.at * 4 + p.dir, p.cost);
    }
    seed(&mut r);
    let mut expanded = 0.0;
    while r.heap.len() > 0 {
        let state = r.heap.pop();
        let flags = r.ws.flags[state];
        if (flags & CLOSED) != 0 {
            continue;
        }
        if (flags & GOAL) != 0 {
            return Found::Path(trace(l, r.ws, state));
        }
        expanded += 1.0;
        // A route that is there is taken once the search has done `enough`.
        if let Some(best) = r.best {
            if expanded > budget.enough || budget.total <= 0.0 {
                return Found::Path(trace(l, r.ws, best));
            }
        }
        if expanded > budget.search || budget.total <= 0.0 {
            return Found::Budget;
        }
        budget.total -= 1.0;
        r.ws.flags[state] = flags | CLOSED;
        expand(&mut r, state);
    }
    Found::None
}
