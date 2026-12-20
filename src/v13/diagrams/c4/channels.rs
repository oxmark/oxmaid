//! The C4 router's last search before a straight line (#774): an orthogonal path through the
//! channels between the shapes, found with Dijkstra's search over the lanes between each two
//! neighbouring shape edges, charged to the router's work budget.
//!
//! Ports `packages/diagram-c4/src/layout/channels.ts`.

use std::collections::{BinaryHeap, HashMap};

use super::layout::M;
use super::route::Work;
use super::shapes::Outline;

/// A place a path may leave or reach a shape, and the way out of it (`Port`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Port {
    pub x: f64,
    pub y: f64,
    pub dx: i32,
    pub dy: i32,
}

/// A path found (`Channel`).
pub(crate) struct Channel {
    pub points: Vec<f64>,
    pub start: usize,
    pub end: usize,
}

const WAYS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

fn way_of(dx: i32, dy: i32) -> usize {
    WAYS.iter()
        .position(|&(x, y)| x == dx && y == dy)
        .unwrap_or(0)
}

fn sort(v: &mut Vec<f64>) {
    v.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
    v.dedup();
}

/// `lanesOf`.
fn lanes_of(mut edges: Vec<f64>, ports: impl Iterator<Item = f64>) -> Vec<f64> {
    sort(&mut edges);
    let mut out: Vec<f64> = ports.collect();
    if let (Some(&first), Some(&last)) = (edges.first(), edges.last()) {
        out.push(first - M::LANE);
        out.push(last + M::LANE);
    }
    for w in edges.windows(2) {
        out.push((w[0] + w[1]) / 2.0);
    }
    // `new Set` keeps -0 and 0 as one, as `dedup` does.
    sort(&mut out);
    out
}

