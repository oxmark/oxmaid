use std::collections::{HashMap, VecDeque};

use super::{AlignmentDirection, Architecture, Direction};
use crate::elk::Rect;
use crate::layout::Point;

pub(super) struct Node<'a> {
    pub id: &'a str,
    pub parent: Option<usize>,
    pub title_size: (f64, f64),
}

pub(super) struct Spacing {
    pub icon: f64,
    pub padding: f64,
    pub separation: f64,
    pub ideal: f64,
}

pub(super) struct Layout {
    pub nodes: Vec<Point>,
    pub groups: Vec<Rect>,
}

pub(super) fn place(
    chart: &Architecture,
    nodes: &[Node<'_>],
    parents: &[Option<usize>],
    group_headers: &[(f64, f64)],
    spacing: &Spacing,
) -> Layout {
    let n = nodes.len();
    let node_index: HashMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.id, i))
        .collect();
    let mut all = Union::new(n);
    let mut x = Axis::new(n);
    let mut y = Axis::new(n);

    let mut group_member = vec![None; parents.len()];
    for (i, node) in nodes.iter().enumerate() {
        if let Some(group) = node.parent {
            let mut root = group;
            while let Some(parent) = parents[root] {
                root = parent;
            }
            if let Some(other) = group_member[root] {
                all.join(i, other);
            } else {
                group_member[root] = Some(i);
            }
        }
    }
    let hint_gap =
        (spacing.ideal + spacing.icon * 0.1).max(spacing.separation + spacing.icon * 0.5);
    for hint in &chart.alignments {
        let members: Vec<_> = hint
            .members
            .iter()
            .filter_map(|member| node_index.get(member.as_str()).copied())
            .collect();
        for pair in members.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            all.join(from, to);
            let (order, align) = match hint.direction {
                AlignmentDirection::Row => (&mut x, &mut y),
                AlignmentDirection::Column => (&mut y, &mut x),
            };
            align.join(from, to);
            order.order(from, to, hint_gap);
        }
    }
    let edges: Vec<_> = chart
        .edges
        .iter()
        .filter_map(|e| {
            Some((
                *node_index.get(e.from.node.as_str())?,
                *node_index.get(e.to.node.as_str())?,
                e,
            ))
        })
        .collect();
    let mut ports = HashMap::new();
    for (from, to, edge) in &edges {
        *ports.entry((*from, edge.from.direction)).or_insert(0usize) += 1;
        *ports.entry((*to, edge.to.direction)).or_insert(0usize) += 1;
    }
    for (from, to, edge) in edges {
        if from == to {
            continue;
        }
        all.join(from, to);
        let left = edge.from.direction;
        let right = edge.to.direction;
        if left == right {
            continue;
        }
        let cross = nodes[from].parent != nodes[to].parent;
        let group_padding = if cross {
            spacing.padding * f64::from(u8::from(edge.from.group) + u8::from(edge.to.group))
        } else {
            0.0
        };
        let gap = spacing.icon + spacing.ideal.max(spacing.separation) + group_padding;
        if left.horizontal() == right.horizontal() {
            let (order, align) = if left.horizontal() {
                (&mut x, &mut y)
            } else {
                (&mut y, &mut x)
            };
            let (left_node, right_node) = ordered(from, to, left);
            order.order(left_node, right_node, gap);
            if ports[&(from, left)] == 1 && ports[&(to, right)] == 1 {
                align.join_if_unordered(from, to);
            } else {
                align.center_between(from, to);
            }
        } else {
            let (from_order, to_order) = if left.horizontal() {
                (&mut x, &mut y)
            } else {
                (&mut y, &mut x)
            };
            let (a, b) = ordered(from, to, left);
            from_order.order(a, b, gap);
            let (a, b) = ordered(to, from, right);
            to_order.order(a, b, gap);
        }
    }
    let x = x.positions();
    let y = y.positions();
    let mut positions: Vec<_> = x.into_iter().zip(y).map(|(x, y)| Point { x, y }).collect();
    let mut components = Vec::<Vec<usize>>::new();
    let mut components_by_parent = HashMap::new();
    for i in 0..n {
        let root = all.root(i);
        let c = *components_by_parent.entry(root).or_insert_with(|| {
            components.push(Vec::new());
            components.len() - 1
        });
        components[c].push(i);
    }
    let columns = (components.len() as f64).sqrt().ceil() as usize;
    let packing_gap = spacing.separation + spacing.padding * 2.0;
    let (mut x, mut y, mut row_height) = (0.0, 0.0, 0.0_f64);
    for (i, members) in components.iter().enumerate() {
        let mut taken = HashMap::new();
        let mut bounds = None;
        for &member in members {
            let point = &mut positions[member];
            // The same port can feed multiple siblings. Reserve separate rows
            // when the constraints leave two icons at the same point.
            while taken
                .insert((point.x.to_bits(), point.y.to_bits()), member)
                .is_some()
            {
                point.y += spacing.icon + spacing.separation;
            }
            bounds = merge(bounds, node_bounds(*point, &nodes[member], spacing.icon));
        }
        let Some(bounds) = bounds else {
            continue;
        };
        if i > 0 && i % columns == 0 {
            x = 0.0;
            y += row_height + packing_gap;
            row_height = 0.0;
        }
        row_height = row_height.max(bounds.h);
        for &member in members {
            positions[member].x += x - bounds.x;
            positions[member].y += y - bounds.y;
        }
        x += bounds.w + packing_gap;
    }
    let mut content = vec![None; parents.len()];
    for (node, point) in nodes.iter().zip(&positions) {
        if let Some(group) = node.parent {
            content[group] = merge(content[group], node_bounds(*point, node, spacing.icon));
        }
    }
    let mut groups = vec![Rect::around(Point::default(), 0.0, 0.0); parents.len()];
    let empty_group_gap = spacing.padding * 2.0 + spacing.icon;
    let empty_origin = positions.iter().map(|p| p.x).fold(0.0, f64::max) + empty_group_gap;
    let mut empty_count = 0;
    let padding = spacing.padding + 2.5;
    for i in (0..parents.len()).rev() {
        let (header_width, header_height) = group_headers[i];
        let rect = if let Some(content) = content[i] {
            let top = padding.max(header_height + 4.0);
            Rect {
                x: content.x - padding,
                y: content.y - top,
                w: (content.w + padding * 2.0).max(header_width + 8.0),
                h: content.h + top + padding,
            }
        } else {
            let rect = Rect {
                x: empty_origin + empty_count as f64 * empty_group_gap,
                y: 0.0,
                w: spacing.icon.max(header_width + 8.0),
                h: spacing.icon.max(header_height + 8.0),
            };
            empty_count += 1;
            rect
        };
        groups[i] = rect;
        if let Some(parent) = parents[i] {
            content[parent] = merge(content[parent], rect);
        }
    }
    Layout {
        nodes: positions,
        groups,
    }
}

