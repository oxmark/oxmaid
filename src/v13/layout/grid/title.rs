//! Ports `packages/layout-grid/src/title.ts` (Mermaid 13.0.0): group title placement
//! (`LayoutGroup.titlePosition`) for the grid engine.

use crate::v13::core::layout::types::{LayoutGroup, Point};

/// `isBottomTitle`: the group's title sits in its bottom padding.
pub(crate) fn is_bottom_title(group: &LayoutGroup) -> bool {
    group.title_position.is_some_and(|p| p.low())
}

/// `groupTitleCentre`: the centre of a group's title within `[0, 0, width, height]`, `drop`
/// from its band edge and `inset` from a side.
pub(crate) fn group_title_centre(
    group: &LayoutGroup,
    width: f64,
    height: f64,
    drop: f64,
    inset: f64,
) -> Point {
    let side = f64::from(group.title_position.map_or(0, |p| p.align()));
    let reach = width / 2.0 - inset - group.title.map_or(0.0, |t| t.width) / 2.0;
    Point {
        x: width / 2.0 + side * reach,
        y: if is_bottom_title(group) {
            height - drop
        } else {
            drop
        },
    }
}
