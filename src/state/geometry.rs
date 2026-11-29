use std::collections::HashMap;

use super::{Node, NoteSide, State, StateKind};
use crate::elk::{self, End, GEdge, GNode, Graph, Rect, Spacing};
use crate::flowchart::Direction;
use crate::layout::Point;

#[derive(Default)]
pub(super) struct Placement {
    pub body: Option<Rect>,
    pub notes: Vec<Rect>,
    pub direction: Direction,
}

pub(super) struct Drawing {
    pub nodes: Vec<Placement>,
    pub lines: Vec<Option<Vec<Point>>>,
    pub labels: Vec<Option<Rect>>,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone)]
pub(super) struct Text {
    pub lines: Vec<String>,
    pub width: f64,
    pub height: f64,
}

pub(super) struct NodeText {
    pub title: Text,
    pub description: Text,
    pub notes: Vec<Text>,
}

pub(super) struct LayoutSettings {
    pub node_spacing: f64,
    pub rank_spacing: f64,
    pub note_gap: f64,
    pub note_width: f64,
    pub padding: f64,
    pub min_width: f64,
}

pub(super) fn draw(
    chart: &State,
    text: &[NodeText],
    labels: &[Text],
    settings: LayoutSettings,
) -> Drawing {
    let n = chart.nodes.len();
    let parent_of: Vec<_> = chart
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let original = node.parent.filter(|&p| p < n && p != i);
            // Public models may have been edited after parsing.
            let mut cursor = original;
            for _ in 0..128 {
                let Some(p) = cursor else {
                    return original;
                };
                if p == i {
                    return None;
                }
                cursor = chart.nodes[p].parent.filter(|&a| a < n);
            }
            None
        })
        .collect();
    let mut children = vec![Vec::new(); n + 1];
    for (i, &parent) in parent_of.iter().enumerate() {
        children[parent.unwrap_or(n)].push(i);
    }
    let direct_child = |mut node: usize, parent: Option<usize>| {
        while parent_of[node] != parent {
            node = parent_of[node]?;
        }
        Some(node)
    };
    let mut edges_by_scope = vec![Vec::new(); n + 1];
    let mut projected = vec![None; chart.transitions.len()];
    for (i, edge) in chart.transitions.iter().enumerate() {
        if edge.from >= n || edge.to >= n {
            continue;
        }
        let mut location = parent_of[edge.from];
        loop {
            if let (Some(from), Some(to)) = (
                direct_child(edge.from, location),
                direct_child(edge.to, location),
            ) {
                edges_by_scope[location.unwrap_or(n)].push((i, from, to));
                projected[i] = Some((from, to));
                break;
            }
            let Some(parent) = location else {
                break;
            };
            location = parent_of[parent];
        }
    }
    let mut layout = Builder {
        chart,
        text,
        labels,
        children,
        edges_by_scope,
        settings,
    };
    let root = layout.scope(n, chart.direction);
    let mut drawing = Drawing {
        nodes: (0..n).map(|_| Placement::default()).collect(),
        lines: vec![None; labels.len()],
        labels: vec![None; labels.len()],
        width: root.width,
        height: root.height,
    };
    root.place(Point::default(), &mut drawing);
    for ((edge, endpoints), route) in chart
        .transitions
        .iter()
        .zip(projected)
        .zip(&mut drawing.lines)
    {
        let (Some((from, to)), Some(route)) = (endpoints, route) else {
            continue;
        };
        if from != edge.from {
            route.reverse();
            extend_endpoint(
                route,
                from,
                edge.from,
                &parent_of,
                &layout.children,
                &drawing.nodes,
            );
            route.reverse();
        }
        if to != edge.to {
            extend_endpoint(
                route,
                to,
                edge.to,
                &parent_of,
                &layout.children,
                &drawing.nodes,
            );
        }
    }
    drawing
}

