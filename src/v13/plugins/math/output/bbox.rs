//! The sizes of boxes and of their lines: `util/BBox.ts` and `output/common/LineBBox.ts`.

use crate::v13::plugins::math::lengths::BIG;
use std::rc::Rc;

#[derive(Debug, Clone, Copy)]
pub(super) struct BBox {
    pub(super) w: f64,
    pub(super) h: f64,
    pub(super) d: f64,
    pub(super) l: f64,
    pub(super) r: f64,
    pub(super) ic: f64,
    pub(super) oc: f64,
    pub(super) sk: f64,
    pub(super) dx: f64,
    pub(super) scale: f64,
    pub(super) rscale: f64,
    /// Whether the width is a percentage of the container's.
    pub(super) percent: bool,
}

impl BBox {
    pub(super) const ZERO: Self = Self {
        w: 0.0,
        h: 0.0,
        d: 0.0,
        l: 0.0,
        r: 0.0,
        ic: 0.0,
        oc: 0.0,
        sk: 0.0,
        dx: 0.0,
        scale: 1.0,
        rscale: 1.0,
        percent: false,
    };

    pub(super) const EMPTY: Self = Self {
        h: -BIG,
        d: -BIG,
        ..Self::ZERO
    };

    /// `new BBox(def)`: the three sizes only.
    pub(super) fn of(b: &Self) -> Self {
        Self {
            w: b.w,
            h: b.h,
            d: b.d,
            ..Self::ZERO
        }
    }

    pub(super) fn empty(&mut self) {
        self.w = 0.0;
        self.h = -BIG;
        self.d = -BIG;
    }

    pub(super) fn clean(&mut self) {
        for side in [&mut self.w, &mut self.h, &mut self.d] {
            if *side == -BIG {
                *side = 0.0;
            }
        }
    }

    /// The width with the spaces around it, at the scale of what holds it.
    pub(super) fn full(&self) -> f64 {
        self.rscale * (self.w + self.l + self.r)
    }

    pub(super) fn combine(&mut self, b: &Self, x: f64, y: f64) {
        let w = x + b.full();
        let h = y + b.rscale * b.h;
        let d = b.rscale * b.d - y;
        if w > self.w {
            self.w = w;
        }
        if h > self.h {
            self.h = h;
        }
        if d > self.d {
            self.d = d;
        }
    }

    pub(super) fn append(&mut self, b: &Self) {
        self.w += b.full();
        self.grow(b.rscale * b.h, b.rscale * b.d);
    }

    pub(super) fn grow(&mut self, h: f64, d: f64) {
        if h > self.h {
            self.h = h;
        }
        if d > self.d {
            self.d = d;
        }
    }
}

/// How the first line, those between and the last one are aligned and shifted.
pub(super) type Indent = Rc<[(String, String); 3]>;

#[derive(Debug, Clone)]
pub(super) struct Line {
    pub(super) b: BBox,
    pub(super) leading: f64,
    pub(super) indent: Option<Indent>,
    pub(super) first: bool,
    /// The child and its line the line starts with, and those it ends with.
    pub(super) start: Option<(usize, usize)>,
    pub(super) end: Option<(usize, usize)>,
}

impl Line {
    pub(super) fn from(b: BBox, leading: f64) -> Self {
        Self {
            b,
            leading,
            indent: None,
            first: false,
            start: None,
            end: None,
        }
    }
}
