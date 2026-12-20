//! `shared/src/layout`: boxes (`bounds.ts`, `points-box.ts`), and in the submodules the graph
//! builder's pieces (`graph.ts`, `grown.ts`, `segment-clip.ts`), pins and grid placements
//! (`pin.ts`, `placement.ts`, `placement-key.ts`) and edge ends on symbols (`symbol-end.ts`).

pub(crate) mod graph;
pub(crate) mod pin;
pub(crate) mod symbol_end;

use crate::v13::core::svg::escape::{js_max, js_min};

/// `Rect`: a box, `x`/`y` its top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub(crate) fn new(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    /// `centreX`.
    pub(crate) fn centre_x(&self) -> f64 {
        self.x + self.width / 2.0
    }

    /// `centreY`.
    pub(crate) fn centre_y(&self) -> f64 {
        self.y + self.height / 2.0
    }
}

/// `PlacedLabel`: a measured label and the box it is drawn in.
#[derive(Debug, Clone)]
pub(crate) struct PlacedLabel {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: crate::v13::core::text::MeasuredLabel,
}

impl PlacedLabel {
    /// The label's box.
    pub(crate) fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }

    /// `centreX`.
    pub(crate) fn centre_x(&self) -> f64 {
        self.x + self.width / 2.0
    }

    /// `centreY`.
    pub(crate) fn centre_y(&self) -> f64 {
        self.y + self.height / 2.0
    }
}

/// `RectUnion`: the smallest box holding every box added.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RectUnion {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Default for RectUnion {
    fn default() -> Self {
        Self::new()
    }
}

impl RectUnion {
    pub(crate) fn new() -> Self {
        RectUnion {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }

    /// `add`, with `Math.min`/`Math.max` as JavaScript has them (a NaN spreads, -0 < 0).
    pub(crate) fn add(&mut self, r: &Rect) {
        self.x0 = js_min(self.x0, r.x);
        self.y0 = js_min(self.y0, r.y);
        self.x1 = js_max(self.x1, r.x + r.width);
        self.y1 = js_max(self.y1, r.y + r.height);
    }

    pub(crate) fn rect(&self) -> Rect {
        Rect::new(self.x0, self.y0, self.x1 - self.x0, self.y1 - self.y0)
    }
}

/// `unionRects`: the smallest box holding every one of `rects`; a zero box at the origin for
/// none.
pub(crate) fn union_rects(rects: &[Rect]) -> Rect {
    if rects.is_empty() {
        return Rect::default();
    }
    let mut u = RectUnion::new();
    for r in rects {
        u.add(r);
    }
    u.rect()
}

/// `pointsBox`: the smallest box holding every point.
pub(crate) fn points_box(points: impl IntoIterator<Item = (f64, f64)>) -> Rect {
    let mut u = RectUnion::new();
    for (x, y) in points {
        u.add(&Rect::new(x, y, 0.0, 0.0));
    }
    u.rect()
}