fn extend_endpoint(
    route: &mut Vec<Point>,
    scope: usize,
    endpoint: usize,
    parents: &[Option<usize>],
    children: &[Vec<usize>],
    nodes: &[Placement],
) {
    let mut lineage = Vec::new();
    let mut node = endpoint;
    while node != scope {
        let (Some(parent), Some(body)) = (parents[node], nodes[node].body) else {
            return;
        };
        lineage.push((parent, node, body));
        node = parent;
    }
    for (parent, id, child) in lineage.into_iter().rev() {
        let (Some(&port), Some(outer)) = (route.last(), nodes[parent].body) else {
            return;
        };
        let offset_x = (port.x - outer.center().x).abs();
        let offset_y = (port.y - outer.center().y).abs();
        let horizontal = offset_x * outer.h >= offset_y * outer.w;
        let axes = |x, y| if horizontal { (x, y) } else { (y, x) };
        let (u, v) = axes(port.x, port.y);
        let (outer_u, outer_v) = axes(outer.x, outer.y);
        let (outer_w, outer_h) = axes(outer.w, outer.h);
        let (child_u, child_v) = axes(child.x, child.y);
        let (child_w, child_h) = axes(child.w, child.h);
        let (center_u, center_v) = (child_u + child_w / 2.0, child_v + child_h / 2.0);
        let near = u <= outer_u + outer_w / 2.0;
        let close_side = v <= outer_v + outer_h / 2.0;
        let end_u = if near { child_u } else { child_u + child_w };
        let lane_u = outer_u + if near { 8.0 } else { outer_w - 8.0 };
        let blocked = children[parent].iter().filter(|&&i| i != id).any(|&i| {
            nodes[i].body.is_some_and(|r| {
                let (min_u, min_v) = axes(r.x, r.y);
                let (w, h) = axes(r.w, r.h);
                center_v > min_v
                    && center_v < min_v + h
                    && min_u < end_u.max(lane_u)
                    && min_u + w > end_u.min(lane_u)
            })
        });
        let mut push = |u, v| {
            let (x, y) = axes(u, v);
            let point = Point { x, y };
            if route
                .last()
                .is_some_and(|&last| elk::dist(last, point) > 1e-6)
            {
                route.push(point);
            }
        };
        push(lane_u, v);
        if blocked {
            // Follow the parent padding when a sibling blocks a direct approach.
            let lane_v = outer_v + if close_side { 8.0 } else { outer_h - 8.0 };
            let end_v = if close_side {
                child_v
            } else {
                child_v + child_h
            };
            push(lane_u, lane_v);
            push(center_u, lane_v);
            push(center_u, end_v);
        } else {
            push(lane_u, center_v);
            push(end_u, center_v);
        }
    }
}

struct Builder<'a> {
    chart: &'a State,
    text: &'a [NodeText],
    labels: &'a [Text],
    children: Vec<Vec<usize>>,
    edges_by_scope: Vec<Vec<(usize, usize, usize)>>,
    settings: LayoutSettings,
}

struct Local {
    id: usize,
    w: f64,
    h: f64,
    left: f64,
    right: f64,
    child: Option<Scope>,
    rect: Rect,
    notes: Vec<Rect>,
}

struct Scope {
    nodes: Vec<Local>,
    edges: Vec<(usize, Vec<Point>, Option<Rect>)>,
    width: f64,
    height: f64,
    dir: Direction,
    padding: f64,
}

