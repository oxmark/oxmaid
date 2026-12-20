//! Ports `packages/core/src/layout/layered/titles.ts` (Mermaid 13.0.0): a
//! pass over the pixel model, after the routes are final (D850, D917). A
//! group title a route runs through moves along its band to the nearest
//! place `endLabelAcross` clear of every route, inside the group's side
//! padding; with no such place, to the uncrossed place with the most
//! clearance.

use super::super::types::{LayoutGraph, LayoutModel, Point};
use super::layered::{jmax, jmin, js_order, or};

/// The slack `titleCrossings` allows.
const SLACK: f64 = 0.5;

/// A run of at most 33 route points, with their top and bottom.
struct Piece {
    points: Vec<Point>,
    top: f64,
    bottom: f64,
}

fn pieces(model: &LayoutModel) -> Vec<Piece> {
    let mut cut = Vec::new();
    for e in model.edges.values() {
        let points = &e.points;
        let mut s = 1;
        while s < points.len() {
            let end = (s + 32).min(points.len());
            let p: Vec<Point> = points[s - 1..end]
                .iter()
                .map(|q| Point { x: q.x, y: q.y })
                .collect();
            let mut t = f64::INFINITY;
            let mut b = -t;
            for q in &p {
                t = jmin(t, q.y);
                b = jmax(b, q.y);
            }
            cut.push(Piece {
                points: p,
                top: t,
                bottom: b,
            });
            s += 32;
        }
    }
    cut
}

/// The open spans of title centres that would put a title, `reach` wide
/// either side of its centre, over a route segment in the band `half` above
/// and below `y`, in route order.
fn spans(cut: &[Piece], y: f64, half: f64, reach: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let band = |lo: f64, hi: f64| lo < y + half - SLACK && hi > y - half + SLACK;
    for piece in cut {
        if !band(piece.top, piece.bottom) {
            continue;
        }
        let p = &piece.points;
        for i in 1..p.len() {
            let (a, b) = (p[i - 1], p[i]);
            if band(jmin(a.y, b.y), jmax(a.y, b.y)) {
                out.push((jmin(a.x, b.x) - reach, jmax(a.x, b.x) + reach));
            }
        }
    }
    out
}

/// D917: the uncrossed centre with the most clearance inside `lo..hi`.
fn best_clearance_x(taken: &mut [(f64, f64)], gap: f64, lo: f64, hi: f64, x: f64) -> f64 {
    taken.sort_by(|a, b| js_order(a.0 - b.0));
    let mut best_x = x;
    let mut best_clr = f64::NEG_INFINITY;
    let mut pick = |c: f64, clr: f64, best_x: &mut f64| {
        if clr >= -SLACK
            && or(
                or(best_clr - clr, (c - x).abs() - (*best_x - x).abs()),
                c - *best_x,
            ) < 0.0
        {
            best_clr = clr;
            *best_x = c;
        }
    };
    let bound_clr = |c: f64| -> f64 {
        let mut min = f64::INFINITY;
        for &(a, b) in taken.iter() {
            min = jmin(min, jmax(a + gap - c, c - b + gap));
        }
        min
    };
    let (clr_lo, clr_hi) = (bound_clr(lo), bound_clr(hi));
    pick(lo, clr_lo, &mut best_x);
    pick(hi, clr_hi, &mut best_x);
    let mut reach = taken[0].1 - gap;
    for &(a, b) in taken.iter().skip(1) {
        let start = a + gap;
        let mid = (reach + start) / 2.0;
        if mid > lo && mid < hi {
            pick(mid, (start - reach) / 2.0, &mut best_x);
        }
        reach = jmax(reach, b - gap);
    }
    best_x
}

/// Moves the titles that a route runs through (`clearTitles`).
pub(crate) fn clear_titles(graph: &LayoutGraph, model: &mut LayoutModel) {
    let gap = graph.metrics.unwrap_or_default().end_label_across;
    let mut cut: Option<Vec<Piece>> = None;
    for g in &graph.groups {
        let Some(size) = g.title else { continue };
        if size.width <= 2.0 * SLACK || size.height <= 2.0 * SLACK {
            continue;
        }
        let Some(boxm) = model.groups.get(&g.id).copied() else {
            continue;
        };
        let Point { x, y } = boxm.title;
        let half = size.width / 2.0;
        let cut = cut.get_or_insert_with(|| pieces(model));
        let mut taken = spans(cut, y, size.height / 2.0, gap + half);
        let hit = |taken: &[(f64, f64)], c: f64, d: f64| {
            taken.iter().any(|&(lo, hi)| c > lo + d && c < hi - d)
        };
        if !hit(&taken, x, gap + SLACK) {
            continue;
        }
        let room = boxm.width / 2.0 - jmax(g.padding.left, g.padding.right) - half;
        if room < 0.0 {
            continue;
        }
        // The nearest end of a span that no span covers, left side on a tie.
        let mut fits: Vec<f64> = taken
            .iter()
            .flat_map(|&(a, b)| [a, b])
            .filter(|&c| (c - boxm.x).abs() <= room && !hit(&taken, c, 0.0))
            .collect();
        let new_x = if !fits.is_empty() {
            fits.sort_by(|&a, &b| js_order(or((a - x).abs() - (b - x).abs(), a - b)));
            fits[0]
        } else {
            best_clearance_x(&mut taken, gap, boxm.x - room, boxm.x + room, x)
        };
        if let Some(b) = model.groups.get_mut(&g.id) {
            b.title.x = new_x;
        }
    }
}
