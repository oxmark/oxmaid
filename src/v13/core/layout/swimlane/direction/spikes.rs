//! `direction/spikeRemoval.ts`: drops the points where a route doubles back on itself.

use super::super::{hypot, jmin, Edge, Pt};
use super::geometry::{dedupe, simplify, EPS};

fn is_spike(a: Pt, b: Pt, c: Pt) -> bool {
    let (dx1, dy1) = (b.x - a.x, b.y - a.y);
    let (dx2, dy2) = (c.x - b.x, c.y - b.y);
    if dx1 * dx2 + dy1 * dy2 >= 0.0 {
        return false;
    }
    let shorter = jmin(hypot(dx1, dy1), hypot(dx2, dy2));
    shorter > 0.0 && (dx1 * dy2 - dy1 * dx2).abs() < EPS * shorter
}

fn spike_at(points: &[Pt]) -> Option<usize> {
    (1..points.len().saturating_sub(1)).find(|&i| is_spike(points[i - 1], points[i], points[i + 1]))
}

/// `cutSpikes`: `None` when the route has no spike.
fn cut_spikes(given: &[Pt]) -> Option<Vec<Pt>> {
    let mut at = spike_at(given)?;
    let mut points = given.to_vec();
    loop {
        points.remove(at);
        points = dedupe(&points, EPS);
        match spike_at(&points) {
            Some(next) => at = next,
            None => return Some(simplify(points)),
        }
    }
}

/// `withoutSpikes`.
pub(crate) fn without_spikes(route: &[Pt]) -> Vec<Pt> {
    let given = dedupe(route, EPS);
    cut_spikes(&given).unwrap_or(given)
}

/// `collapseRouteSpikes`.
pub(crate) fn collapse_route_spikes(edges: &mut [Edge]) -> bool {
    let mut changed = false;
    for e in edges.iter_mut() {
        let Some(points) = &e.points else { continue };
        if e.is_layout_only || points.len() < 3 {
            continue;
        }
        let given = dedupe(points, EPS);
        if let Some(collapsed) = cut_spikes(&given) {
            if collapsed.len() >= 2 {
                e.points = Some(collapsed);
                changed = true;
            }
        }
    }
    changed
}
