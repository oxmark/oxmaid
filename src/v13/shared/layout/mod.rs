//! `shared/src/layout`: boxes.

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

    /// `Math.min`/`Math.max` as JavaScript has them: a NaN spreads.
    pub(crate) fn add(&mut self, r: &Rect) {
        fn min(a: f64, b: f64) -> f64 {
            if a.is_nan() || b.is_nan() {
                f64::NAN
            } else {
                a.min(b)
            }
        }
        fn max(a: f64, b: f64) -> f64 {
            if a.is_nan() || b.is_nan() {
                f64::NAN
            } else {
                a.max(b)
            }
        }
        self.x0 = min(self.x0, r.x);
        self.y0 = min(self.y0, r.y);
        self.x1 = max(self.x1, r.x + r.width);
        self.y1 = max(self.y1, r.y + r.height);
    }

    pub(crate) fn rect(&self) -> Rect {
        Rect::new(self.x0, self.y0, self.x1 - self.x0, self.y1 - self.y0)
    }
}
