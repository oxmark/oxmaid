//! Ports `packages/core/src/layout/title.ts` (Mermaid 13.0.0): where a
//! group's title goes, for the engines that honour `title_position`.

use super::types::{LayoutGroup, Point};

/// Whether the group's title sits in its bottom padding.
pub(crate) fn title_low(g: &LayoutGroup) -> bool {
    g.title_position.is_some_and(|p| p.low())
}

/// -1 at the left, 1 at the right, 0 centred or as the engine does.
pub(crate) fn title_align(g: &LayoutGroup) -> i32 {
    g.title_position.map_or(0, |p| p.align())
}

/// The centre of a group's title in the frame `x0…x1`, `y0…y1`.
pub(crate) fn title_point(g: &LayoutGroup, frame: [f64; 4], drop: f64, inset: f64) -> Point {
    let [x0, y0, x1, y1] = frame;
    let side = title_align(g) as f64;
    let reach = (x1 - x0) / 2.0 - inset - g.title.map_or(0.0, |t| t.width) / 2.0;
    Point {
        x: (x0 + x1) / 2.0 + side * reach,
        y: if title_low(g) { y1 - drop } else { y0 + drop },
    }
}
