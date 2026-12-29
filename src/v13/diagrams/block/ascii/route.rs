//! The edges' routes in cells, `src/ascii/route.ts`: A* over the cells left free by the blocks,
//! a frame crossed at a price and another edge only at a right angle.

use std::collections::{HashMap, HashSet};

use crate::v13::core::ascii::{
    check_cell_work, opposite, Cell, CellRect, Dir4, Heap, HeapTies, DOWN, DX, DY, LEFT, RIGHT, UP,
};
use crate::Result;

/// What a turn, a frame's border and a crossing cost, besides the cell.
const TURN: f64 = 3.0;
const FRAME: f64 = 2.0;
const CROSS: f64 = 2.0;
/// Per cell off the middle of a side.
const OFF_MIDDLE: f64 = 0.01;
/// `windows`: the cells around the two ends that are searched, then more.
const WINDOWS: [i64; 3] = [4, 12, i64::MAX];
/// `maxSearch`: the states one search visits.
const MAX_SEARCH: usize = 200_000;
/// The most cells of a board, and the most states all the searches of a drawing visit: a guard
/// of this port, as Mermaid 13 has none.
const MAX_BOARD: usize = 16_000_000;
const MAX_WORK: usize = 60_000_000;

/// `Cell` of the board: what a cell holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Free,
    Wall,
    FrameH,
    FrameV,
}

/// `Use`: how the edges use a cell.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Use {
    None,
    H,
    V,
    Taken,
}

/// `EndSpec`: the box an edge leaves or reaches.
pub(super) struct EndSpec<'a> {
    pub rect: CellRect,
    /// The edge goes to a block inside the box.
    pub inside: bool,
    /// The one side to use.
    pub side: Option<Dir4>,
    pub marks: &'a HashSet<usize>,
}

/// `Route`.
pub(super) struct Route {
    pub cells: Vec<Cell>,
    /// The direction from each end into its box.
    pub start_into: Dir4,
    pub end_into: Dir4,
}

/// `Board`.
pub(super) struct Board {
    pub width: i64,
    pub height: i64,
    kind: Vec<Kind>,
    used: Vec<Use>,
    /// The edge whose run a cell is on, -1 for several.
    owner: Vec<i32>,
}

impl Board {
    pub(super) fn new(width: i64, height: i64) -> Result<Board> {
        check_cell_work(width as f64 * height as f64, MAX_BOARD)?;
        let cells = (width * height) as usize;
        Ok(Board {
            width,
            height,
            kind: vec![Kind::Free; cells],
            used: vec![Use::None; cells],
            owner: vec![0; cells],
        })
    }

    pub(super) fn len(&self) -> usize {
        self.kind.len()
    }

    pub(super) fn at(&self, x: i64, y: i64) -> usize {
        (y * self.width + x) as usize
    }

    fn cell(&self, i: usize) -> Cell {
        let i = i as i64;
        Cell::new(i % self.width, i / self.width)
    }

    pub(super) fn inside(&self, x: i64, y: i64) -> bool {
        x >= 0 && y >= 0 && x < self.width && y < self.height
    }

    pub(super) fn empty(&self, i: usize) -> bool {
        self.kind[i] == Kind::Free && self.used[i] == Use::None
    }

    /// Whether cell `i` is on a straight run of `edge` alone.
    pub(super) fn run_of(&self, i: usize, edge: usize, used: Use) -> bool {
        self.owner[i] == edge as i32 + 1 && self.used[i] == used
    }

    pub(super) fn wall(&mut self, r: &CellRect) {
        for y in r.y..=r.bottom() {
            let from = self.at(r.x, y);
            self.kind[from..from + r.width as usize].fill(Kind::Wall);
        }
    }