impl<'a> Builder<'a> {
    fn scope(&mut self, parent: usize, dir: Direction) -> Scope {
        let children = self.children[parent].clone();
        let local_edges = std::mem::take(&mut self.edges_by_scope[parent]);
        let group_padding = 24.0;
        let note_padding = 15.0;
        let min_note_width = self.settings.note_width;
        let note_width = |text: &Text| min_note_width.max(text.width) + 2.0 * note_padding;
        let mut nodes: Vec<_> = children
            .iter()
            .map(|&id| {
                let node = &self.chart.nodes[id];
                let text = &self.text[id];
                let compound = matches!(node.kind, StateKind::Composite | StateKind::Concurrent);
                let child = compound.then(|| self.scope(id, node.direction));
                let (w, h) = if let Some(child) = &child {
                    let title = if node.kind == StateKind::Composite {
                        text.title.height + 6.0
                    } else {
                        0.0
                    };
                    (
                        child.width.max(text.title.width).max(32.0) + 2.0 * group_padding,
                        child.height.max(14.0) + 2.0 * group_padding + title,
                    )
                } else {
                    dimensions(node, text, dir, &self.settings)
                };
                let note_area = |side| {
                    node.notes
                        .iter()
                        .zip(&text.notes)
                        .filter(|(note, _)| note.side == side)
                        .map(|(_, note)| note_width(note) + self.settings.note_gap)
                        .sum()
                };
                Local {
                    id,
                    w,
                    h,
                    left: note_area(NoteSide::Left),
                    right: note_area(NoteSide::Right),
                    child,
                    rect: Rect::around(Point::default(), w, h),
                    notes: Vec::new(),
                }
            })
            .collect();
        let all_regions = nodes.len() > 1
            && nodes
                .iter()
                .all(|n| self.chart.nodes[n.id].kind == StateKind::Concurrent);
        if all_regions && local_edges.is_empty() {
            let mut width: f64 = 0.0;
            let mut height = 0.0;
            for item in &mut nodes {
                item.rect.x = item.left;
                item.rect.y = height;
                width = width.max(item.left + item.w + item.right);
                height += item.h + 24.0;
            }
            return Scope {
                nodes,
                edges: Vec::new(),
                width,
                height: height - 24.0,
                dir,
                padding: group_padding,
            };
        }
        let index: HashMap<_, _> = children
            .iter()
            .enumerate()
            .map(|(i, &id)| (id, i))
            .collect();
        let graph_nodes: Vec<_> = nodes
            .iter()
            .map(|node| GNode {
                w: node.left + node.w + node.right,
                h: self.text[node.id]
                    .notes
                    .iter()
                    .map(|n| n.height + 2.0 * note_padding)
                    .fold(node.h, f64::max),
                cluster: None,
            })
            .collect();
        let graph_edges: Vec<_> = local_edges
            .iter()
            .map(|&(i, from, to)| {
                let label = &self.labels[i];
                GEdge {
                    from: End::Node(index[&from]),
                    to: End::Node(index[&to]),
                    min_len: 1,
                    label: (label.height > 0.0).then_some((label.width + 5.0, label.height)),
                }
            })
            .collect();
        let extent = |i: usize, w: f64, h: f64, vertical: bool, offset: f64, _: bool| {
            let (vertical_half, across_half) = if vertical {
                (h / 2.0, w / 2.0)
            } else {
                (w / 2.0, h / 2.0)
            };
            let u = (offset.abs() / across_half).min(1.0);
            match self.chart.nodes[nodes[i].id].kind {
                StateKind::Choice => vertical_half * (1.0 - u),
                StateKind::Start | StateKind::End => vertical_half * (1.0 - u * u).sqrt(),
                _ => vertical_half,
            }
        };
        let graph = elk::geometry(&Graph {
            dir,
            nodes: &graph_nodes,
            edges: &graph_edges,
            clusters: &[],
            spacing: Spacing {
                node: self.settings.node_spacing,
                rank: if parent == self.chart.nodes.len() {
                    self.settings.rank_spacing
                } else {
                    self.settings.rank_spacing.min(24.0)
                },
                edge: 20.0,
                cluster_padding: 0.0,
                title_gap: 0.0,
                margin: 0.0,
            },
            extent: &extent,
        });
        let (x0, y0, x1, y1) = graph.bounds;
        let offset = Point { x: -x0, y: -y0 };
        for (item, cell) in nodes.iter_mut().zip(&graph.node_rects) {
            let cell = shift_rect(*cell, offset);
            item.rect.x = cell.x + item.left;
            item.rect.y = cell.y + (cell.h - item.h) / 2.0;
            let mut near_left = item.rect.x;
            let mut near_right = item.rect.x + item.w;
            for (note, text) in self.chart.nodes[item.id]
                .notes
                .iter()
                .zip(&self.text[item.id].notes)
            {
                let w = note_width(text);
                let h = text.height + 2.0 * note_padding;
                let x = if note.side == NoteSide::Left {
                    near_left -= w + self.settings.note_gap;
                    near_left
                } else {
                    let x = near_right + self.settings.note_gap;
                    near_right = x + w;
                    x
                };
                item.notes.push(Rect {
                    x,
                    y: item.rect.y + (item.rect.h - h) / 2.0,
                    w,
                    h,
                });
            }
        }
        let edges = local_edges
            .into_iter()
            .zip(graph.polylines)
            .zip(graph.label_rects)
            .filter_map(|(((id, from, to), points), label)| {
                let mut points: Vec<_> = points?.into_iter().map(|p| shift(p, offset)).collect();
                if points.len() >= 2 {
                    let last = points.len() - 1;
                    let a = &nodes[index[&from]];
                    let b = &nodes[index[&to]];
                    if !a.notes.is_empty() {
                        points[0] = intersect(a.rect, points[1]);
                    }
                    if !b.notes.is_empty() {
                        points[last] = intersect(b.rect, points[last - 1]);
                    }
                }
                Some((id, points, label.map(|r| shift_rect(r, offset))))
            })
            .collect();
        Scope {
            nodes,
            edges,
            width: (x1 - x0).max(0.0),
            height: (y1 - y0).max(0.0),
            dir,
            padding: group_padding,
        }
    }
}

