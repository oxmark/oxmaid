//! Cells of the C4 text output: `src/ascii/{grid,counts}.ts`.

use std::collections::HashSet;

use super::super::shapes::Rect;
use crate::v13::core::ascii::{cell, CellRect};

/// `Grid`: px to cells.
pub(super) struct Grid {
    size: (f64, f64),
}

impl Grid {
    pub(super) fn new(size: (f64, f64)) -> Grid {
        Grid { size }
    }

    pub(super) fn col(&self, x: f64) -> i64 {
        cell(x / self.size.0)
    }

    pub(super) fn row(&self, y: f64) -> i64 {
        cell(y / self.size.1)
    }

    pub(super) fn at(&self, x: f64, y: f64) -> (f64, f64) {
        (x / self.size.0, y / self.size.1)
    }

    pub(super) fn rect(&self, r: &Rect) -> CellRect {
        let (x, y) = (self.col(r.x), self.row(r.y));
        CellRect::new(
            x,
            y,
            (self.col(r.x + r.width) - x).max(2),
            (self.row(r.y + r.height) - y).max(2),
        )
    }
}

/// `CellSet`.
#[derive(Default)]
pub(super) struct CellSet(HashSet<i64>);

impl CellSet {
    /// `CellSet.key`.
    fn key(x: i64, y: i64) -> i64 {
        y * 0x10_0000 + x
    }

    pub(super) fn add(&mut self, x: i64, y: i64) {
        self.0.insert(Self::key(x, y));
    }

    pub(super) fn has(&self, x: i64, y: i64) -> bool {
        self.0.contains(&Self::key(x, y))
    }

    pub(super) fn rect(&mut self, r: &CellRect) {
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                self.add(x, y);
            }
        }
    }

    pub(super) fn border(&mut self, r: &CellRect) {
        for x in r.x..=r.right() {
            self.add(x, r.y);
            self.add(x, r.bottom());
        }
        for y in r.y..=r.bottom() {
            self.add(r.x, y);
            self.add(r.right(), y);
        }
    }
}

/// `BlockCounts`: how many cells of any block of `region` are marked, from running sums.
pub(super) struct BlockCounts {
    region: CellRect,
    sums: Vec<i32>,
    stride: i64,
}

impl BlockCounts {
    pub(super) fn new(region: CellRect, marked: impl Fn(i64, i64) -> bool) -> BlockCounts {
        let stride = region.width + 1;
        let mut sums = vec![0; (stride * (region.height + 1)) as usize];
        for j in 0..region.height {
            let mut row = 0;
            for i in 0..region.width {
                row += i32::from(marked(region.x + i, region.y + j));
                let at = ((j + 1) * stride + 1 + i) as usize;
                sums[at] = sums[at - stride as usize] + row;
            }
        }
        BlockCounts {
            region,
            sums,
            stride,
        }
    }

    pub(super) fn count(&self, x: i64, y: i64, w: i64, h: i64) -> i32 {
        let a = (y - self.region.y) * self.stride + (x - self.region.x);
        let b = a + h * self.stride;
        let at = |i: i64| self.sums[i as usize];
        at(b + w) - at(b) - at(a + w) + at(a)
    }
}
