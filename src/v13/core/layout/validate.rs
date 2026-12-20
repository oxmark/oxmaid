//! Ports the part of `packages/core/src/layout/validate.ts` (Mermaid
//! 13.0.0) that rendering reads: `countTitleCrossings`, which
//! `layout_titles` uses to place `auto` titles.

use super::layered::layered::{jmax, jmin};
use super::types::{LayoutGraph, LayoutModel, Point};
use std::collections::HashMap;

/// How far apart a point may lie off a box and still count as clear.
const SLACK: f64 = 0.5;
const TITLE_CELL: f64 = 128.0;
const MAX_TITLE_CELLS: f64 = 64.0;

#[derive(Clone, Copy)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let d1 = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let d2 = (b.x - a.x) * (d.y - a.y) - (b.y - a.y) * (d.x - a.x);
    let d3 = (d.x - c.x) * (a.y - c.y) - (d.y - c.y) * (a.x - c.x);
    let d4 = (d.x - c.x) * (b.y - c.y) - (d.y - c.y) * (b.x - c.x);
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

/// Whether the segment a-b runs into the open box `r`.
fn enters(r: &Rect, a: Point, b: Point) -> bool {
    let inside = |p: Point| p.x > r.x0 && p.x < r.x1 && p.y > r.y0 && p.y < r.y1;
    let c = [
        Point { x: r.x0, y: r.y0 },
        Point { x: r.x1, y: r.y0 },
        Point { x: r.x1, y: r.y1 },
        Point { x: r.x0, y: r.y1 },
    ];
    inside(a) || inside(b) || (0..4).any(|i| cross(a, b, c[i], c[(i + 1) % 4]))
}

fn cell(v: f64) -> f64 {
    (v / TITLE_CELL).floor()
}

/// `Number.isSafeInteger` for the four bounds, and at most `max` cells.
fn safe_bounds(b: [f64; 4], max: f64) -> bool {
    b.iter()
        .all(|v| v.is_finite() && v.fract() == 0.0 && v.abs() <= 9007199254740991.0)
        && (b[1] - b[0] + 1.0) * (b[3] - b[2] + 1.0) <= max
}

fn cell_key(x: f64, y: f64) -> i64 {
    // `y * 1e7 + x` in JS: exact for the safe bounds the index keeps.
    (y * 1e7 + x) as i64
}

/// Per-group title crossing counts in `graph.groups` order: how many routes
/// run through each title.
pub(crate) fn count_title_crossings(graph: &LayoutGraph, model: &LayoutModel) -> Vec<u32> {
    let mut counts = vec![0u32; graph.groups.len()];
    if model.edges.is_empty() {
        return counts;
    }
    let mut boxes: Vec<(usize, Rect)> = Vec::new();
    let mut grid: HashMap<i64, Vec<usize>> = HashMap::new();
    let mut large: Vec<usize> = Vec::new();
    for (i, g) in graph.groups.iter().enumerate() {
        let (Some(t), Some(placed)) = (g.title, model.groups.get(&g.id)) else {
            continue;
        };
        let r = Rect {
            x0: placed.title.x - t.width / 2.0 + SLACK,
            y0: placed.title.y - t.height / 2.0 + SLACK,
            x1: placed.title.x + t.width / 2.0 - SLACK,
            y1: placed.title.y + t.height / 2.0 - SLACK,
        };
        let finite = [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite());
        if !(finite && r.x0 < r.x1 && r.y0 < r.y1) {
            continue;
        }
        let bi = boxes.len();
        boxes.push((i, r));
        let bounds = [cell(r.x0), cell(r.x1), cell(r.y0), cell(r.y1)];
        if !safe_bounds(bounds, MAX_TITLE_CELLS) {
            large.push(bi);
            continue;
        }
        let mut y = bounds[2];
        while y <= bounds[3] {
            let mut x = bounds[0];
            while x <= bounds[1] {
                grid.entry(cell_key(x, y)).or_default().push(bi);
                x += 1.0;
            }
            y += 1.0;
        }
    }
    if boxes.is_empty() {
        return counts;
    }
    let mut mark = vec![0u32; boxes.len()];
    let bad = |p: Point| !p.x.is_finite() || !p.y.is_finite();
    for (k, e) in model.edges.values().enumerate() {
        let edge_num = k as u32 + 1;
        for i in 1..e.points.len() {
            let a = Point {
                x: e.points[i - 1].x,
                y: e.points[i - 1].y,
            };
            let b = Point {
                x: e.points[i].x,
                y: e.points[i].y,
            };
            if bad(a) || bad(b) {
                continue;
            }
            let test = |bi: usize, mark: &mut [u32], counts: &mut [u32]| {
                if mark[bi] == edge_num {
                    return;
                }
                let (gi, r) = boxes[bi];
                if enters(&r, a, b) {
                    mark[bi] = edge_num;
                    counts[gi] += 1;
                }
            };
            let bounds = [
                cell(jmin(a.x, b.x)),
                cell(jmax(a.x, b.x)),
                cell(jmin(a.y, b.y)),
                cell(jmax(a.y, b.y)),
            ];
            if !safe_bounds(bounds, boxes.len() as f64 - 1.0) {
                for bi in 0..boxes.len() {
                    test(bi, &mut mark, &mut counts);
                }
                continue;
            }
            for &bi in &large {
                test(bi, &mut mark, &mut counts);
            }
            let mut y = bounds[2];
            while y <= bounds[3] {
                let mut x = bounds[0];
                while x <= bounds[1] {
                    if let Some(list) = grid.get(&cell_key(x, y)) {
                        for &bi in list {
                            test(bi, &mut mark, &mut counts);
                        }
                    }
                    x += 1.0;
                }
                y += 1.0;
            }
        }
    }
    counts
}
