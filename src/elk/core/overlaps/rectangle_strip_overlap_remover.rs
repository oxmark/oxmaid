//! `RectangleStripOverlapRemover`: removes overlaps between rectangles by
//! moving them away from a start coordinate in one direction.

use super::greedy_rectangle_strip_overlap_remover;
use crate::elk::math::ElkRectangle;

const DEFAULT_GAP: f64 = 5.0;

/// `RectangleStripOverlapRemover.OverlapRemovalDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OverlapRemovalDirection {
    Up,
    Down,
    Left,
    Right,
}

/// `RectangleStripOverlapRemover.RectangleNode`.
#[derive(Clone, Debug)]
pub(crate) struct RectangleNode {
    /// The position of the rectangle in the order it was added.
    pub index: usize,
    /// The rectangle in the remover's coordinates.
    pub rectangle: ElkRectangle,
    /// The original rectangle when it is not the same object as `rectangle`
    /// (for left and right overlap removal).
    pub original_rectangle: Option<ElkRectangle>,
    /// Overlapping nodes, as positions in the remover's node list.
    pub overlapping_nodes: Vec<usize>,
}

impl RectangleNode {
    /// The original rectangle (the same as `rectangle` for up and down).
    pub fn original(&self) -> ElkRectangle {
        self.original_rectangle.unwrap_or(self.rectangle)
    }
}

/// `RectangleStripOverlapRemover` with the default (greedy) strategy.
#[derive(Clone, Debug)]
pub(crate) struct RectangleStripOverlapRemover {
    overlap_removal_direction: OverlapRemovalDirection,
    gap_vertical: f64,
    gap_horizontal: f64,
    start_coordinate: f64,
    pub rectangle_nodes: Vec<RectangleNode>,
}

impl RectangleStripOverlapRemover {
    /// `createForDirection(direction)`.
    pub fn create_for_direction(direction: OverlapRemovalDirection) -> Self {
        RectangleStripOverlapRemover {
            overlap_removal_direction: direction,
            gap_vertical: DEFAULT_GAP,
            gap_horizontal: DEFAULT_GAP,
            start_coordinate: 0.0,
            rectangle_nodes: Vec::new(),
        }
    }

    /// `withGap(horizontalGap, verticalGap)`.
    pub fn with_gap(mut self, horizontal_gap: f64, vertical_gap: f64) -> Self {
        self.gap_horizontal = horizontal_gap;
        self.gap_vertical = vertical_gap;
        self
    }

    /// `withStartCoordinate(coordinate)`.
    pub fn with_start_coordinate(mut self, coordinate: f64) -> Self {
        self.start_coordinate = coordinate;
        self
    }

    /// `addRectangle(rectangle)`.
    pub fn add_rectangle(&mut self, rectangle: ElkRectangle) {
        let index = self.rectangle_nodes.len();
        let (rect, original) = match self.overlap_removal_direction {
            OverlapRemovalDirection::Up | OverlapRemovalDirection::Down => (rectangle, None),
            OverlapRemovalDirection::Left | OverlapRemovalDirection::Right => (
                ElkRectangle::new(rectangle.y, 0.0, rectangle.height, rectangle.width),
                Some(rectangle),
            ),
        };
        self.rectangle_nodes.push(RectangleNode {
            index,
            rectangle: rect,
            original_rectangle: original,
            overlapping_nodes: Vec::new(),
        });
    }

    /// `getHorizontalGap()`.
    pub fn horizontal_gap(&self) -> f64 {
        self.gap_horizontal
    }

    /// `getVerticalGap()`.
    pub fn vertical_gap(&self) -> f64 {
        self.gap_vertical
    }

    /// The original rectangles, in the order they were added.
    pub fn rectangles(&self) -> Vec<ElkRectangle> {
        let mut v = vec![ElkRectangle::default(); self.rectangle_nodes.len()];
        for node in &self.rectangle_nodes {
            v[node.index] = node.original();
        }
        v
    }

    fn export_rectangle(&mut self, i: usize) {
        let start = self.start_coordinate;
        let node = &mut self.rectangle_nodes[i];
        let rectangle = node.rectangle;
        match self.overlap_removal_direction {
            OverlapRemovalDirection::Up => {
                node.rectangle.y = start - rectangle.height - rectangle.y;
            }
            OverlapRemovalDirection::Down => {
                node.rectangle.y += start;
            }
            OverlapRemovalDirection::Left => {
                node.original_rectangle.as_mut().unwrap().x =
                    start - rectangle.height - rectangle.y;
            }
            OverlapRemovalDirection::Right => {
                node.original_rectangle.as_mut().unwrap().x = start + rectangle.y;
            }
        }
    }

    /// `removeOverlaps()`: returns the strip size.
    pub fn remove_overlaps(&mut self) -> f64 {
        self.rectangle_nodes
            .sort_by(|n1, n2| n1.rectangle.x.total_cmp(&n2.rectangle.x));

        self.compute_overlaps();
        let strip_size = greedy_rectangle_strip_overlap_remover::remove_overlaps(self);

        for i in 0..self.rectangle_nodes.len() {
            self.export_rectangle(i);
        }

        strip_size
    }

    fn compute_overlaps(&mut self) {
        let right = |r: &ElkRectangle| r.x + r.width;
        // A sorted set by right border (`TreeSet`: equal borders count as equal elements)
        let mut intersecting_nodes: Vec<usize> = Vec::new();

        for curr in 0..self.rectangle_nodes.len() {
            let scanline_pos = self.rectangle_nodes[curr].rectangle.x;

            while let Some(&first) = intersecting_nodes.first() {
                if right(&self.rectangle_nodes[first].rectangle) < scanline_pos {
                    intersecting_nodes.remove(0);
                } else {
                    break;
                }
            }

            for &intersecting in &intersecting_nodes {
                self.rectangle_nodes[intersecting]
                    .overlapping_nodes
                    .push(curr);
                self.rectangle_nodes[curr]
                    .overlapping_nodes
                    .push(intersecting);
            }

            let key = right(&self.rectangle_nodes[curr].rectangle);
            match intersecting_nodes
                .binary_search_by(|&n| right(&self.rectangle_nodes[n].rectangle).total_cmp(&key))
            {
                Ok(_) => {}
                Err(pos) => intersecting_nodes.insert(pos, curr),
            }
        }
    }
}
