//! Path data and transforms built from numbers: `packages/core/src/svg/path.ts`.

use super::escape::num_into;

/// `pathBuilder()`: SVG path data, every number through `num()`.
#[derive(Debug, Default, Clone)]
pub(crate) struct PathBuilder {
    d: String,
}

impl PathBuilder {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// A builder whose data can grow to `bytes` without reallocating.
    pub(crate) fn with_capacity(bytes: usize) -> Self {
        Self {
            d: String::with_capacity(bytes),
        }
    }

    fn pair(&mut self, x: f64, y: f64) {
        num_into(&mut self.d, x);
        self.d.push(',');
        num_into(&mut self.d, y);
    }

    pub(crate) fn move_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.d.push('M');
        self.pair(x, y);
        self
    }

    pub(crate) fn line_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.d.push('L');
        self.pair(x, y);
        self
    }

    /// A cubic Bézier to (x, y) with control points (x1, y1) and (x2, y2).
    pub(crate) fn curve_to(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        x: f64,
        y: f64,
    ) -> &mut Self {
        self.d.push('C');
        self.pair(x1, y1);
        self.d.push(' ');
        self.pair(x2, y2);
        self.d.push(' ');
        self.pair(x, y);
        self
    }

    /// A quadratic Bézier to (x, y) with control point (x1, y1).
    pub(crate) fn quad_to(&mut self, x1: f64, y1: f64, x: f64, y: f64) -> &mut Self {
        self.d.push('Q');
        self.pair(x1, y1);
        self.d.push(' ');
        self.pair(x, y);
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn arc_to(
        &mut self,
        rx: f64,
        ry: f64,
        rotation: f64,
        large: bool,
        sweep: bool,
        x: f64,
        y: f64,
    ) -> &mut Self {
        self.d.push('A');
        self.pair(rx, ry);
        self.d.push(' ');
        num_into(&mut self.d, rotation);
        self.d.push_str(if large { " 1," } else { " 0," });
        self.d.push_str(if sweep { "1 " } else { "0 " });
        self.pair(x, y);
        self
    }

    pub(crate) fn close(&mut self) -> &mut Self {
        self.d.push('Z');
        self
    }

    /// The path data written so far.
    pub(crate) fn done(&mut self) -> String {
        std::mem::take(&mut self.d)
    }
}

/// `translate(x,y)`.
pub(crate) fn translate(x: f64, y: f64) -> String {
    let mut s = String::from("translate(");
    num_into(&mut s, x);
    s.push(',');
    num_into(&mut s, y);
    s.push(')');
    s
}

/// `rotate(a)` or `rotate(a,cx,cy)`.
pub(crate) fn rotate(angle: f64, centre: Option<(f64, f64)>) -> String {
    let mut s = String::from("rotate(");
    num_into(&mut s, angle);
    if let Some((cx, cy)) = centre {
        s.push(',');
        num_into(&mut s, cx);
        s.push(',');
        num_into(&mut s, cy);
    }
    s.push(')');
    s
}

/// `scale(sx,sy)`.
pub(crate) fn scale(sx: f64, sy: f64) -> String {
    let mut s = String::from("scale(");
    num_into(&mut s, sx);
    s.push(',');
    num_into(&mut s, sy);
    s.push(')');
    s
}