pub(super) fn node_bounds(centre: Point, node: &Node<'_>, icon: f64) -> Rect {
    let w = icon.max(node.title_size.0);
    Rect {
        x: centre.x - w / 2.0,
        y: centre.y - icon / 2.0,
        w,
        h: icon + node.title_size.1,
    }
}

pub(super) fn merge(old: Option<Rect>, other: Rect) -> Option<Rect> {
    Some(match old {
        None => other,
        Some(rect) => {
            let x = rect.x.min(other.x);
            let y = rect.y.min(other.y);
            Rect {
                x,
                y,
                w: (rect.x + rect.w).max(other.x + other.w) - x,
                h: (rect.y + rect.h).max(other.y + other.h) - y,
            }
        }
    })
}

fn ordered(from: usize, to: usize, port: Direction) -> (usize, usize) {
    if matches!(port, Direction::Right | Direction::Bottom) {
        (from, to)
    } else {
        (to, from)
    }
}

struct Union {
    parent: Vec<usize>,
    size: Vec<usize>,
}
impl Union {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            size: vec![1; n],
        }
    }
    fn root(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }
    fn join(&mut self, lhs: usize, rhs: usize) {
        let (mut lhs, mut rhs) = (self.root(lhs), self.root(rhs));
        if lhs == rhs {
            return;
        }
        if self.size[lhs] < self.size[rhs] {
            std::mem::swap(&mut lhs, &mut rhs);
        }
        self.parent[rhs] = lhs;
        self.size[lhs] += self.size[rhs];
    }
}

struct Axis {
    align: Union,
    orders: Vec<(usize, usize, f64)>,
    centres: Vec<(usize, usize)>,
}

impl Axis {
    fn new(n: usize) -> Self {
        Self {
            align: Union::new(n),
            orders: Vec::new(),
            centres: Vec::new(),
        }
    }
    fn join(&mut self, from: usize, to: usize) {
        self.align.join(from, to);
    }
    fn join_if_unordered(&mut self, from: usize, to: usize) {
        let (a, b) = (self.align.root(from), self.align.root(to));
        if a == b {
            return;
        }
        let already_ordered = self.orders.iter().any(|&(from, to, _)| {
            let pair = (self.align.root(from), self.align.root(to));
            pair == (a, b) || pair == (b, a)
        });
        if !already_ordered {
            self.join(a, b);
        }
    }
    fn order(&mut self, before: usize, after: usize, gap: f64) {
        self.orders.push((before, after, gap));
    }
    fn center_between(&mut self, first: usize, second: usize) {
        self.centres.push((first, second));
    }

    fn positions(mut self) -> Vec<f64> {
        let n = self.align.parent.len();
        let root: Vec<_> = (0..n).map(|i| self.align.root(i)).collect();
        let mut incoming = vec![0usize; n];
        let mut graph = vec![Vec::<(usize, f64)>::new(); n];
        for (from, to, gap) in self.orders {
            let (from, to) = (root[from], root[to]);
            if from != to {
                graph[from].push((to, gap));
                incoming[to] += 1;
            }
        }
        let mut queue: VecDeque<_> = incoming
            .iter()
            .enumerate()
            .filter_map(|(i, &count)| (count == 0 && i == root[i]).then_some(i))
            .collect();
        let mut visited = vec![false; n];
        let mut values = vec![0.0_f64; n];
        let mut pinned: Vec<_> = (0..n)
            .map(|i| incoming[i] > 0 || !graph[i].is_empty())
            .collect();
        for start in 0..n {
            if queue.is_empty() && !visited[start] && start == root[start] {
                queue.push_back(start);
            }
            while let Some(source) = queue.pop_front() {
                if visited[source] {
                    continue;
                }
                visited[source] = true;
                for &(target, delta) in &graph[source] {
                    if visited[target] {
                        continue;
                    }
                    values[target] = values[target].max(values[source] + delta);
                    incoming[target] -= 1;
                    if incoming[target] == 0 {
                        queue.push_back(target);
                    }
                }
            }
        }
        let mut sum = vec![0.0; n];
        let mut count = vec![0usize; n];
        for (first, second) in self.centres {
            let (a, b) = (root[first], root[second]);
            for (from, to) in [(a, b), (b, a)] {
                if !pinned[from] && pinned[to] {
                    sum[from] += values[to];
                    count[from] += 1;
                }
            }
        }
        for (i, &count) in count.iter().enumerate() {
            if count > 0 {
                values[i] = sum[i] / count as f64;
                pinned[i] = true;
            }
        }
        root.into_iter().map(|r| values[r]).collect()
    }
}
