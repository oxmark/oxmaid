//! Ports `packages/core/src/layout/rect.ts` (Mermaid 13.0.0): rectangle
//! helpers the custom layouts share.

/// A rectangle by its top-left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RectLike {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `r` grown by `by` on every side.
pub(crate) fn grow_rect(r: RectLike, by: f64) -> RectLike {
    RectLike {
        x: r.x - by,
        y: r.y - by,
        width: r.width + 2.0 * by,
        height: r.height + 2.0 * by,
    }
}