    /// A frame's border; its corners and its title (first cell, width) are walls.
    pub(super) fn frame(&mut self, r: &CellRect, title: Option<(i64, i64)>) {
        let (right, bottom) = (r.right(), r.bottom());
        let mut set = |x: i64, y: i64, kind: Kind| {
            let i = self.at(x, y);
            self.kind[i] = kind;
        };
        for x in r.x..=right {
            set(x, r.y, Kind::FrameH);
            set(x, bottom, Kind::FrameH);
        }
        for y in r.y..=bottom {
            set(r.x, y, Kind::FrameV);
            set(right, y, Kind::FrameV);
        }
        for (x, y) in [(r.x, r.y), (right, r.y), (r.x, bottom), (right, bottom)] {
            set(x, y, Kind::Wall);
        }
        if let Some((from, width)) = title {
            for x in from..from + width {
                set(x, r.y, Kind::Wall);
            }
        }
    }

    /// `mark`: the cells of a route, used by `edge`.
    fn mark(&mut self, cells: &[usize], edge: usize) {
        for (k, &i) in cells.iter().enumerate() {
            let free = self.kind[i] == Kind::Free;
            let mut used = Use::Taken;
            if k > 0 && k + 1 < cells.len() && free {
                let across = cells[k - 1].abs_diff(cells[k + 1]);
                if across == 2 {
                    used = Use::H;
                } else if across == 2 * self.width as usize {
                    used = Use::V;
                }
            }
            let fresh = self.used[i] == Use::None;
            self.owner[i] = if fresh && self.owner[i] == 0 {
                edge as i32 + 1
            } else {
                -1
            };
            self.used[i] = if fresh && free { used } else { Use::Taken };
        }
    }
}

/// The cells beside a box an edge may start from, each with the direction into the box, in
/// the order found.
#[derive(Default)]
struct Ports {
    order: Vec<(usize, Dir4)>,
    index: HashMap<usize, usize>,
}

impl Ports {
    /// `ports`; `open` takes the cells already used too.
    fn of(board: &Board, end: &EndSpec<'_>, open: bool) -> Ports {
        let mut out = Ports::default();
        let r = &end.rect;
        let mut add = |bx: i64, by: i64, side: Dir4| {
            if end.marks.contains(&board.at(bx, by)) {
                return;
            }
            let step = if end.inside { opposite(side) } else { side };
            let (x, y) = (bx + DX[usize::from(step)], by + DY[usize::from(step)]);
            if !board.inside(x, y) {
                return;
            }
            let i = board.at(x, y);
            if !open && !board.empty(i) {
                return;
            }
            let at = *out.index.entry(i).or_insert(out.order.len());
            let port = (i, opposite(step));
            if at == out.order.len() {
                out.order.push(port);
            } else {
                out.order[at] = port;
            }
        };
        for side in [UP, RIGHT, DOWN, LEFT] {
            if end.side.is_some_and(|s| s != side) {
                continue;
            }
            match side {
                UP | DOWN => {
                    let y = if side == UP { r.y } else { r.bottom() };
                    (r.x + 1..r.right()).for_each(|x| add(x, y, side));
                }
                _ => {
                    let x = if side == LEFT { r.x } else { r.right() };
                    (r.y + 1..r.bottom()).for_each(|y| add(x, y, side));
                }
            }
        }
        out
    }

    fn get(&self, i: usize) -> Option<Dir4> {
        self.index.get(&i).map(|&k| self.order[k].1)
    }

    /// `nearest`: the port nearest to the middle of `r`.
    fn nearest(&self, board: &Board, r: &CellRect) -> Option<(usize, Dir4)> {
        let px = r.x + (r.width - 1).div_euclid(2);
        let py = r.y + (r.height - 1).div_euclid(2);
        self.order.iter().copied().min_by_key(|&(i, _)| {
            let c = board.cell(i);
            (c.x - px).abs() + (c.y - py).abs()
        })
    }
}

/// `offMiddle`: a little for each cell off the middle of a box's side.
fn off_middle(r: &CellRect, c: Cell) -> f64 {
    let off =
        |at: i64, from: i64, size: i64| (at as f64 - (from as f64 + (size - 1) as f64 / 2.0)).abs();
    OFF_MIDDLE
        * if c.x > r.x && c.x < r.right() {
            off(c.x, r.x, r.width)
        } else {
            off(c.y, r.y, r.height)
        }
}

