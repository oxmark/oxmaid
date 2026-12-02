//! Geometry primitives of ELK's `org.eclipse.elk.core.math`.
//!
//! ELK runs in Mermaid as GWT-compiled JavaScript, so every Java `float` is a
//! JavaScript double there. This port uses `f64` everywhere, also where the
//! Java source says `float`, to get the same numbers as elkjs.

use std::ops::{Add, AddAssign, Sub, SubAssign};

/// A two-dimensional vector (`KVector`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct KVector {
    pub x: f64,
    pub y: f64,
}

impl KVector {
    pub const fn new(x: f64, y: f64) -> Self {
        KVector { x, y }
    }

    /// `KVector.length()`.
    pub fn length(self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// `KVector.distance(other)`.
    pub fn distance(self, other: KVector) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }

    /// `KVector.scale(s)`, returning the scaled copy.
    pub fn scale(self, s: f64) -> Self {
        KVector::new(self.x * s, self.y * s)
    }

    /// `KVector.scale(sx, sy)`, returning the scaled copy.
    pub fn scale_xy(self, sx: f64, sy: f64) -> Self {
        KVector::new(self.x * sx, self.y * sy)
    }

    /// `KVector.normalize()`: unit vector, or unchanged when the length is 0.
    pub fn normalize(self) -> Self {
        let len = self.length();
        if len > 0.0 {
            KVector::new(self.x / len, self.y / len)
        } else {
            self
        }
    }

    /// `KVector.negate()`.
    pub fn negate(self) -> Self {
        KVector::new(-self.x, -self.y)
    }

    /// `KVector.dotProduct(other)`.
    pub fn dot(self, other: KVector) -> f64 {
        self.x * other.x + self.y * other.y
    }
}

impl Add for KVector {
    type Output = KVector;
    fn add(self, o: KVector) -> KVector {
        KVector::new(self.x + o.x, self.y + o.y)
    }
}

impl AddAssign for KVector {
    fn add_assign(&mut self, o: KVector) {
        self.x += o.x;
        self.y += o.y;
    }
}

impl Sub for KVector {
    type Output = KVector;
    fn sub(self, o: KVector) -> KVector {
        KVector::new(self.x - o.x, self.y - o.y)
    }
}

impl SubAssign for KVector {
    fn sub_assign(&mut self, o: KVector) {
        self.x -= o.x;
        self.y -= o.y;
    }
}

/// A chain of points (`KVectorChain`), such as an edge's bend points.
pub(crate) type KVectorChain = Vec<KVector>;

/// Four side values: `ElkPadding`, `ElkMargin`, `LPadding`, `LMargin` and
/// `Spacing` all share this layout.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Spacing {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Spacing {
    pub const fn new(top: f64, right: f64, bottom: f64, left: f64) -> Self {
        Spacing {
            top,
            right,
            bottom,
            left,
        }
    }

    /// All four sides set to `v`.
    pub const fn uniform(v: f64) -> Self {
        Spacing::new(v, v, v, v)
    }

    /// `left + right`.
    pub fn horizontal(&self) -> f64 {
        self.left + self.right
    }

    /// `top + bottom`.
    pub fn vertical(&self) -> f64 {
        self.top + self.bottom
    }
}

/// `ElkPadding`.
pub(crate) type Padding = Spacing;
/// `ElkMargin`.
pub(crate) type Margin = Spacing;

/// `ElkRectangle`: a rectangle given by its upper left corner and its size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ElkRectangle {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ElkRectangle {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        ElkRectangle {
            x,
            y,
            width,
            height,
        }
    }

    /// `ElkRectangle.union(other)`: grows this rectangle to contain `other`.
    pub fn union(&mut self, other: &ElkRectangle) {
        let mut x1 = self.x.min(other.x);
        let mut y1 = self.y.min(other.y);
        let mut x2 = (self.x + self.width).max(other.x + other.width);
        let mut y2 = (self.y + self.height).max(other.y + other.height);
        if x2 < x1 {
            std::mem::swap(&mut x1, &mut x2);
        }
        if y2 < y1 {
            std::mem::swap(&mut y1, &mut y2);
        }
        *self = ElkRectangle::new(x1, y1, x2 - x1, y2 - y1);
    }
}
