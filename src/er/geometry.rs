use super::Direction;
use crate::elk::{self, End, GEdge, GNode, Geometry, Graph, Rect};
use crate::layout::Point;

struct Projection {
    edge: usize,
    from: usize,
    to: usize,
}

pub(super) fn layout(graph: &Graph<'_>, group_dirs: &[Option<Direction>]) -> Geometry {
    if !group_dirs.iter().flatten().any(|&dir| dir != graph.dir) {
        return elk::geometry(graph);
    }

    let n = graph.nodes.len();
    let root = n + graph.clusters.len();
    let mut owners = vec![root; root + 1];
    for (i, node) in graph.nodes.iter().enumerate() {
        owners[i] = node.cluster.map_or(root, |owner| n + owner);
    }
    for (i, group) in graph.clusters.iter().enumerate() {
        owners[n + i] = group.parent.map_or(root, |owner| n + owner);
    }
    let mut children = vec![Vec::new(); root + 1];
    let mut local_index = vec![0; root];
    for (i, &owner) in owners[..root].iter().enumerate() {
        local_index[i] = children[owner].len();
        children[owner].push(i);
    }

    // Visit parents before children to inherit direction, then lay out from
    // the leaves upward so each parent knows its children's outer sizes.
    let mut directions = vec![graph.dir; root + 1];
    let mut depths = vec![0; root + 1];
    let mut scopes = vec![root];
    let mut pos = 0;
    while let Some(&scope) = scopes.get(pos) {
        pos += 1;
        for &child in &children[scope] {
            if child >= n {
                directions[child] = group_dirs[child - n].unwrap_or(directions[scope]);
                depths[child] = depths[scope] + 1;
                scopes.push(child);
            }
        }
    }
    if scopes.len() != graph.clusters.len() + 1 {
        return elk::geometry(graph);
    }

    let id = |end| match end {
        End::Node(i) => i,
        End::Cluster(i) => n + i,
    };
    let project = |mut endpoint: usize, scope| {
        while owners[endpoint] != scope {
            endpoint = owners[endpoint];
        }
        endpoint
    };
    let mut edges_by_scope = (0..=root).map(|_| Vec::new()).collect::<Vec<_>>();
    for (edge, relation) in graph.edges.iter().enumerate() {
        let (from, to) = (id(relation.from), id(relation.to));
        let (mut a, mut b) = (owners[from], owners[to]);
        while a != b {
            if depths[a] >= depths[b] {
                a = owners[a];
            } else {
                b = owners[b];
            }
        }
        edges_by_scope[a].push(Projection {
            edge,
            from: project(from, a),
            to: project(to, a),
        });
    }

    let padding = graph.spacing.cluster_padding;
    let title_room = |group: usize| {
        let h = graph.clusters[group - n].title.1;
        if h > 0.0 {
            h + graph.spacing.title_gap
        } else {
            0.0
        }
    };
    let mut sizes: Vec<_> = graph.nodes.iter().map(|node| (node.w, node.h)).collect();
    sizes.resize(root, (0.0, 0.0));
    let mut layouts = (0..=root).map(|_| None).collect::<Vec<_>>();
    for &scope in scopes.iter().rev() {
        let nodes: Vec<_> = children[scope]
            .iter()
            .map(|&i| GNode {
                w: sizes[i].0,
                h: sizes[i].1,
                cluster: None,
            })
            .collect();
        let edges: Vec<_> = edges_by_scope[scope]
            .iter()
            .map(|e| GEdge {
                from: End::Node(local_index[e.from]),
                to: End::Node(local_index[e.to]),
                ..graph.edges[e.edge]
            })
            .collect();
        let extent = |local, w, h, vertical, offset, positive| {
            let global = children[scope][local];
            if global < n {
                (graph.extent)(global, w, h, vertical, offset, positive)
            } else if vertical {
                h / 2.0
            } else {
                w / 2.0
            }
        };
        let layout = elk::geometry(&Graph {
            dir: directions[scope],
            nodes: &nodes,
            edges: &edges,
            clusters: &[],
            spacing: crate::elk::Spacing {
                margin: if scope == root {
                    graph.spacing.margin
                } else {
                    0.0
                },
                ..graph.spacing
            },
            extent: &extent,
        });
        if scope != root {
            let (x0, y0, x1, y1) = layout.bounds;
            let (title_w, _) = graph.clusters[scope - n].title;
            sizes[scope] = (
                (x1 - x0).max(title_w) + padding * 2.0,
                (y1 - y0) + padding * 2.0 + title_room(scope),
            );
        }
        layouts[scope] = Some(layout);
    }

    let mut frames = vec![Rect::around(Point::default(), 0.0, 0.0); root];
    let mut label_rects = vec![None; graph.edges.len()];
    let mut polylines: Vec<Option<Vec<Point>>> = vec![None; graph.edges.len()];
    let mut bounds = (0.0, 0.0, 0.0, 0.0);
    for scope in scopes {
        let layout = layouts[scope].take().expect("every scope has a layout");
        let offset = if scope == root {
            bounds = layout.bounds;
            Point::default()
        } else {
            let frame = frames[scope];
            let (x0, y0, x1, _) = layout.bounds;
            Point {
                x: frame.center().x - (x0 + x1) / 2.0,
                y: frame.y + padding + title_room(scope) - y0,
            }
        };
        let point = |p: Point| Point {
            x: p.x + offset.x,
            y: p.y + offset.y,
        };
        let rect = |r: Rect| Rect {
            x: r.x + offset.x,
            y: r.y + offset.y,
            ..r
        };
        for (&i, frame) in children[scope].iter().zip(layout.node_rects) {
            frames[i] = rect(frame);
        }
        for ((projection, label), line) in edges_by_scope[scope]
            .iter()
            .zip(layout.label_rects)
            .zip(layout.polylines)
        {
            label_rects[projection.edge] = label.map(rect);
            polylines[projection.edge] = line.map(|points| points.into_iter().map(point).collect());
        }
    }

    let extend = |route: &mut Vec<Point>, start: usize, actual: usize| {
        let mut lineage = Vec::new();
        let mut child = actual;
        while child != start {
            lineage.push(child);
            child = owners[child];
        }
        for child in lineage.into_iter().rev() {
            let parent = owners[child];
            let siblings = children[parent]
                .iter()
                .filter(|&&i| i != child)
                .map(|&i| frames[i]);
            if let Some(&port) = route.last() {
                elk::route_to_child(route, port, frames[parent], frames[child], siblings);
            }
        }
    };
    for projection in edges_by_scope.into_iter().flatten() {
        if let Some(route) = &mut polylines[projection.edge] {
            let edge = graph.edges[projection.edge];
            if projection.from != id(edge.from) {
                route.reverse();
                extend(route, projection.from, id(edge.from));
                route.reverse();
            }
            extend(route, projection.to, id(edge.to));
        }
    }

    let cluster_rects = frames.split_off(n).into_iter().map(Some).collect();
    Geometry {
        node_rects: frames,
        cluster_rects,
        label_rects,
        polylines,
        bounds,
    }
}