struct Query<'a> {
    starts: &'a Ports,
    goals: &'a Ports,
    start_rect: &'a CellRect,
    goal_rect: &'a CellRect,
    /// The window: first and last column, first and last row.
    x: (i64, i64),
    y: (i64, i64),
    /// An edge leaves and reaches its boxes at a right angle.
    strict: bool,
}

/// `stepCost`: `None` for a cell the edge may not enter.
fn step_cost(board: &Board, q: &Query<'_>, d: Dir4, dir: Dir4, to: Cell) -> Option<f64> {
    let n = board.at(to.x, to.y);
    let vertical = d == UP || d == DOWN;
    let mut step = if d == dir { 1.0 } else { 1.0 + TURN };
    let free = match board.kind[n] {
        Kind::Free => true,
        Kind::Wall => return None,
        Kind::FrameH if !vertical => return None,
        Kind::FrameV if vertical => return None,
        _ => false,
    };
    if !free {
        step += FRAME;
    }
    let goal = q.goals.get(n).is_some();
    match board.used[n] {
        Use::None => {}
        Use::Taken => return None,
        used => {
            if !free || (used == Use::H) != vertical || goal {
                return None;
            }
            step += CROSS;
        }
    }
    if goal {
        step += off_middle(q.goal_rect, to);
    }
    Some(step)
}

enum Found {
    Cells(Vec<usize>),
    /// The window or the limit stopped it.
    Clipped,
    Exhausted,
}

const NONE: u32 = u32::MAX;

/// A state (a cell of the window and a direction): the cost to it, the state before and the
/// start it comes from, valid for one search.
#[derive(Clone, Copy, Default)]
struct State {
    cost: f64,
    from: u32,
    origin: u32,
    stamp: u32,
}

/// The searches of a drawing: their memory and the work left.
#[derive(Default)]
pub(super) struct Router {
    states: Vec<State>,
    generation: u32,
    work: usize,
}

impl Router {
    fn search(&mut self, board: &Board, q: &Query<'_>) -> Result<Found> {
        let ww = q.x.1 - q.x.0 + 1;
        let size = (ww * (q.y.1 - q.y.0 + 1)) as usize * 4;
        if self.states.len() < size {
            self.states.resize(size, State::default());
        }
        self.generation += 1;
        let stamp = self.generation;
        let states = &mut self.states;
        let local =
            |c: Cell, d: Dir4| (c.x - q.x.0 + (c.y - q.y.0) * ww) as usize * 4 + usize::from(d);
        let cell_of = |state: usize| {
            let l = (state >> 2) as i64;
            Cell::new(q.x.0 + l % ww, q.y.0 + l / ww)
        };
        let r = q.goal_rect;
        let to_goal = |c: Cell| {
            let dx = (r.x - 1 - c.x).max(c.x - r.x - r.width).max(0);
            let dy = (r.y - 1 - c.y).max(c.y - r.y - r.height).max(0);
            (dx + dy) as f64
        };
        let mut heap = Heap::new(HeapTies::None);
        for &(i, into) in &q.starts.order {
            let c = board.cell(i);
            let state = local(c, opposite(into));
            let cost = off_middle(q.start_rect, c);
            states[state] = State {
                cost,
                from: NONE,
                origin: i as u32,
                stamp,
            };
            heap.push(cost + to_goal(c), state);
        }
        let mut clipped = false;
        let mut expanded = 0;
        while let Some(state) = heap.pop() {
            let State { cost, origin, .. } = states[state];
            let c = cell_of(state);
            let i = board.at(c.x, c.y);
            let dir = (state & 3) as Dir4;
            let at_start = i == origin as usize;
            let into = q.goals.get(i).filter(|_| !at_start);
            if into.is_some_and(|into| !q.strict || into == dir) {
                let mut cells = Vec::new();
                let mut s = state as u32;
                while s != NONE {
                    let c = cell_of(s as usize);
                    cells.push(board.at(c.x, c.y));
                    s = states[s as usize].from;
                }
                cells.reverse();
                return Ok(Found::Cells(cells));
            }
            expanded += 1;
            if expanded > MAX_SEARCH {
                return Ok(Found::Clipped);
            }
            self.work += 1;
            let straight = (q.strict && at_start) || !board.empty(i);
            for d in 0..4 {
                if d == opposite(dir) || (straight && d != dir) {
                    continue;
                }
                let to = Cell::new(c.x + DX[usize::from(d)], c.y + DY[usize::from(d)]);
                if to.x < q.x.0 || to.y < q.y.0 || to.x > q.x.1 || to.y > q.y.1 {
                    clipped |= board.inside(to.x, to.y);
                    continue;
                }
                let Some(step) = step_cost(board, q, d, dir, to) else {
                    continue;
                };
                let next = local(to, d);
                let ng = cost + step;
                if states[next].stamp == stamp && states[next].cost <= ng {
                    continue;
                }
                states[next] = State {
                    cost: ng,
                    from: state as u32,
                    origin,
                    stamp,
                };
                heap.push(ng + to_goal(to), next);
            }
        }
        check_cell_work(self.work as f64, MAX_WORK)?;
        Ok(if clipped {
            Found::Clipped
        } else {
            Found::Exhausted
        })
    }

