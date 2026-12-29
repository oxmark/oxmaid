//! The relations' routes in cells, `src/ascii/route.ts`: A* along the layout's own line, around
//! the boxes and off the other lines.

use std::collections::HashMap;

use super::super::route::hypot;
use super::grid::CellSet;
use crate::v13::core::ascii::{cell, opposite, Cell, Dir4, Heap, HeapTies, DX, DY};
use crate::v13::shared::ascii::cells_of;

/// `RouteRequest`.
pub(super) struct RouteRequest {
    pub start: Cell,
    /// The direction from the start into its box.
    pub start_into: Dir4,
    pub end: Cell,
    pub end_into: Dir4,
    /// The layout's line, in cells.
    pub guide: Vec<(f64, f64)>,
}

/// `RouteField`: what is in the way of a line. `level` and `upright` are the runs across and
/// down.
#[derive(Default)]
pub(super) struct RouteField {
    pub blocked: CellSet,
    /// The cells other lines end on.
    pub ends: CellSet,
    pub frame_level: CellSet,
    pub frame_upright: CellSet,
    pub level: CellSet,
    pub upright: CellSet,
}

/// The cells a line may use, `x1` and `y1` excluded.
pub(super) struct Bounds {
    pub x0: i64,
    pub y0: i64,
    pub x1: i64,
    pub y1: i64,
}

impl Bounds {
    pub(super) const EMPTY: Bounds = Bounds {
        x0: i64::MAX / 2,
        y0: i64::MAX / 2,
        x1: i64::MIN / 2,
        y1: i64::MIN / 2,
    };

    pub(super) fn grow(&mut self, x: i64, y: i64) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x + 1);
        self.y1 = self.y1.max(y + 1);
    }

    fn holds(&self, x: i64, y: i64) -> bool {
        x >= self.x0 && y >= self.y0 && x < self.x1 && y < self.y1
    }
}

/// `RouteBudget`.
pub(super) struct RouteBudget(i64);

impl RouteBudget {
    pub(super) fn new(left: i64) -> RouteBudget {
        RouteBudget(left)
    }

    pub(super) fn charge(&mut self, n: i64) {
        self.0 -= n;
    }

    pub(super) fn done(&self) -> bool {
        self.0 <= 0
    }
}

/// `ROUTE_CAP`: the states one search visits.
const ROUTE_CAP: i64 = 50_000;
/// `HASTE`: how much the search prefers cells near the end.
const HASTE: i64 = 3;

/// `COST`.
const STEP: f64 = 1.0;
const TURN: f64 = 4.0;
/// Along a frame's border.
const ALONG: f64 = 40.0;
/// Over another line.
const PARALLEL: f64 = 30.0;
const CROSS: f64 = 2.0;
/// Per cell off the guide, up to the cap.
const GUIDE: f64 = 0.5;
const GUIDE_CAP: f64 = 8.0;

fn is_level(d: Dir4) -> bool {
    DX[usize::from(d)] != 0
}

/// `guideDistance`.
fn guide_distance(x: f64, y: f64, guide: &[(f64, f64)]) -> f64 {
    if let [p] = guide {
        return hypot(x - p.0, y - p.1);
    }
    let mut best = f64::INFINITY;
    for pair in guide.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (vx, vy) = (b.0 - a.0, b.1 - a.1);
        let len = vx * vx + vy * vy;
        let t = if len == 0.0 {
            0.0
        } else {
            (((x - a.0) * vx + (y - a.1) * vy) / len).clamp(0.0, 1.0)
        };
        best = best.min(hypot(x - (a.0 + t * vx), y - (a.1 + t * vy)));
    }
    best
}

/// `stepCost`.
fn step_cost(field: &RouteField, guide: &[(f64, f64)], x: i64, y: i64, d: Dir4) -> f64 {
    let (frame, frame_across, line, line_across) = if is_level(d) {
        (
            &field.frame_level,
            &field.frame_upright,
            &field.level,
            &field.upright,
        )
    } else {
        (
            &field.frame_upright,
            &field.frame_level,
            &field.upright,
            &field.level,
        )
    };
    let mut step = STEP;
    if frame.has(x, y) {
        step += ALONG;
    } else if frame_across.has(x, y) {
        step += CROSS;
    }
    if line.has(x, y) {
        step += PARALLEL;
    } else if line_across.has(x, y) {
        step += CROSS;
    }
    step + GUIDE * GUIDE_CAP.min(guide_distance(x as f64, y as f64, guide))
}

struct State {
    cost: f64,
    from: Option<usize>,
    closed: bool,
}

