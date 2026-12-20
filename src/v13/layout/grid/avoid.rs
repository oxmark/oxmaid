//! Ports `packages/layout-grid/src/avoid.ts` (Mermaid 13.0.0): routes around other edges'
//! labels. Each pass paints every label onto the lattice, routes the edges that run through a
//! label of another edge again, and places the labels again; after `PASSES` passes what still
//! runs through a label stays, and the engine warns once (`GRID_ROUTE_THROUGH_LABEL`).

use super::edges::Rect;
use super::lattice::{arc_of, is_level, paint_label};
use super::router::{reinstate, route_plan, withdraw, Routing};
use super::scene::rect_at;
use crate::v13::core::layout::types::{LayoutError, LayoutWarning};

/// How often routes are moved off labels and the labels placed again.
const PASSES: usize = 2;
/// Room kept around a label.
const ROOM: f64 = 4.0;

/// `paintLabels`: paints every placed label onto the lattice, as 1 + its edge's index.
fn paint_labels(r: &mut Routing<'_>) {
    let Some(l) = r.l.as_mut() else { return };
    l.label_h.fill(0);
    l.label_v.fill(0);
    for (index, e) in r.graph.edges.iter().enumerate() {
        let Some(placed) = &r.edges[index] else {
            continue;
        };
        for (at, size) in [
            (placed.label, e.label),
            (placed.start_label, e.start_label),
            (placed.end_label, e.end_label),
        ] {
            let (Some(at), Some(size)) = (at, size) else {
                continue;
            };
            let b = rect_at(at, size);
            let room = Rect {
                x0: b.x0 - ROOM,
                y0: b.y0 - ROOM,
                x1: b.x1 + ROOM,
                y1: b.y1 + ROOM,
            };
            paint_label(l, &room, index as i32 + 1);
        }
    }
}

/// `crossesLabel`: whether the route of plan `k` runs through a label of another edge.
fn crosses_label(r: &Routing<'_>, k: usize) -> bool {
    let (Some(l), Some(path)) = (&r.l, &r.plans[k].path) else {
        return false;
    };
    let own = r.plans[k].index as i32 + 1;
    path.windows(2).any(|w| {
        let (a, b) = (w[0] as usize, w[1] as usize);
        let arc = arc_of(l, a, b);
        let label = if is_level(l, a, b) {
            l.label_h[arc]
        } else {
            l.label_v[arc]
        };
        label != 0 && label != own
    })
}

/// `avoidLabels`: moves the routes off the labels of other edges, as far as `PASSES` passes do
/// it; `place` places every label again on the routes as they then are.
pub(crate) fn avoid_labels(
    r: &mut Routing<'_>,
    place: &dyn Fn(&mut Routing<'_>),
    warn: &mut Vec<LayoutWarning>,
) -> Result<(), LayoutError> {
    if r.l.is_none() {
        return Ok(());
    }
    let mut pass = 0;
    loop {
        paint_labels(r);
        let moved: Vec<usize> = r
            .order
            .iter()
            .copied()
            .filter(|&k| crosses_label(r, k))
            .collect();
        if moved.is_empty() {
            return Ok(());
        }
        if pass == PASSES {
            let more = moved.len() - 1;
            warn.push(LayoutWarning {
                code: "GRID_ROUTE_THROUGH_LABEL",
                message: format!(
                    "The grid layout found no way around a label: edge \"{}\"{} runs through the label of another edge.",
                    r.graph.edges[r.plans[moved[0]].index].id,
                    if more > 0 {
                        format!(" and {more} more")
                    } else {
                        String::new()
                    }
                ),
            });
            return Ok(());
        }
        for k in moved {
            let old = withdraw(r, k);
            if !route_plan(r, k)? {
                reinstate(r, k, old);
            }
        }
        place(r);
        pass += 1;
    }
}
