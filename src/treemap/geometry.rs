//! Squarified tiling follows d3-hierarchy 3.1.2 (ISC; see LICENSE.d3-hierarchy).

use super::Node;

#[derive(Clone, Copy, Default)]
pub(super) struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub fn width(self) -> f64 {
        self.x1 - self.x0
    }
    pub fn height(self) -> f64 {
        self.y1 - self.y0
    }

    fn inset(self, left: f64, top: f64, right: f64, bottom: f64) -> Self {
        let mut rect = Self {
            x0: self.x0 + left,
            y0: self.y0 + top,
            x1: self.x1 - right,
            y1: self.y1 - bottom,
        };
        if rect.x0 > rect.x1 {
            rect.x0 = (rect.x0 + rect.x1) / 2.0;
            rect.x1 = rect.x0;
        }
        if rect.y0 > rect.y1 {
            rect.y0 = (rect.y0 + rect.y1) / 2.0;
            rect.y1 = rect.y0;
        }
        rect
    }

    fn round(self) -> Self {
        Rect {
            x0: self.x0.round(),
            y0: self.y0.round(),
            x1: self.x1.round(),
            y1: self.y1.round(),
        }
    }
}

pub(super) struct Tile {
    pub rect: Rect,
    pub total: f64,
    pub parent: usize,
    pub children: Vec<usize>,
}

pub(super) fn layout(nodes: &[Node], width: f64, height: f64, gap: f64) -> Vec<Tile> {
    let mut tiles = Vec::with_capacity(nodes.len() + 1);
    tiles.push(Tile {
        rect: Rect {
            x0: 0.0,
            y0: 0.0,
            x1: width,
            y1: height,
        },
        total: 0.0,
        parent: 0,
        children: Vec::new(),
    });
    for (index, node) in nodes.iter().enumerate() {
        let parent = node
            .parent
            .filter(|&parent| parent < index)
            .map_or(0, |index| index + 1);
        tiles[parent].children.push(index + 1);
        tiles.push(Tile {
            rect: Rect::default(),
            total: node.value.filter(|n| n.is_finite()).unwrap_or(0.0).max(0.0),
            parent,
            children: Vec::new(),
        });
    }
    for index in (1..tiles.len()).rev() {
        let parent = tiles[index].parent;
        tiles[parent].total = (tiles[parent].total + tiles[index].total).min(f64::MAX);
    }
    for index in 0..tiles.len() {
        let mut children = std::mem::take(&mut tiles[index].children);
        children.sort_by(|&a, &b| tiles[b].total.total_cmp(&tiles[a].total));
        if !children.is_empty() {
            let edge = 10.0 - gap / 2.0;
            let inner = tiles[index].rect.inset(edge, edge + 25.0, edge, edge);
            squarify(&mut tiles, &children, inner);
            for &child in &children {
                let inset = gap / 2.0;
                tiles[child].rect = tiles[child].rect.inset(inset, inset, inset, inset);
            }
        }
        tiles[index].children = children;
    }
    for tile in &mut tiles {
        tile.rect = tile.rect.round();
    }
    tiles
}

fn squarify(tiles: &mut [Tile], children: &[usize], mut rect: Rect) {
    let ratio = (1.0 + 5.0_f64.sqrt()) / 2.0;
    let max = children
        .iter()
        .map(|&id| tiles[id].total)
        .fold(0.0, f64::max)
        .max(1.0);
    let mut remaining = children
        .iter()
        .map(|&child| tiles[child].total / max)
        .sum::<f64>();
    let mut start = 0;
    while start < children.len() {
        let mut end = start;
        let mut weight;
        loop {
            weight = tiles[children[end]].total / max;
            end += 1;
            if weight > 0.0 || end == children.len() {
                break;
            }
        }
        let w = rect.width();
        let h = rect.height();
        let mut min = weight;
        let mut max_row = weight;
        if remaining > 0.0 && w > 0.0 && h > 0.0 {
            let alpha = (w / h).max(h / w) / (remaining * ratio);
            let worst = |sum: f64, low: f64, high: f64| {
                let beta = sum * sum * alpha;
                (high / beta).max(beta / low)
            };
            let mut quality = worst(weight, min, max_row);
            while end < children.len() {
                let next = tiles[children[end]].total / max;
                let low = min.min(next);
                let high = max_row.max(next);
                let score = worst(weight + next, low, high);
                if score > quality {
                    break;
                }
                quality = score;
                min = low;
                max_row = high;
                weight += next;
                end += 1;
            }
        }
        let fraction = if remaining > 0.0 {
            (weight / remaining).clamp(0.0, 1.0)
        } else {
            1.0
        };
        if w < h {
            let bottom = rect.y0 + h * fraction;
            let mut x = rect.x0;
            for &child in &children[start..end] {
                let previous = x;
                if weight > 0.0 {
                    x += w * (tiles[child].total / max) / weight;
                }
                tiles[child].rect = Rect {
                    x0: previous,
                    y0: rect.y0,
                    x1: x,
                    y1: bottom,
                };
            }
            rect.y0 = bottom;
        } else {
            let right = rect.x0 + w * fraction;
            let mut y = rect.y0;
            for &child in &children[start..end] {
                let previous = y;
                if weight > 0.0 {
                    y += h * (tiles[child].total / max) / weight;
                }
                tiles[child].rect = Rect {
                    x0: rect.x0,
                    y0: previous,
                    x1: right,
                    y1: y,
                };
            }
            rect.x0 = right;
        }
        remaining = (remaining - weight).max(0.0);
        start = end;
    }
}