/// `lowerBound`.
fn lower_bound(list: &[f64], v: f64, past: bool) -> usize {
    let (mut lo, mut hi) = (0, list.len());
    while lo < hi {
        let mid = (lo + hi) >> 1;
        if list[mid] < v || (past && list[mid] == v) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

/// A heap entry: least cost first, ties in the order pushed.
#[derive(PartialEq)]
struct Entry(f64, usize, usize);

impl Eq for Entry {}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // `BinaryHeap` is a max-heap: the entry that comes first is the greatest.
        let before = |p: &Entry, q: &Entry| p.0 < q.0 || (p.0 == q.0 && p.1 < q.1);
        if before(self, other) {
            std::cmp::Ordering::Greater
        } else if before(other, self) {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    }
}

struct Grid {
    xs: Vec<f64>,
    ys: Vec<f64>,
    blocked: Vec<bool>,
    down: Vec<u32>,
    across: Vec<u32>,
}

/// `mark`: counts each stretch (at, from, to) across the steps it cuts.
fn mark(
    count: &mut [u32],
    stretches: &[f64],
    along: &[f64],
    other: &[f64],
    index: &dyn Fn(usize, usize) -> usize,
    work: &Work,
) {
    work.charge(stretches.len() as f64 / 3.0);
    for s in stretches.chunks_exact(3) {
        let j = lower_bound(other, s[0], false);
        if j == 0 || j >= other.len() {
            continue;
        }
        let j = j - 1;
        let i1 = lower_bound(along, s[2], false);
        for i in lower_bound(along, s[1], true)..i1 {
            // A `Uint16Array` count: it wraps past 65535.
            let c = &mut count[index(i, j)];
            *c = (*c + 1) & 0xffff;
        }
    }
}

fn grid_of(
    ports: &[Port],
    blocks: &[Outline],
    upright: &[f64],
    level: &[f64],
    work: &Work,
) -> Option<Grid> {
    let xs = lanes_of(
        blocks.iter().flat_map(|b| [b.x, b.x + b.width]).collect(),
        ports.iter().map(|p| p.x),
    );
    let ys = lanes_of(
        blocks.iter().flat_map(|b| [b.y, b.y + b.height]).collect(),
        ports.iter().map(|p| p.y),
    );
    work.charge((xs.len() * ys.len()) as f64 + blocks.len() as f64);
    if work.done() {
        return None;
    }
    let ny = ys.len();
    let mut blocked = vec![false; xs.len() * ny];
    for b in blocks {
        let i1 = lower_bound(&xs, b.x + b.width, true);
        let j0 = lower_bound(&ys, b.y, false);
        let j1 = lower_bound(&ys, b.y + b.height, true);
        for i in lower_bound(&xs, b.x, false)..i1 {
            for j in j0..j1 {
                blocked[i * ny + j] = true;
            }
        }
    }
    for p in ports {
        let k = lower_bound(&xs, p.x, false) * ny + lower_bound(&ys, p.y, false);
        if let Some(b) = blocked.get_mut(k) {
            *b = false;
        }
    }
    let mut down = vec![0u32; blocked.len()];
    let mut across = vec![0u32; blocked.len()];
    mark(&mut down, level, &xs, &ys, &|i, j| i * ny + j, work);
    mark(&mut across, upright, &ys, &xs, &|j, i| i * ny + j, work);
    Some(Grid {
        xs,
        ys,
        blocked,
        down,
        across,
    })
}

/// `channelPath`: the path with the least length, bends and crossings from one of `starts`
/// to one of `ends`, along the lanes between `blocks`.
pub(crate) fn channel_path(
    starts: &[Port],
    ends: &[Port],
    blocks: &[Outline],
    upright: &[f64],
    level: &[f64],
    work: &Work,
) -> Option<Channel> {
    let ports: Vec<Port> = starts.iter().chain(ends).copied().collect();
    let grid = grid_of(&ports, blocks, upright, level, work)?;
    let (nx, ny) = (grid.xs.len(), grid.ys.len());
    let node =
        |p: &Port| lower_bound(&grid.xs, p.x, false) * ny + lower_bound(&grid.ys, p.y, false);
    let states = nx * ny * 4;
    let mut best = vec![f64::INFINITY; states];
    let mut from = vec![usize::MAX; states];
    let mut heap = BinaryHeap::new();
    let mut seq = 0usize;
    for p in starts {
        let s = node(p) * 4 + way_of(p.dx, p.dy);
        if s < states {
            best[s] = 0.0;
        }
        heap.push(Entry(0.0, seq, s));
        seq += 1;
    }
    let mut goal: HashMap<usize, usize> = HashMap::new();
    for (k, p) in ends.iter().enumerate() {
        goal.insert(node(p) * 4 + way_of(-p.dx, -p.dy), k);
    }
    while let Some(Entry(cost, _, state)) = heap.pop() {
        work.charge(1.0);
        if work.done() {
            return None;
        }
        if state >= states || cost > best[state] {
            continue;
        }
        if let Some(&end) = goal.get(&state) {
            let mut nodes = Vec::new();
            let mut s = state;
            loop {
                nodes.push(s >> 2);
                if from[s] == usize::MAX {
                    break;
                }
                s = from[s];
            }
            nodes.reverse();
            let start = starts.iter().position(|p| node(p) == nodes[0]).unwrap_or(0);
            return Some(Channel {
                points: corners_of(&nodes, &grid),
                start,
                end,
            });
        }
        // `relax`.
        let n = state >> 2;
        let way = state & 3;
        let (i, j) = (n / ny, n % ny);
        for (next, &(dx, dy)) in WAYS.iter().enumerate() {
            let ni = i as i64 + dx as i64;
            let nj = j as i64 + dy as i64;
            if next == (way ^ 1) || ni < 0 || nj < 0 || ni >= nx as i64 || nj >= ny as i64 {
                continue;
            }
            let (ni, nj) = (ni as usize, nj as usize);
            let m = ni * ny + nj;
            if grid.blocked[m] {
                continue;
            }
            let bend = if next == way { 0.0 } else { M::CHANNEL_BEND };
            let cut = if dx != 0 {
                grid.across[i.min(ni) * ny + j]
            } else {
                grid.down[i * ny + j.min(nj)]
            };
            let total = cost
                + (grid.xs[ni] - grid.xs[i]).abs()
                + (grid.ys[nj] - grid.ys[j]).abs()
                + bend
                + cut as f64 * M::CHANNEL_CROSSING;
            let t = m * 4 + next;
            if total < best[t] {
                best[t] = total;
                from[t] = state;
                heap.push(Entry(total, seq, t));
                seq += 1;
            }
        }
    }
    None
}

/// `cornersOf`: the ends and the bends of a path through grid crossings.
fn corners_of(nodes: &[usize], grid: &Grid) -> Vec<f64> {
    let ny = grid.ys.len();
    let at: Vec<(f64, f64)> = nodes
        .iter()
        .map(|&n| (grid.xs[n / ny], grid.ys[n % ny]))
        .collect();
    let mut out = Vec::new();
    for (k, &(x, y)) in at.iter().enumerate() {
        if k > 0 && k + 1 < at.len() {
            let (prev, next) = (at[k - 1], at[k + 1]);
            if (prev.0 == x && x == next.0) || (prev.1 == y && y == next.1) {
                continue;
            }
        }
        out.push(x);
        out.push(y);
    }
    out
}
