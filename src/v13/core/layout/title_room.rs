//! Ports `packages/core/src/layout/title-room.ts` (Mermaid 13.0.0): the
//! title's room for a group whose title is at the bottom (D899), and the
//! room above a title at the top (D936).

use super::types::{LayoutGraph, Sides4};

/// The graph as the engines take it: a group whose title is at the bottom
/// has its top and bottom padding swapped, and `title_room` is folded into
/// a top title's height and dropped.
pub(crate) fn with_title_room(graph: &LayoutGraph) -> LayoutGraph {
    let mut out = graph.clone();
    for g in out.groups.iter_mut() {
        let title_room = g.title_room.take();
        if g.title_position.is_some_and(|p| p.low()) {
            let p = g.padding;
            g.padding = Sides4 {
                top: p.bottom,
                bottom: p.top,
                ..p
            };
        } else if let (Some(room), Some(t)) = (title_room, g.title.as_mut()) {
            t.height += room;
        }
    }
    out
}