impl Scope {
    fn place(self, offset: Point, drawing: &mut Drawing) {
        for (id, points, label) in self.edges {
            drawing.lines[id] = Some(points.into_iter().map(|p| shift(p, offset)).collect());
            drawing.labels[id] = label.map(|r| shift_rect(r, offset));
        }
        for item in self.nodes {
            let body = shift_rect(item.rect, offset);
            if let Some(child) = item.child {
                let left = if child.nodes.iter().all(|n| n.child.is_some()) {
                    self.padding
                } else {
                    (body.w - child.width) / 2.0
                };
                let start = Point {
                    x: body.x + left,
                    y: body.y + body.h - self.padding - child.height,
                };
                child.place(start, drawing);
            }
            drawing.nodes[item.id] = Placement {
                body: Some(body),
                notes: item
                    .notes
                    .into_iter()
                    .map(|r| shift_rect(r, offset))
                    .collect(),
                direction: self.dir,
            };
        }
    }
}

fn shift(p: Point, offset: Point) -> Point {
    Point {
        x: p.x + offset.x,
        y: p.y + offset.y,
    }
}
fn shift_rect(r: Rect, offset: Point) -> Rect {
    Rect {
        x: r.x + offset.x,
        y: r.y + offset.y,
        ..r
    }
}

fn intersect(r: Rect, toward: Point) -> Point {
    let center = r.center();
    let dx = toward.x - center.x;
    let dy = toward.y - center.y;
    let scale = (dx.abs() / (r.w / 2.0)).max(dy.abs() / (r.h / 2.0));
    if scale == 0.0 {
        center
    } else {
        Point {
            x: center.x + dx / scale,
            y: center.y + dy / scale,
        }
    }
}

fn dimensions(
    node: &Node,
    text: &NodeText,
    direction: Direction,
    settings: &LayoutSettings,
) -> (f64, f64) {
    match node.kind {
        StateKind::Start | StateKind::End => (14.0, 14.0),
        StateKind::Choice => (28.0, 28.0),
        StateKind::Fork | StateKind::Join if direction.is_horizontal() => (10.0, 70.0),
        StateKind::Fork | StateKind::Join => (70.0, 10.0),
        _ if !text.description.lines.is_empty() => (
            text.title.width.max(text.description.width) + settings.padding,
            text.title.height + text.description.height + 17.0,
        ),
        _ => (
            text.title.width.max(settings.min_width) + 2.0 * settings.padding,
            text.title.height + 2.0 * settings.padding,
        ),
    }
}
