//! Lane bands over the shared flowchart graph geometry.

use crate::config::{DiagramConfig, Value};
use crate::elk::{self, End, Geometry, Graph, Rect};
use crate::flowchart::{EdgeEnd, Flowchart, Subgraph};
use crate::layout::Point;
use crate::svg::num;
use std::fmt::Write;

pub(crate) fn finalize_chart(chart: &mut Flowchart, lost_members: &[bool]) {
    let count = chart.subgraphs.len();
    let top: Vec<_> = (0..count)
        .map(|index| {
            elk::cluster_ancestors(count, Some(index), |i| chart.subgraphs[i].parent)
                .last()
                .unwrap_or(index)
        })
        .collect();
    let mut populated = vec![false; count];
    for parent in chart.subgraphs.iter().filter_map(|group| group.parent) {
        populated[top[parent]] = true;
    }
    for node in &chart.nodes {
        if let Some(lane) = node.subgraph {
            populated[top[lane]] = true;
        }
    }
    for edge in &chart.edges {
        for end in [edge.from, edge.to] {
            if let EdgeEnd::Subgraph(lane) = end {
                populated[top[lane]] = true;
            }
        }
    }
    if (0..count).any(|i| top[i] == i && lost_members[i] && !populated[i]) {
        let mut remap = vec![None; count];
        let mut kept = Vec::new();
        for (index, subgraph) in std::mem::take(&mut chart.subgraphs).into_iter().enumerate() {
            let lane = top[index];
            if populated[lane] || !lost_members[lane] {
                remap[index] = Some(kept.len());
                kept.push(subgraph);
            }
        }
        for group in &mut kept {
            group.parent = group.parent.and_then(|i| remap[i]);
        }
        for node in &mut chart.nodes {
            node.subgraph = node.subgraph.and_then(|i| remap[i]);
        }
        for edge in &mut chart.edges {
            for end in [&mut edge.from, &mut edge.to] {
                if let EdgeEnd::Subgraph(i) = end {
                    *i = remap[*i].expect("referenced swimlanes are retained");
                }
            }
        }
        chart.subgraphs = kept;
    }
}

pub(crate) fn render(chart: &Flowchart, options: &crate::RenderOptions) -> String {
    if chart.nodes.iter().all(|node| node.subgraph.is_some()) {
        return super::neo::render(chart, options);
    }
    // Mermaid synthesizes the implicit lane during layout, after parsing.
    let mut chart = chart.clone();
    let mut id = "__swimlane_default__".to_owned();
    while chart.nodes.iter().any(|node| node.id == id)
        || chart.subgraphs.iter().any(|group| group.id == id)
    {
        id.push('_');
    }
    let index = chart.subgraphs.len();
    chart.subgraphs.push(Subgraph {
        id,
        ..Subgraph::default()
    });
    for node in &mut chart.nodes {
        node.subgraph.get_or_insert(index);
    }
    super::neo::render(&chart, options)
}

/// The extra space before each lane's content along the flow direction.
pub(crate) fn band(horizontal: bool, title_height: f64) -> f64 {
    title_height.max(16.0) + if horizontal { 8.0 } else { 2.0 }
}

