use super::Mindmap;
use crate::layout::Point;

#[derive(Clone, Copy)]
pub(super) struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Layout {
    Radial,
    Tidy,
    Layered,
}

impl Layout {
    pub fn from_map(map: &Mindmap) -> Self {
        match map.config.layout.as_deref() {
            Some("tidy-tree") => Self::Tidy,
            Some("dagre" | "elk") => Self::Layered,
            _ => Self::Radial,
        }
    }
}

pub(super) fn position(map: &Mindmap, sizes: &[Size], layout: Layout) -> Vec<Point> {
    if sizes.is_empty() {
        return Vec::new();
    }
    match layout {
        Layout::Radial => radial(map, sizes),
        Layout::Tidy => tree(map, sizes, true),
        Layout::Layered => tree(map, sizes, false),
    }
}

fn breadth(sizes: &[Size], i: usize, horizontal: bool) -> f64 {
    if horizontal {
        sizes[i].height
    } else {
        sizes[i].width
    }
}

fn length(sizes: &[Size], i: usize, horizontal: bool) -> f64 {
    if horizontal {
        sizes[i].width
    } else {
        sizes[i].height
    }
}

/// Pack subtree strips in postorder. Each parent centers itself over its child strip.
fn tree(map: &Mindmap, sizes: &[Size], horizontal: bool) -> Vec<Point> {
    let gap = if horizontal { 20.0 } else { 50.0 };
    let rank_gap = if horizontal { 40.0 } else { 50.0 };
    let mut span = vec![0.0; sizes.len()];
    let mut child_strips = vec![0.0; sizes.len()];
    for i in (0..sizes.len()).rev() {
        let children = &map.nodes[i].children;
        let strip = children.iter().map(|&c| span[c]).sum::<f64>()
            + children.len().saturating_sub(1) as f64 * gap;
        span[i] = breadth(sizes, i, horizontal).max(strip);
        child_strips[i] = strip;
    }
    let mut positions = vec![Point { x: 0.0, y: 0.0 }; sizes.len()];
    if horizontal {
        positions[0].y = 20.0;
        for (side_index, direction) in [(0, -1.0), (1, 1.0)] {
            let children = map.nodes[0].children.iter().skip(side_index).step_by(2);
            let total = children.clone().map(|&c| span[c] + gap).sum::<f64>() - gap;
            let mut cursor = -total / 2.0;
            let mut top = f64::INFINITY;
            let mut bottom = f64::NEG_INFINITY;
            for &child in children.clone() {
                positions[child] = Point {
                    x: direction * (sizes[0].width / 2.0 + 71.0 + sizes[child].width / 2.0),
                    y: cursor + span[child] / 2.0,
                };
                top = top.min(positions[child].y - sizes[child].height);
                bottom = bottom.max(positions[child].y);
                cursor += span[child] + gap;
            }
            for &child in children {
                positions[child].y -= (top + bottom) / 2.0;
            }
        }
    }
    for i in usize::from(horizontal)..sizes.len() {
        let p = positions[i];
        let side = if p.x < 0.0 { -1.0 } else { 1.0 };
        let mut cursor = if horizontal { p.y } else { p.x } - child_strips[i] / 2.0;
        for &child in &map.nodes[i].children {
            let along =
                (length(sizes, i, horizontal) + length(sizes, child, horizontal)) / 2.0 + rank_gap;
            let across = cursor + span[child] / 2.0;
            positions[child] = if horizontal {
                Point {
                    x: p.x + side * along,
                    y: across,
                }
            } else {
                Point {
                    x: across,
                    y: p.y + along,
                }
            };
            cursor += span[child] + gap;
        }
    }
    positions
}

/// Allocate wedges by leaf count and space each ring using the largest node
/// radius and the nearest angular neighbors on that ring.
fn radial(map: &Mindmap, sizes: &[Size]) -> Vec<Point> {
    let mut leaves = vec![1usize; sizes.len()];
    for i in (0..sizes.len()).rev() {
        if !map.nodes[i].children.is_empty() {
            leaves[i] = map.nodes[i].children.iter().map(|&ch| leaves[ch]).sum();
        }
    }
    let mut wedge = vec![(0.0, 0.0); sizes.len()];
    let root = &map.nodes[0];
    let turn = std::f64::consts::TAU;
    let initial = if root.children.len() <= 2 {
        -std::f64::consts::FRAC_PI_2
    } else {
        0.0
    };
    wedge[0] = (initial, turn);
    let max_depth = map.nodes.iter().map(|node| node.depth).max().unwrap_or(0);
    let mut rings = vec![Vec::new(); max_depth + 1];
    for (i, node) in map.nodes.iter().enumerate() {
        rings[node.depth].push(i);
        let (mut angle, arc) = wedge[i];
        for &child in &node.children {
            let section = arc * leaves[child] as f64 / leaves[i] as f64;
            wedge[child] = (angle, section);
            angle += section;
        }
    }
    let mut centers = vec![Point { x: 0.0, y: 0.0 }; sizes.len()];
    let radius_of = |i: usize| sizes[i].width.hypot(sizes[i].height) / 2.0;
    let angle = |i: usize| wedge[i].0 + wedge[i].1 / 2.0;
    let mut radius = 0.0;
    let mut previous = radius_of(0);
    for band in &rings[1..] {
        let largest = band.iter().map(|&i| radius_of(i)).fold(0.0, f64::max);
        radius += previous + largest + 30.0;
        if band.len() > 1 {
            for (&a, &b) in band.iter().zip(band.iter().cycle().skip(1)) {
                let distance = (angle(b) - angle(a)).abs();
                let chord = 2.0 * (distance / 2.0).sin().abs();
                radius = radius.max((radius_of(a) + radius_of(b) + 15.0) / chord.max(0.001));
            }
        }
        previous = largest;
        for &i in band {
            centers[i] = Point {
                x: radius * angle(i).cos(),
                y: radius * angle(i).sin(),
            };
        }
    }
    centers
}
