//! Edge ends on a node drawn at a fixed size in a box a layout grew (D785):
//! `packages/shared/src/layout/symbol-end.ts`.

use crate::v13::core::layout::types::{LayoutModel, LayoutModelNode, RoutePoint};
use crate::v13::shared::shapes::kit::toward_centre;

/// `endOnOutline`: `p` taken straight toward the centre `at` to the outline `polygons`.
pub(crate) fn end_on_outline<P: AsRef<[f64]>>(
    p: RoutePoint,
    at: (f64, f64),
    polygons: &[P],
) -> RoutePoint {
    let (lx, ly) = (p.x - at.0, p.y - at.1);
    let s = toward_centre(lx, ly, polygons);
    RoutePoint {
        x: p.x - s * lx,
        y: p.y - s * ly,
        h: p.h,
    }
}

/// `rectPolygon`: a `width` × `height` rectangle about the centre.
pub(crate) fn rect_polygon(width: f64, height: f64) -> Vec<Vec<f64>> {
    let (w, h) = (width / 2.0, height / 2.0);
    vec![vec![-w, -h, w, -h, w, h, -w, h]]
}

/// `endsOnSymbols`: each edge end on a node `symbol_of` gives an outline for taken to it.
/// `ends` gives each edge's source and target.
pub(crate) fn ends_on_symbols(
    model: &mut LayoutModel,
    ends: impl Fn(&str) -> Option<(String, String)>,
    symbol_of: impl Fn(&str, &LayoutModelNode) -> Option<Vec<Vec<f64>>>,
) {
    let outline = |model: &LayoutModel, id: &str| {
        let at = model.nodes.get(id)?;
        symbol_of(id, at).map(|p| ((at.x, at.y), p))
    };
    let ids: Vec<String> = model.edges.iter().map(|(id, _)| id.to_string()).collect();
    for id in ids {
        let Some((source, target)) = ends(&id) else {
            continue;
        };
        let from = outline(model, &source);
        let to = outline(model, &target);
        let Some(edge) = model.edges.get_mut(&id) else {
            continue;
        };
        if edge.points.is_empty() {
            continue;
        }
        if let Some((at, p)) = from {
            edge.points[0] = end_on_outline(edge.points[0], at, &p);
        }
        if let Some((at, p)) = to {
            let last = edge.points.len() - 1;
            edge.points[last] = end_on_outline(edge.points[last], at, &p);
        }
    }
}
