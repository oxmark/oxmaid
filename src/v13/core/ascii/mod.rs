//! The text grid of the ASCII and Unicode output: `packages/core/src/ascii`.
//!
//! Text output is laid out by the SVG output's own layouts, in character cells
//! ([`UnitProfile`](crate::v13::core::layout::units::UnitProfile)), and drawn on a [`Canvas`].

pub(crate) mod canvas;
pub(crate) mod draw;
#[rustfmt::skip]
mod generated;
pub(crate) mod glyphs;
pub(crate) mod grapheme;
pub(crate) mod heap;
pub(crate) mod repair;
pub(crate) mod snap;

pub(crate) use canvas::{check_cell_work, Canvas, CellBudget};
pub(crate) use draw::{draw_box, draw_frame, draw_text, BoxOptions, BoxShape, CellRect};
pub(crate) use glyphs::{
    arm_of, glyph_for, into_side, junction, opposite, Dir4, GlyphSet, Sides, Stroke, ASCII, DOWN,
    DX, DY, LEFT, RIGHT, UNICODE, UP,
};
pub(crate) use grapheme::{cell_width, graphemes};
pub(crate) use heap::{Heap, HeapTies};
pub(crate) use repair::repair_routes;
pub(crate) use snap::{cell, snap_route, Cell};

/// The resolved `ascii` options (`asciiOptions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct AsciiOptions {
    /// The `ascii` charset rather than `unicode`.
    pub ascii: bool,
    /// `roomy` padding rather than `compact`.
    pub roomy: bool,
    /// Columns to fit, at least 1.
    pub max_width: Option<i64>,
}

impl AsciiOptions {
    /// The glyph set of the charset (`glyphSetOf`).
    pub(crate) fn glyphs(&self) -> &'static GlyphSet {
        if self.ascii {
            &ASCII
        } else {
            &UNICODE
        }
    }
}