pub(crate) fn geometry(graph: &Graph<'_>, config: &DiagramConfig) -> Geometry {
    let horizontal = graph.dir.is_horizontal();
    let top = |cluster: Option<usize>| {
        elk::cluster_ancestors(graph.clusters.len(), cluster, |index| {
            graph.clusters[index].parent
        })
        .last()
    };
    let lanes: Vec<_> = graph
        .clusters
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.parent.is_none().then_some(i))
        .collect();
    if lanes.is_empty() {
        return elk::geometry(graph);
    }
    let node_lane: Vec<_> = graph.nodes.iter().map(|node| top(node.cluster)).collect();
    let cluster_lane: Vec<_> = (0..graph.clusters.len()).map(|i| top(Some(i))).collect();
    let end_lane = |end| match end {
        End::Node(i) => node_lane.get(i).copied().flatten(),
        End::Cluster(i) => cluster_lane.get(i).copied().flatten(),
    };
    let flag = |key, default| {
        config
            .lookup("swimlane", key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    };
    let ignore = flag("ignoreCrossLaneEdges", true);
    let internal: Vec<_> = graph
        .edges
        .iter()
        .enumerate()
        .filter_map(|(i, e)| (!ignore || end_lane(e.from) == end_lane(e.to)).then_some(i))
        .collect();
    let layout_edges: Vec<_> = internal.iter().map(|&i| graph.edges[i]).collect();
    let mut geo = elk::geometry(&Graph {
        edges: &layout_edges,
        ..*graph
    });
    let mut order = lanes.clone();
    if flag("automaticLaneOrdering", false) {
        let mut connections = vec![(0.0_f64, 0.0_f64); graph.clusters.len()];
        let lane_order: Vec<_> = (0..graph.clusters.len())
            .map(|i| lanes.iter().position(|&j| i == j).unwrap_or(0))
            .collect();
        for e in graph.edges {
            if let Some((a, b)) = end_lane(e.from).zip(end_lane(e.to)) {
                if a != b {
                    connections[a].0 += lane_order[b] as f64;
                    connections[a].1 += 1.0;
                    connections[b].0 += lane_order[a] as f64;
                    connections[b].1 += 1.0;
                }
            }
        }
        order.sort_by(|&a, &b| {
            let rank = |i: usize| {
                if connections[i].1 > 0.0 {
                    connections[i].0 / connections[i].1
                } else {
                    lane_order[i] as f64
                }
            };
            rank(a).total_cmp(&rank(b))
        });
    }
    let pad = graph.spacing.cluster_padding.max(10.0);
    let mut starts = vec![0.0; graph.clusters.len()];
    let mut widths = vec![0.0; graph.clusters.len()];
    let mut offsets = vec![0.0; graph.clusters.len()];
    let mut cursor = 0.0;
    for &lane in &order {
        let mut rects = geo
            .node_rects
            .iter()
            .enumerate()
            .filter_map(|(i, rect)| (node_lane[i] == Some(lane)).then_some(*rect))
            .chain(
                geo.cluster_rects
                    .iter()
                    .enumerate()
                    .filter_map(|(i, rect)| {
                        (i != lane && cluster_lane[i] == Some(lane))
                            .then_some(*rect)
                            .flatten()
                    }),
            );
        let (mut lower, mut upper) = rects
            .next()
            .map_or((0.0, 0.0), |rect| secondary(rect, horizontal));
        for rect in rects {
            let (lo, hi) = secondary(rect, horizontal);
            lower = lower.min(lo);
            upper = upper.max(hi);
        }
        let label = graph.clusters[lane].title.0;
        let width = (upper - lower + 2.0 * pad).max(label + 2.0 * pad).max(58.0);
        starts[lane] = cursor;
        widths[lane] = width;
        offsets[lane] = cursor + (width - (upper - lower)) / 2.0 - lower;
        cursor += width;
    }
    let loose = geo
        .node_rects
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            node_lane[i]
                .is_none()
                .then_some(secondary(*r, horizontal).0)
        })
        .fold(f64::INFINITY, f64::min);
    let root_offset = if loose.is_finite() {
        cursor + pad - loose
    } else {
        0.0
    };
    let offset = |lane: Option<usize>| lane.map_or(root_offset, |i| offsets[i]);
    for (index, rect) in geo.node_rects.iter_mut().enumerate() {
        shift_rect(rect, offset(node_lane[index]), horizontal);
    }
    for (index, rect) in geo.cluster_rects.iter_mut().enumerate() {
        if let Some(rect) = rect.as_mut() {
            shift_rect(rect, offset(cluster_lane[index]), horizontal);
        }
    }
    let title_width = lanes
        .iter()
        .map(|&i| band(horizontal, graph.clusters[i].title.1))
        .fold(0.0, f64::max);
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for rect in
        geo.node_rects
            .iter()
            .copied()
            .chain(
                geo.cluster_rects
                    .iter()
                    .enumerate()
                    .filter_map(|(i, rect)| {
                        graph.clusters[i]
                            .parent
                            .is_some()
                            .then_some(*rect)
                            .flatten()
                    }),
            )
    {
        let (lo, hi) = secondary(rect, !horizontal);
        low = low.min(lo);
        high = high.max(hi);
    }
    if !low.is_finite() {
        low = 0.0;
        high = 70.0;
    }
    low -= pad + title_width;
    high += pad;
    for &lane in &lanes {
        let start = starts[lane];
        let width = widths[lane];
        geo.cluster_rects[lane] = Some(if horizontal {
            Rect {
                x: low,
                y: start,
                w: high - low,
                h: width,
            }
        } else {
            Rect {
                x: start,
                y: low,
                w: width,
                h: high - low,
            }
        });
    }
    let mut old = vec![None; graph.edges.len()];
    for (index, &original) in internal.iter().enumerate() {
        old[original] = Some(index);
    }
    let edge_box = |end: End| match end {
        End::Node(i) => geo.node_rects.get(i).copied(),
        End::Cluster(i) => geo.cluster_rects.get(i).copied().flatten(),
    };
    let mut polylines = Vec::with_capacity(graph.edges.len());
    let mut labels = Vec::with_capacity(graph.edges.len());
    for (index, edge) in graph.edges.iter().enumerate() {
        let from_lane = end_lane(edge.from);
        let to_lane = end_lane(edge.to);
        let between_bands = from_lane != to_lane;
        let own_lane_box = matches!(edge.from,End::Cluster(i) if graph.clusters.get(i).is_some_and(|c|c.parent.is_none()))
            || matches!(edge.to,End::Cluster(i) if graph.clusters.get(i).is_some_and(|c|c.parent.is_none()));
        if !between_bands && !own_lane_box {
            if let Some((line, label)) = old[index].and_then(|i| {
                geo.polylines[i]
                    .as_ref()
                    .map(|line| (line, geo.label_rects[i]))
            }) {
                let off = offset(from_lane);
                polylines.push(Some(
                    line.iter().map(|p| shift(*p, off, horizontal)).collect(),
                ));
                labels.push(label.map(|mut rect| {
                    shift_rect(&mut rect, off, horizontal);
                    rect
                }));
                continue;
            }
        }
        let Some((from, to)) = edge_box(edge.from).zip(edge_box(edge.to)) else {
            polylines.push(None);
            labels.push(None);
            continue;
        };
        let by_side = between_bands
            && ((primary(to.center(), horizontal) - primary(from.center(), horizontal)).abs()
                < 40.0);
        let travel_along_x = horizontal != by_side;
        let direction_positive =
            primary(to.center(), travel_along_x) >= primary(from.center(), travel_along_x);
        let port = |end, rect: Rect, positive: bool| {
            let center = rect.center();
            let extent = match end {
                End::Node(i) => (graph.extent)(i, rect.w, rect.h, !travel_along_x, 0.0, positive),
                End::Cluster(_) => {
                    if travel_along_x {
                        rect.w / 2.0
                    } else {
                        rect.h / 2.0
                    }
                }
            };
            shift(
                center,
                if positive { extent } else { -extent },
                !travel_along_x,
            )
        };
        let a = port(edge.from, from, direction_positive);
        let b = port(edge.to, to, !direction_positive);
        let m = (primary(a, travel_along_x) + primary(b, travel_along_x)) / 2.0;
        let d = |p| {
            if travel_along_x {
                Point { x: m, y: p }
            } else {
                Point { x: p, y: m }
            }
        };
        let mid_a = d(primary(a, !travel_along_x));
        let mid_b = d(primary(b, !travel_along_x));
        let mut line = vec![a, mid_a, mid_b, b];
        line.dedup_by(|a, b| (a.x - b.x).abs() < 1e-8 && (a.y - b.y).abs() < 1e-8);
        if line.len() == 1 {
            line.push(b);
        }
        let middle = Point {
            x: (mid_a.x + mid_b.x) / 2.0,
            y: (mid_a.y + mid_b.y) / 2.0,
        };
        polylines.push(Some(line));
        labels.push(edge.label.map(|(w, h)| Rect::around(middle, w, h)));
    }
    geo.polylines = polylines;
    geo.label_rects = labels;
    geo.bounds = bounds(&geo);
    geo
}

