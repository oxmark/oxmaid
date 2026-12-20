//! Ports `packages/layout-elk/src/heads.ts` (Mermaid 13.0.0): where an edge label goes for the
//! arrowheads its edge has (D682).

use crate::fdlibm::hypot;
use crate::v13::core::layout::types::{Heads, Point};

/// `offHead`: label centre `c` moved `by` along the leg of `points` it sits on, toward the end
/// without an arrowhead. With heads at both ends or none it stays.
pub(crate) fn off_head(points: &[Point], c: Point, by: f64, heads: Option<Heads>) -> Point {
    // `heads?.target ?? true`, `heads?.source ?? false`.
    let (source, target) = heads.map_or((false, true), |h| (h.source, h.target));
    if target == source {
        return c;
    }
    let mut nearest = f64::INFINITY;
    let mut along = Point { x: 0.0, y: 0.0 };
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = hypot(b.x - a.x, b.y - a.y);
        if len == 0.0 {
            continue;
        }
        let t = js_min(
            1.0,
            js_max(
                0.0,
                ((c.x - a.x) * (b.x - a.x) + (c.y - a.y) * (b.y - a.y)) / (len * len),
            ),
        );
        let off = hypot(a.x + t * (b.x - a.x) - c.x, a.y + t * (b.y - a.y) - c.y);
        if off < nearest {
            nearest = off;
            along = Point {
                x: (b.x - a.x) / len,
                y: (b.y - a.y) / len,
            };
        }
    }
    let s = if target { -by } else { by };
    Point {
        x: c.x + s * along.x,
        y: c.y + s * along.y,
    }
}

use crate::v13::core::svg::escape::{js_max, js_min};