/// `search`: `None` when no way was found, or not within the budget.
fn search(
    req: &RouteRequest,
    guide: &[(f64, f64)],
    field: &RouteField,
    bounds: &Bounds,
    budget: &mut RouteBudget,
) -> Option<Vec<Cell>> {
    let (start, end) = (req.start, req.end);
    let width = bounds.x1 - bounds.x0;
    let key = |x: i64, y: i64, d: Dir4| {
        ((y - bounds.y0) * width + (x - bounds.x0)) as usize * 4 + usize::from(d)
    };
    let cell_of = |key: usize| {
        let i = (key / 4) as i64;
        Cell::new(bounds.x0 + i % width, bounds.y0 + i / width)
    };
    if !bounds.holds(start.x, start.y) || !bounds.holds(end.x, end.y) {
        return None;
    }
    let remaining = |x: i64, y: i64| (HASTE * ((x - end.x).abs() + (y - end.y).abs())) as f64;
    let mut states: HashMap<usize, State> = HashMap::new();
    let mut open = Heap::new(HeapTies::Item);
    let first = key(start.x, start.y, opposite(req.start_into));
    states.insert(
        first,
        State {
            cost: 0.0,
            from: None,
            closed: false,
        },
    );
    open.push(remaining(start.x, start.y), first);
    let cap = ROUTE_CAP.min(budget.0);
    let mut spent = 0;
    let mut goal = None;
    while spent < cap {
        let Some(k) = open.pop() else {
            break;
        };
        let Some(state) = states.get_mut(&k).filter(|s| !s.closed) else {
            continue;
        };
        state.closed = true;
        let base = state.cost;
        spent += 1;
        let c = cell_of(k);
        if c == end {
            goal = Some(k);
            break;
        }
        let d = (k % 4) as Dir4;
        for nd in 0..4 {
            if nd == opposite(d) {
                continue;
            }
            let (x, y) = (c.x + DX[usize::from(nd)], c.y + DY[usize::from(nd)]);
            if !bounds.holds(x, y) {
                continue;
            }
            let barred = if x == end.x && y == end.y {
                nd != req.end_into
            } else {
                field.blocked.has(x, y) || field.ends.has(x, y)
            };
            if barred {
                continue;
            }
            let step = step_cost(field, guide, x, y, nd) + if nd == d { 0.0 } else { TURN };
            let total = base + step;
            let next = key(x, y, nd);
            match states.get_mut(&next) {
                Some(s) if total >= s.cost => continue,
                Some(s) => {
                    s.cost = total;
                    s.from = Some(k);
                }
                None => {
                    let state = State {
                        cost: total,
                        from: Some(k),
                        closed: false,
                    };
                    states.insert(next, state);
                }
            }
            open.push(total + remaining(x, y), next);
        }
    }
    budget.charge(spent);
    let back = std::iter::successors(Some(goal?), |k| states[k].from);
    let mut out: Vec<Cell> = back.map(cell_of).collect();
    out.reverse();
    Some(out)
}

/// `steppedCorners`: the guide's line in runs across and down.
fn stepped_corners(req: &RouteRequest) -> Vec<Cell> {
    let inner = req.guide.get(1..req.guide.len().max(2) - 1);
    let inner = inner.unwrap_or_default().iter();
    let mut points = vec![req.start];
    points.extend(inner.map(|p| Cell::new(cell(p.0), cell(p.1))));
    points.push(req.end);
    let start_level = is_level(req.start_into);
    let end_level = is_level(req.end_into);
    let middle = |a: i64, b: i64| cell((a + b) as f64 / 2.0);
    let mut corners = vec![points[0]];
    for (i, pair) in points.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        if a.x != b.x && a.y != b.y {
            if points.len() == 2 && start_level == end_level {
                if start_level {
                    let m = middle(a.x, b.x);
                    corners.extend([Cell::new(m, a.y), Cell::new(m, b.y)]);
                } else {
                    let m = middle(a.y, b.y);
                    corners.extend([Cell::new(a.x, m), Cell::new(b.x, m)]);
                }
            } else {
                // The first run leaves the start's box straight, the others enter the end's.
                let across = if i == 0 { start_level } else { !end_level };
                corners.push(if across {
                    Cell::new(b.x, a.y)
                } else {
                    Cell::new(a.x, b.y)
                });
            }
        }
        corners.push(b);
    }
    corners
}

/// `routeLine`.
pub(super) fn route_line(
    req: &RouteRequest,
    field: &RouteField,
    bounds: &Bounds,
    budget: &mut RouteBudget,
) -> Vec<Cell> {
    if req.start == req.end {
        return vec![req.start];
    }
    let corners = stepped_corners(req);
    let guide: Vec<(f64, f64)> = corners.iter().map(|c| (c.x as f64, c.y as f64)).collect();
    search(req, &guide, field, bounds, budget).unwrap_or_else(|| cells_of(&corners))
}