fn primary(point: Point, horizontal: bool) -> f64 {
    if horizontal {
        point.x
    } else {
        point.y
    }
}
fn secondary(rect: Rect, horizontal: bool) -> (f64, f64) {
    if horizontal {
        (rect.y, rect.y + rect.h)
    } else {
        (rect.x, rect.x + rect.w)
    }
}
fn shift(point: Point, amount: f64, horizontal: bool) -> Point {
    if horizontal {
        Point {
            x: point.x,
            y: point.y + amount,
        }
    } else {
        Point {
            x: point.x + amount,
            y: point.y,
        }
    }
}
fn shift_rect(rect: &mut Rect, amount: f64, horizontal: bool) {
    if horizontal {
        rect.y += amount;
    } else {
        rect.x += amount;
    }
}
fn bounds(geo: &Geometry) -> (f64, f64, f64, f64) {
    geo.node_rects
        .iter()
        .copied()
        .chain(geo.cluster_rects.iter().flatten().copied())
        .chain(geo.label_rects.iter().flatten().copied())
        .chain(geo.polylines.iter().flatten().flatten().map(|p| Rect {
            x: p.x,
            y: p.y,
            w: 0.0,
            h: 0.0,
        }))
        .fold(
            (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ),
            |(x0, y0, x1, y1), r| {
                (
                    x0.min(r.x),
                    y0.min(r.y),
                    x1.max(r.x + r.w),
                    y1.max(r.y + r.h),
                )
            },
        )
}

