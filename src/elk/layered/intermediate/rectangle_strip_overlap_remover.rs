//! `org.eclipse.elk.alg.common.overlaps.RectangleStripOverlapRemover` with its
//! default `GreedyRectangleStripOverlapRemover` strategy: moves rectangles in
//! a strip away from a start coordinate until they no longer overlap.

use super::label_cell::ElkRectangle;

/// `OverlapRemovalDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OverlapRemovalDirection {
    Up,
    Down,
    Left,
    Right,
}

struct RectangleNode {
    /// Index of the rectangle as added.
    input: usize,
    /// `originalRectangle` (only distinct from `rectangle` for LEFT/RIGHT).
    original: ElkRectangle,
    rectangle: ElkRectangle,
    overlapping: Vec<usize>,
}

/// `RectangleStripOverlapRemover`.
pub(crate) struct RectangleStripOverlapRemover {
    direction: OverlapRemovalDirection,
    gap_vertical: f64,
    gap_horizontal: f64,
    start_coordinate: f64,
    nodes: Vec<RectangleNode>,
}

impl RectangleStripOverlapRemover {
    /// `createForDirection(direction)`.
    pub fn create_for_direction(direction: OverlapRemovalDirection) -> Self {
        RectangleStripOverlapRemover {
            direction,
            gap_vertical: 5.0,
            gap_horizontal: 5.0,
            start_coordinate: 0.0,
            nodes: Vec::new(),
        }
    }

    /// `withGap(horizontal, vertical)`.
    pub fn with_gap(mut self, horizontal: f64, vertical: f64) -> Self {
        self.gap_horizontal = horizontal;
        self.gap_vertical = vertical;
        self
    }

    /// `withStartCoordinate(coordinate)`.
    pub fn with_start_coordinate(mut self, c: f64) -> Self {
        self.start_coordinate = c;
        self
    }

    /// `addRectangle(rectangle)`.
    pub fn add_rectangle(&mut self, r: ElkRectangle) {
        let imported = match self.direction {
            OverlapRemovalDirection::Up | OverlapRemovalDirection::Down => r,
            _ => ElkRectangle::new(r.y, 0.0, r.height, r.width),
        };
        self.nodes.push(RectangleNode {
            input: self.nodes.len(),
            original: r,
            rectangle: imported,
            overlapping: Vec::new(),
        });
    }

    fn aliased(&self) -> bool {
        matches!(
            self.direction,
            OverlapRemovalDirection::Up | OverlapRemovalDirection::Down
        )
    }

    /// `removeOverlaps()`: returns the strip size and the moved rectangles
    /// in the order they were added.
    pub fn remove_overlaps(mut self) -> (f64, Vec<ElkRectangle>) {
        self.nodes
            .sort_by(|a, b| a.rectangle.x.total_cmp(&b.rectangle.x));
        self.compute_overlaps();
        let strip_size = self.greedy();
        let start = self.start_coordinate;
        let aliased = self.aliased();
        let mut out = vec![ElkRectangle::default(); self.nodes.len()];
        for n in &mut self.nodes {
            let r = n.rectangle;
            if aliased {
                n.original = n.rectangle;
            }
            match self.direction {
                OverlapRemovalDirection::Up => n.original.y = start - r.height - r.y,
                OverlapRemovalDirection::Down => n.original.y += start,
                OverlapRemovalDirection::Left => n.original.x = start - r.height - r.y,
                OverlapRemovalDirection::Right => n.original.x = start + r.y,
            }
            out[n.input] = n.original;
        }
        (strip_size, out)
    }

    fn compute_overlaps(&mut self) {
        // A `TreeSet` ordered by right border: equal right borders are one element.
        let mut set: Vec<usize> = Vec::new();
        let right = |n: &RectangleNode| n.rectangle.x + n.rectangle.width;
        for cur in 0..self.nodes.len() {
            let scanline = self.nodes[cur].rectangle.x;
            while let Some(&first) = set.first() {
                if right(&self.nodes[first]) < scanline {
                    set.remove(0);
                } else {
                    break;
                }
            }
            for &i in &set {
                self.nodes[i].overlapping.push(cur);
                self.nodes[cur].overlapping.push(i);
            }
            let key = right(&self.nodes[cur]);
            match set.binary_search_by(|&i| right(&self.nodes[i]).total_cmp(&key)) {
                Ok(_) => {}
                Err(pos) => set.insert(pos, cur),
            }
        }
    }

    /// `GreedyRectangleStripOverlapRemover.removeOverlaps`.
    fn greedy(&mut self) -> f64 {
        let gap = self.gap_vertical;
        let mut placed = vec![false; self.nodes.len()];
        let mut strip_size: f64 = 0.0;
        for cur in 0..self.nodes.len() {
            let mut y_pos = 0.0;
            let mut ov = std::mem::take(&mut self.nodes[cur].overlapping);
            ov.sort_by(|&a, &b| {
                self.nodes[a]
                    .rectangle
                    .y
                    .total_cmp(&self.nodes[b].rectangle.y)
            });
            for &o in &ov {
                if placed[o] {
                    let cr = self.nodes[cur].rectangle;
                    let or = self.nodes[o].rectangle;
                    if y_pos < or.y + or.height + gap && y_pos + cr.height + gap > or.y {
                        y_pos = or.y + or.height + gap;
                    }
                }
            }
            self.nodes[cur].overlapping = ov;
            self.nodes[cur].rectangle.y = y_pos;
            placed[cur] = true;
            let r = self.nodes[cur].rectangle;
            strip_size = strip_size.max(r.y + r.height);
        }
        strip_size
    }
}
