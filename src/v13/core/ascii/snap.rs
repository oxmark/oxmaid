//! Layout routes as cells: `packages/core/src/ascii/snap.ts`.

use crate::v13::core::layout::types::RoutePoint;
use crate::v13::core::svg::escape::js_round;

/// A cell, by column and row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub(crate) struct Cell {
    pub x: i64,
    pub y: i64,
}

impl Cell {
    pub(crate) fn new(x: i64, y: i64) -> Cell {
        Cell { x, y }
    }
}

/// `Math.round(v)` as a cell index, within bounds that later sums stay in.
pub(crate) fn cell(v: f64) -> i64 {
    js_round(v).clamp(-1e9, 1e9) as i64
}

/// Float noise below this is not a position.
const QUANTUM: f64 = 1e4;

fn quantised(v: f64) -> i64 {
    cell(js_round(v * QUANTUM) / QUANTUM)
}

/// `snapRoute`: a layout route as a cell polyline whose consecutive points share a row or a
/// column.
pub(crate) fn snap_route(points: &[RoutePoint]) -> Vec<Cell> {
    fn push(out: &mut Vec<Cell>, p: Cell) {
        while let [.., before, last] = out[..] {
            if (before.x == last.x) != (last.x == p.x) || (before.y == last.y) != (last.y == p.y) {
                break;
            }
            out.pop();
        }
        if out.last() != Some(&p) {
            out.push(p);
        }
    }
    let mut out: Vec<Cell> = Vec::new();
    for p in points {
        let next = Cell::new(quantised(p.x), quantised(p.y));
        if let Some(&last) = out.last() {
            if last.x != next.x && last.y != next.y {
                let knee = if p.h {
                    Cell::new(last.x, next.y)
                } else {
                    Cell::new(next.x, last.y)
                };
                push(&mut out, knee);
            }
        }
        push(&mut out, next);
    }
    out
}