    /// `route`: the first way found among `tries`, or a line with one bend over whatever is
    /// there.
    pub(super) fn route(
        &mut self,
        board: &mut Board,
        edge: usize,
        tries: &[(EndSpec<'_>, EndSpec<'_>)],
    ) -> Result<Route> {
        for strict in [true, false] {
            for (start, end) in tries {
                let starts = Ports::of(board, start, false);
                let goals = Ports::of(board, end, false);
                if starts.order.is_empty() || goals.order.is_empty() {
                    continue;
                }
                let (a, b) = (&start.rect, &end.rect);
                for margin in WINDOWS {
                    let m = margin.min(board.width.max(board.height));
                    let span = |a0: i64, a1: i64, b0: i64, b1: i64, size: i64| {
                        ((a0.min(b0) - m).max(0), (a1.max(b1) + m).min(size - 1))
                    };
                    let q = Query {
                        starts: &starts,
                        goals: &goals,
                        start_rect: a,
                        goal_rect: b,
                        x: span(a.x, a.x + a.width, b.x, b.x + b.width, board.width),
                        y: span(a.y, a.y + a.height, b.y, b.y + b.height, board.height),
                        strict,
                    };
                    let cells = match self.search(board, &q)? {
                        Found::Exhausted => break,
                        Found::Clipped => continue,
                        Found::Cells(cells) => cells,
                    };
                    board.mark(&cells, edge);
                    let into = |ports: &Ports, i: Option<&usize>| {
                        i.and_then(|&i| ports.get(i)).unwrap_or(DOWN)
                    };
                    return Ok(Route {
                        start_into: into(&starts, cells.first()),
                        end_into: into(&goals, cells.last()),
                        cells: cells.iter().map(|&i| board.cell(i)).collect(),
                    });
                }
            }
        }
        let (start, end) = &tries[0];
        let near = |from: &EndSpec<'_>, to: &EndSpec<'_>| {
            Ports::of(board, from, false)
                .nearest(board, &to.rect)
                .or_else(|| Ports::of(board, from, true).nearest(board, &to.rect))
        };
        let (Some(s), Some(e)) = (near(start, end), near(end, start)) else {
            return Ok(Route {
                cells: Vec::new(),
                start_into: DOWN,
                end_into: DOWN,
            });
        };
        // `knee`.
        let (a, b) = (board.cell(s.0), board.cell(e.0));
        let mut cells = Vec::new();
        let mut c = a;
        while c.x != b.x {
            cells.push(board.at(c.x, c.y));
            c.x += (b.x - a.x).signum();
        }
        while c.y != b.y {
            cells.push(board.at(c.x, c.y));
            c.y += (b.y - a.y).signum();
        }
        cells.push(e.0);
        board.mark(&cells, edge);
        Ok(Route {
            cells: cells.iter().map(|&i| board.cell(i)).collect(),
            start_into: s.1,
            end_into: e.1,
        })
    }
}
