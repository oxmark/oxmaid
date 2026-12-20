//! Ports `packages/core/src/layout/box-exit.ts` (Mermaid 13.0.0).

use super::layered::layered::jmin;

/// How far along the ray `(dx, dy)` from the centre of an axis-aligned box
/// of half sizes `hw` and `hh` it leaves the box, in multiples of
/// `(dx, dy)`; `Infinity` for a ray of no direction.
pub(crate) fn box_exit(hw: f64, hh: f64, dx: f64, dy: f64) -> f64 {
    let tx = if dx == 0.0 {
        f64::INFINITY
    } else {
        hw / dx.abs()
    };
    let ty = if dy == 0.0 {
        f64::INFINITY
    } else {
        hh / dy.abs()
    };
    jmin(tx, ty)
}
