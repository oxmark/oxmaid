//! Ports `packages/layout-grid/src/edges.ts` (Mermaid 13.0.0): the direct route at right angles
//! between two boxes, around nothing, which an edge gets when the routing budget is spent; and
//! `toRoute`.

use crate::v13::core::layout::types::{RoutePoint, Side};

/// `Rect`: a box by its sides.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// `Route`: flat `[x, y, …]` and the sides it leaves and reaches.
pub(crate) struct Route {
    pub points: Vec<f64>,
    pub ports: (Side, Side),
}

fn mid(a: f64, b: f64) -> f64 {
    (a + b) / 2.0
}

/// `turning`: boxes apart on both axes; out, across the middle of the wider gap, and in.
fn turning(s: &Rect, t: &Rect) -> Route {
    let right = t.x0 >= s.x1;
    let down = t.y0 >= s.y1;
    let gap_x = if right { t.x0 - s.x1 } else { s.x0 - t.x1 };
    let gap_y = if down { t.y0 - s.y1 } else { s.y0 - t.y1 };
    let sx = mid(s.x0, s.x1);
    let sy = mid(s.y0, s.y1);
    let tx = mid(t.x0, t.x1);
    let ty = mid(t.y0, t.y1);
    if gap_y >= gap_x {
        let (from, to) = if down { (s.y1, t.y0) } else { (s.y0, t.y1) };
        let y = mid(from, to);
        return Route {
            points: vec![sx, from, sx, y, tx, y, tx, to],
            ports: if down {
                (Side::Bottom, Side::Top)
            } else {
                (Side::Top, Side::Bottom)
            },
        };
    }
    let (from, to) = if right { (s.x1, t.x0) } else { (s.x0, t.x1) };
    let x = mid(from, to);
    Route {
        points: vec![from, sy, x, sy, x, ty, to, ty],
        ports: if right {
            (Side::Right, Side::Left)
        } else {
            (Side::Left, Side::Right)
        },
    }
}

/// `route`: a route at right angles from box `s` to another box `t`.
pub(crate) fn route(s: &Rect, t: &Rect) -> Route {
    use crate::v13::core::svg::escape::{js_max, js_min};
    let x0 = js_max(s.x0, t.x0);
    let x1 = js_min(s.x1, t.x1);
    let y0 = js_max(s.y0, t.y0);
    let y1 = js_min(s.y1, t.y1);
    let across_x = x0 <= x1;
    let across_y = y0 <= y1;
    if across_x && across_y {
        // One box holds the other (a group and its member): down to the bottom of the outer box.
        let x = mid(x0, x1);
        return Route {
            points: vec![x, s.y1, x, t.y1],
            ports: (Side::Bottom, Side::Bottom),
        };
    }
    if across_x {
        let x = mid(x0, x1);
        return if t.y0 >= s.y1 {
            Route {
                points: vec![x, s.y1, x, t.y0],
                ports: (Side::Bottom, Side::Top),
            }
        } else {
            Route {
                points: vec![x, s.y0, x, t.y1],
                ports: (Side::Top, Side::Bottom),
            }
        };
    }
    if across_y {
        let y = mid(y0, y1);
        return if t.x0 >= s.x1 {
            Route {
                points: vec![s.x1, y, t.x0, y],
                ports: (Side::Right, Side::Left),
            }
        } else {
            Route {
                points: vec![s.x0, y, t.x1, y],
                ports: (Side::Left, Side::Right),
            }
        };
    }
    turning(s, t)
}

/// `toRoute`: flat `[x, y, …]` as route points, each with the axis the route runs into it
/// along; the first takes the axis of the run that leaves it.
pub(crate) fn to_route(p: &[f64]) -> Vec<RoutePoint> {
    let mut out = Vec::with_capacity(p.len() / 2);
    let at = |i: usize| p.get(i).copied().unwrap_or(f64::NAN);
    let mut i = 0;
    while i + 1 < p.len() {
        let j = if i == 0 { 2 } else { i };
        // `Math.abs(undefined - …) < 0.01` is false: a lone point runs in level.
        let v = (at(j - 2) - at(j)).abs() < 0.01;
        out.push(RoutePoint {
            x: p[i],
            y: p[i + 1],
            h: !v,
        });
        i += 2;
    }
    out
}