/// Inserts hops where a straight segment crosses a previously drawn edge.
pub(crate) fn hopped_path(
    points: &[Point],
    earlier: &[Option<Vec<Point>>],
    gap: bool,
) -> Option<String> {
    let mut d = format!("M{},{}", num(points[0].x), num(points[0].y));
    let mut has_crossing = false;
    let size = 4.0;
    for segment in points.windows(2) {
        let (a, b) = (segment[0], segment[1]);
        let horizontal = (a.y - b.y).abs() < 1e-7;
        let vertical = (a.x - b.x).abs() < 1e-7;
        let start = primary(a, horizontal);
        let end = primary(b, horizontal);
        let offset = primary(a, !horizontal);
        let mut hits = Vec::<f64>::new();
        if horizontal || vertical {
            for other in earlier.iter().flatten() {
                for pair in other.windows(2) {
                    let (x, y) = (pair[0], pair[1]);
                    let crossing = primary(x, horizontal);
                    let lo = primary(x, !horizontal);
                    let hi = primary(y, !horizontal);
                    if (crossing - primary(y, horizontal)).abs() < 1e-7
                        && offset > lo.min(hi) + 1.0
                        && offset < lo.max(hi) - 1.0
                        && crossing > start.min(end) + 2.0 * size
                        && crossing < start.max(end) - 2.0 * size
                    {
                        hits.push(crossing);
                    }
                }
            }
        }
        let forward = end > start;
        hits.sort_by(|a, b| {
            if forward {
                a.total_cmp(b)
            } else {
                b.total_cmp(a)
            }
        });
        hits.dedup_by(|a, b| (*a - *b).abs() < 2.0 * size);
        let point = |(v, o)| {
            if horizontal {
                format!("{},{}", num(v), num(o))
            } else {
                format!("{},{}", num(o), num(v))
            }
        };
        let signed = if forward { size } else { -size };
        for cross in hits {
            has_crossing = true;
            let left = point((cross - signed, offset));
            let right = point((cross + signed, offset));
            let _ = write!(d, "L{left}");
            if gap {
                let _ = write!(d, "M{right}");
            } else {
                let _ = write!(d, "Q{} {right}", point((cross, offset - 2.0 * size)));
            }
        }
        let _ = write!(d, "L{},{}", num(b.x), num(b.y));
    }
    has_crossing.then_some(d)
}
