//! `SelfHyperLoopLabels`: the labels of a self hyper loop, placed as a block.

use crate::elk::layered::graph::{Arena, LabelId};
use crate::elk::layered::options::{Direction, JavaEnum, PortSide};
use crate::elk::math::KVector;

crate::elk::layered::options::java_enum!(
    /// `SelfHyperLoopLabels.Alignment`.
    LabelAlignment {
        Center = "CENTER",
        Left = "LEFT",
        Right = "RIGHT",
        Top = "TOP",
    }
);

/// `SelfHyperLoopLabels`.
#[derive(Clone, Debug)]
pub(crate) struct SelfHyperLoopLabels {
    pub id: i32,
    pub l_labels: Vec<LabelId>,
    pub size: KVector,
    pub position: KVector,
    pub layout_direction: Direction,
    pub label_label_spacing: f64,
    pub side: Option<PortSide>,
    pub alignment: Option<LabelAlignment>,
    /// A port index into the holder.
    pub alignment_reference_sl_port: Option<usize>,
}

impl SelfHyperLoopLabels {
    /// `new SelfHyperLoopLabels(slLoop)` with the node's direction and spacing.
    pub fn new(layout_direction: Direction, label_label_spacing: f64) -> Self {
        SelfHyperLoopLabels {
            id: 0,
            l_labels: Vec::new(),
            size: KVector::default(),
            position: KVector::default(),
            layout_direction,
            label_label_spacing,
            side: None,
            alignment: None,
            alignment_reference_sl_port: None,
        }
    }

    /// `addLLabels(labels)`.
    pub fn add_l_labels(&mut self, a: &Arena, labels: &[LabelId]) {
        for &l in labels {
            self.l_labels.push(l);
            let s = a[l].size;
            if self.layout_direction.is_horizontal() {
                self.size.x = self.size.x.max(s.x);
                self.size.y += s.y;
                if self.l_labels.len() > 1 {
                    self.size.y += self.label_label_spacing;
                }
            } else {
                self.size.x += s.x;
                self.size.y = self.size.y.max(s.y);
                if self.l_labels.len() > 1 {
                    self.size.x += self.label_label_spacing;
                }
            }
        }
    }

    /// `applyPlacement(offset)`.
    pub fn apply_placement(&self, a: &mut Arena, offset: KVector) {
        let (mut x, mut y) = (self.position.x, self.position.y);
        if self.layout_direction.is_horizontal() {
            for &l in &self.l_labels {
                let ls = a[l].size;
                let mut p = KVector::default();
                if self.alignment == Some(LabelAlignment::Left) || self.side == Some(PortSide::East)
                {
                    p.x = x;
                } else if self.alignment == Some(LabelAlignment::Right)
                    || self.side == Some(PortSide::West)
                {
                    p.x = x + self.size.x - ls.x;
                } else {
                    p.x = x + (self.size.x - ls.x) / 2.0;
                }
                p.y = y;
                a[l].pos = p + offset;
                y += ls.y + self.label_label_spacing;
            }
        } else {
            for &l in &self.l_labels {
                let ls = a[l].size;
                let mut p = KVector::new(x, 0.0);
                if self.side == Some(PortSide::North) {
                    p.y = y + self.size.y - ls.y;
                } else {
                    p.y = y;
                }
                a[l].pos = p + offset;
                x += ls.x + self.label_label_spacing;
            }
        }
    }
}
