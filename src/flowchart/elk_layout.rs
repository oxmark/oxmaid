//! Flowchart layout with Mermaid's ELK integration: the `LayoutData` that
//! `flowDb.getData()` and `flowRenderer-v3-unified.ts` hand
//! `rendering-util/render.ts`, laid out with [`crate::elk::mermaid::layout`].

use crate::browser_math::BrowserMath;
use std::collections::HashMap;

use super::neo::{Label, Shape, NODE_WRAP};
use super::{Arrow, Direction, Flowchart, NodeShape, Stroke};
use crate::dagre::mermaid::{DagreItem, DagreRoot};
use crate::elk::mermaid::{self, intersect, ElkConfig, LayoutData, OptValue, Outline, Size, P};
use crate::layout::Point;

/// The ELK algorithm Mermaid lays the flowchart out with, or `None` when it
/// uses another layout (`dagre`, `swimlane`, ...).
pub(crate) fn elk_algorithm(fc: &Flowchart) -> Option<&'static str> {
    match fc.config.layout.as_deref() {
        None | Some("elk") | Some("elk.layered") => Some("elk.layered"),
        Some("elk.box") => Some("elk.box"),
        Some("elk.rectpacking") => Some("elk.rectpacking"),
        _ => None,
    }
}

/// Where ELK put everything, by flowchart index.
pub(crate) struct Placement {
    /// Node centers.
    pub nodes: Vec<Option<Point>>,
    /// Subgraph frames: center, width, height.
    pub clusters: Vec<Option<(Point, f64, f64)>>,
    /// Centers of the subgraphs drawn as collapsed nodes.
    pub collapsed: Vec<Option<Point>>,
    /// dagre layouts: centers of the empty subgraphs drawn as plain nodes
    /// (a group without children is an ordinary dagre node).
    pub group_nodes: Vec<Option<Point>>,
    /// Subgraphs in paint order.
    pub cluster_order: Vec<usize>,
    /// Edge label centers.
    pub labels: Vec<Option<Point>>,
    /// Edge routes, cut at the node outlines.
    pub points: Vec<Option<Vec<Point>>>,
    /// Edge curves (`rounded` or `linear`).
    pub curves: Vec<Option<String>>,
    /// The laid out data, for the line hops.
    pub data: LayoutData,
    /// dagre layouts: the drawn routes, by flowchart edge.
    pub dagre: Option<Vec<Option<crate::dagre::mermaid::DagreEdge>>>,
    /// dagre layouts: the flowchart edges in paint order.
    pub edge_order: Option<Vec<usize>>,
    /// dagre layouts: the `<g class="root">` tree (flowchart indices), and
    /// the offsets of the roots holding each item.
    pub dagre_root: Option<(DagreRoot, Shifts)>,
    /// grid layouts: the drawn path of each edge (`insertEdge`).
    pub grid_paths: Option<Vec<Option<String>>>,
    /// `layered` layouts: the axis-tagged routes, by flowchart edge.
    pub layered: Option<Vec<Option<crate::layered::route_path::RoutedEdge>>>,
    /// A `layered` layout drawn by dagre (`data-layout-fallback="dagre"`).
    pub fallback: bool,
}

/// The translation of the root holding each node, subgraph and edge.
#[derive(Clone, Debug)]
pub(crate) struct Shifts {
    /// By flowchart node, then by subgraph for [`Placement::group_nodes`].
    pub nodes: Vec<Point>,
    pub clusters: Vec<Point>,
    pub edges: Vec<Point>,
}

fn dir_name(d: Direction) -> &'static str {
    match d {
        Direction::TopBottom => "TB",
        Direction::BottomTop => "BT",
        Direction::LeftRight => "LR",
        Direction::RightLeft => "RL",
    }
}

fn arrow_type(a: Arrow) -> &'static str {
    match a {
        Arrow::None => "none",
        Arrow::Point => "arrow_point",
        Arrow::Circle => "arrow_circle",
        Arrow::Cross => "arrow_cross",
    }
}

fn pts(points: &[(f64, f64)]) -> Vec<P> {
    points.iter().map(|&(x, y)| P::new(x, y)).collect()
}

/// `generateCirclePoints`.
fn circle_points(cx: f64, cy: f64, r: f64, n: usize, start: f64, end: f64) -> Vec<P> {
    let (a0, a1) = (
        start * std::f64::consts::PI / 180.0,
        end * std::f64::consts::PI / 180.0,
    );
    let step = (a1 - a0) / (n as f64 - 1.0);
    (0..n)
        .map(|i| {
            let a = a0 + i as f64 * step;
            P::new(-(cx + r * a.browser_cos()), -(cy + r * a.browser_sin()))
        })
        .collect()
}

/// The outline the node's Mermaid shape intersects edges with.
pub(crate) fn outline(kind: NodeShape, label: &Label, shape: &Shape) -> Outline {
    if let Some(o) = super::hand_drawn::outline(kind, label, shape) {
        return o;
    }
    let (lw, lh) = (label.width, label.height);
    let (w, h) = (shape.w, shape.h);
    match kind {
        // `calcIntersect` sizes the diamond from the node's measured width
        // (`getBBox`, in single precision).
        NodeShape::Diamond => Outline::Polygon(intersect::question_points(f64::from(w as f32))),
        NodeShape::Choice => Outline::Polygon(pts(&[
            (0.0, w / 2.0),
            (w / 2.0, 0.0),
            (0.0, -w / 2.0),
            (-w / 2.0, 0.0),
        ])),
        // `filledCircle.ts`: `intersect.circle(node, 7, point)`.
        NodeShape::FilledCircle => Outline::Ellipse { rx: 7.0, ry: 7.0 },
        // `circle.ts` and `doubleCircle.ts` intersect at the radius they
        // draw, not at the half width `getBBox()` gives.
        NodeShape::Circle | NodeShape::DoubleCircle => {
            let inner = (lw * lw + lh * lh).sqrt() / 2.0 + 16.0;
            let r = if kind == NodeShape::DoubleCircle {
                inner + 12.0
            } else {
                inner
            };
            Outline::Ellipse { rx: r, ry: r }
        }
        NodeShape::SmallCircle | NodeShape::FramedCircle => Outline::Ellipse {
            rx: w / 2.0,
            ry: w / 2.0,
        },
        NodeShape::Ellipse => Outline::Ellipse {
            rx: w / 2.0,
            ry: h / 2.0,
        },
        // `anchor.ts`: `intersect.circle(node, 1, point)`.
        NodeShape::Anchor => Outline::Ellipse { rx: 1.0, ry: 1.0 },
        NodeShape::Cylinder | NodeShape::LinedCylinder => {
            let (rx, ry) = intersect::cylinder_radii(w);
            Outline::Cylinder { rx, ry }
        }
        NodeShape::HorizontalCylinder => {
            let (rx, ry) = intersect::tilted_cylinder_radii(h);
            Outline::TiltedCylinder { rx, ry }
        }
        NodeShape::Folder => Outline::Polygon(pts(&super::neo::folder_points(lw, lh))),
        NodeShape::Stadium => {
            let r = h / 2.0;
            let mut p = vec![
                P::new(-w / 2.0 + r, -h / 2.0),
                P::new(w / 2.0 - r, -h / 2.0),
            ];
            p.extend(circle_points(-w / 2.0 + r, 0.0, r, 50, 90.0, 270.0));
            p.push(P::new(w / 2.0 - r, h / 2.0));
            p.extend(circle_points(w / 2.0 - r, 0.0, r, 50, 270.0, 450.0));
            Outline::Polygon(p)
        }
        NodeShape::Subroutine => {
            let iw = w - 16.0;
            Outline::Polygon(pts(&[
                (0.0, 0.0),
                (iw, 0.0),
                (iw, -h),
                (0.0, -h),
                (0.0, 0.0),
                (-8.0, 0.0),
                (iw + 8.0, 0.0),
                (iw + 8.0, -h),
                (-8.0, -h),
                (-8.0, 0.0),
            ]))
        }
        NodeShape::Hexagon => {
            let m = h / 3.5;
            Outline::Polygon(pts(&[
                (m, 0.0),
                (w - m, 0.0),
                (w, -h / 2.0),
                (w - m, -h),
                (m, -h),
                (0.0, -h / 2.0),
            ]))
        }
        NodeShape::Odd => {
            let iw = lw + 42.0;
            let (x, y) = (-iw / 2.0, -h / 2.0);
            let notch = y / 2.0;
            Outline::Polygon(pts(&[
                (x + notch, y),
                (x, 0.0),
                (x + notch, -y),
                (-x, -y),
                (-x, y),
            ]))
        }
        NodeShape::LeanRight | NodeShape::LeanLeft | NodeShape::TrapezoidBottom => {
            let iw = lw + 2.0 * super::neo::NODE_PADDING;
            let k = 3.0 * h / 6.0;
            Outline::Polygon(pts(&match kind {
                NodeShape::LeanRight => [(-k, 0.0), (iw, 0.0), (iw + k, -h), (0.0, -h)],
                NodeShape::LeanLeft => [(0.0, 0.0), (iw + k, 0.0), (iw, -h), (-k, -h)],
                _ => [(-k, 0.0), (iw + k, 0.0), (iw, -h), (0.0, -h)],
            }))
        }
        NodeShape::NotchedRect => Outline::Polygon(pts(&super::neo::card_points(w, h))),
        // `triangle.ts` and `flippedTriangle.ts`: as tall as wide.
        NodeShape::Triangle => Outline::Polygon(pts(&[(0.0, 0.0), (h, 0.0), (h / 2.0, -h)])),
        NodeShape::FlippedTriangle => Outline::Polygon(pts(&[(0.0, -h), (h, -h), (h / 2.0, 0.0)])),
        // `slopedRect.ts`: the box drawn half as tall again.
        NodeShape::SlopedRect => {
            let ih = h / 1.5;
            let (x, y) = (-w / 2.0, -ih / 2.0);
            Outline::Polygon(pts(&[
                (x, y),
                (x, y + ih),
                (x + w, y + ih),
                (x + w, y - ih / 2.0),
            ]))
        }
        NodeShape::Hourglass => {
            Outline::Polygon(pts(&[(0.0, 0.0), (30.0, 0.0), (0.0, 30.0), (30.0, 30.0)]))
        }
        NodeShape::Bolt => Outline::Polygon(pts(&[
            (35.0, 0.0),
            (0.0, 38.5),
            (21.0, 38.5),
            (0.0, 70.0),
            (35.0, 31.5),
            (14.0, 31.5),
        ])),
        // `windowPane.ts`: the frame's outer corners.
        NodeShape::WindowPane => {
            let (iw, ih) = (w - 10.0, h - 10.0);
            let (x, y) = (-iw / 2.0, -ih / 2.0);
            Outline::Polygon(pts(&[
                (x - 10.0, y - 10.0),
                (x - 10.0, y + ih),
                (x + iw, y + ih),
                (x + iw, y - 10.0),
            ]))
        }
        NodeShape::TrapezoidTop => {
            let iw = lw + 4.0 * super::neo::NODE_PADDING;
            let k = 3.0 * h / 6.0;
            Outline::Polygon(pts(&[(0.0, 0.0), (iw, 0.0), (iw + k, -h), (-k, -h)]))
        }
        _ => {
            let _ = lh;
            Outline::Rect
        }
    }
}

/// The flowchart's `config.elk`, with Mermaid's defaults.
fn elk_config(fc: &Flowchart) -> ElkConfig {
    let raw = fc.config.raw.as_ref();
    let get = |k: &str| raw.and_then(|r| r.path(&format!("elk.{k}")));
    let b = |k: &str, d: bool| get(k).and_then(|v| v.as_bool()).unwrap_or(d);
    let s = |k: &str| get(k).and_then(|v| v.as_str()).map(str::to_string);
    ElkConfig {
        merge_edges: Some(b("mergeEdges", false)),
        straighten_edges: Some(b("straightenEdges", true)),
        line_hops: Some(match get("lineHops") {
            Some(v) => match (v.as_bool(), v.as_str()) {
                (Some(b), _) => OptValue::Bool(b),
                (_, Some(s)) => OptValue::str(s),
                _ => OptValue::Bool(true),
            },
            None => OptValue::Bool(true),
        }),
        preset: Some(s("preset").unwrap_or_else(|| "default".into())),
        node_placement_strategy: s("nodePlacementStrategy"),
        node_placement_alignment: s("nodePlacementAlignment"),
        cycle_breaking_strategy: s("cycleBreakingStrategy"),
        layering_strategy: s("layeringStrategy"),
        layering_layer_bound: Some(
            get("layeringLayerBound")
                .and_then(|v| v.as_f64())
                .unwrap_or(4.0),
        ),
        force_node_model_order: Some(b("forceNodeModelOrder", false)),
        consider_model_order: Some(
            s("considerModelOrder").unwrap_or_else(|| "NODES_AND_EDGES".into()),
        ),
        keep_entry_node_on_top: Some(b("keepEntryNodeOnTop", false)),
        orient_feedback_edges: Some(b("orientFeedbackEdges", true)),
    }
}

/// `@{ view: collapsed }` subgraphs (`flowDb.getData()`): what each node and
/// subgraph turns into.
pub(crate) struct Collapse {
    /// Per node: the collapsed subgraph that hides it.
    pub node: Vec<Option<usize>>,
    /// Per subgraph: its outermost collapsed ancestor, itself included. A
    /// subgraph that is its own is drawn as one node; one with another is
    /// hidden.
    pub subgraph: Vec<Option<usize>>,
}

impl Collapse {
    pub(crate) fn new(fc: &Flowchart) -> Collapse {
        let outermost = |s: usize| {
            crate::elk::cluster_ancestors(fc.subgraphs.len(), Some(s), |s| fc.subgraphs[s].parent)
                .filter(|&a| fc.subgraphs[a].collapsed)
                .last()
        };
        Collapse {
            node: fc
                .nodes
                .iter()
                .map(|n| n.subgraph.and_then(outermost))
                .collect(),
            subgraph: (0..fc.subgraphs.len()).map(outermost).collect(),
        }
    }

    /// Whether the subgraph is drawn as a collapsed node.
    pub(crate) fn is_node(&self, s: usize) -> bool {
        self.subgraph[s] == Some(s)
    }

    /// Whether the subgraph is drawn at all, as a frame or a node.
    pub(crate) fn hidden(&self, s: usize) -> bool {
        self.subgraph[s].is_some_and(|a| a != s)
    }

    /// The id an edge end is drawn at, and whether it was redirected.
    fn end<'a>(&self, fc: &'a Flowchart, end: super::EdgeEnd) -> (&'a str, bool) {
        let to = match end {
            super::EdgeEnd::Node(i) => self.node[i],
            super::EdgeEnd::Subgraph(s) => self.subgraph[s].filter(|&a| a != s),
        };
        match to {
            Some(a) => (&fc.subgraphs[a].id, true),
            None => (fc.end_id(end), false),
        }
    }

    /// The edge's ends, or `None` when it is dropped: an edge inside a
    /// collapsed subgraph.
    pub(crate) fn edge<'a>(
        &self,
        fc: &'a Flowchart,
        e: &super::Edge,
    ) -> Option<(&'a str, &'a str)> {
        let (start, a) = self.end(fc, e.from);
        let (end, b) = self.end(fc, e.to);
        if start == end && (a || b) {
            return None;
        }
        Some((start, end))
    }
}

/// The `LayoutData` Mermaid builds for the flowchart.
pub(crate) fn layout_data(
    fc: &Flowchart,
    algorithm: &str,
    shapes: &[Shape],
    outlines: Vec<Outline>,
    edge_labels: &[Option<Label>],
    cluster_labels: &[Label],
    collapsed_sizes: &[Option<(f64, f64)>],
) -> LayoutData {
    let collapse = Collapse::new(fc);
    let mut nodes = Vec::new();
    // `flowchart.inheritDir`: subgraphs without a direction take the chart's.
    let inherit_dir = fc
        .config
        .lookup("flowchart", "inheritDir")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // Subgraphs, last closed first.
    for (s, sg) in fc.subgraphs.iter().enumerate().rev() {
        if collapse.hidden(s) {
            continue;
        }
        if collapse.is_node(s) {
            let (w, h) = collapsed_sizes[s].unwrap_or_default();
            nodes.push(mermaid::Node {
                id: sg.id.clone(),
                parent_id: sg.parent.map(|p| fc.subgraphs[p].id.clone()),
                shape: Some("collapsedGroup".into()),
                label: Some(sg.title.clone()),
                padding: Some(8.0),
                dir: sg.direction.map(|d| dir_name(d).to_string()),
                outline: Outline::Rect,
                width: Some(f64::from(w as f32)),
                height: Some(f64::from(h as f32)),
                ..mermaid::Node::default()
            });
            continue;
        }
        let l = &cluster_labels[s];
        nodes.push(mermaid::Node {
            id: sg.id.clone(),
            parent_id: sg.parent.map(|p| fc.subgraphs[p].id.clone()),
            is_group: true,
            shape: Some("rect".into()),
            label: Some(sg.title.clone()),
            padding: Some(8.0),
            label_bbox: Some(Size {
                width: l.width,
                height: l.height,
            }),
            dir: sg
                .direction
                .or(inherit_dir.then_some(fc.direction))
                .map(|d| dir_name(d).to_string()),
            metadata_algorithm: sg.algorithm.clone(),
            grid: grid_meta(sg.layout_metadata.as_ref()),
            ..mermaid::Node::default()
        });
    }
    let padding = fc
        .config
        .lookup("flowchart", "padding")
        .and_then(|v| v.as_f64())
        .filter(|&p| p != 0.0)
        .unwrap_or(15.0);
    for (((n, shape), outline), hidden) in fc
        .nodes
        .iter()
        .zip(shapes)
        .zip(outlines)
        .zip(&collapse.node)
    {
        if hidden.is_some() || nodes.iter().any(|g: &mermaid::Node| g.id == n.id) {
            continue;
        }
        nodes.push(mermaid::Node {
            id: n.id.clone(),
            parent_id: n.subgraph.map(|s| fc.subgraphs[s].id.clone()),
            shape: Some(n.shape.name().to_string()),
            label: Some(n.label.clone()),
            padding: Some(padding),
            outline,
            // `getBBox()` measures in single precision.
            width: Some(f64::from(shape.w as f32)),
            height: Some(f64::from(shape.h as f32)),
            grid: grid_meta(n.layout_metadata.as_ref()),
            ..mermaid::Node::default()
        });
    }
    let neo_look = fc.config.look.as_deref().unwrap_or("neo") == "neo";
    let edges = fc
        .edges
        .iter()
        .zip(edge_labels)
        .filter_map(|(e, l)| {
            let (start, end) = collapse.edge(fc, e)?;
            let none = e.stroke == Stroke::Invisible;
            let label = e.label.clone().unwrap_or_default();
            let size = l.as_ref().filter(|_| !label.is_empty());
            Some(mermaid::Edge {
                id: e.id.clone(),
                start: Some(start.to_string()),
                end: Some(end.to_string()),
                label: Some(label),
                width: size.map(|l| l.width),
                height: size.map(|l| l.height),
                arrow_type_start: Some(if none { "none" } else { arrow_type(e.start) }.into()),
                arrow_type_end: Some(if none { "none" } else { arrow_type(e.end) }.into()),
                margin_markers: neo_look && !(e.animate || e.animation.is_some()),
                ..mermaid::Edge::default()
            })
        })
        .collect();
    LayoutData {
        nodes,
        edges,
        direction: Some(dir_name(fc.direction).to_string()),
        elk: Some(elk_config(fc)),
        flowchart_wrapping_width: Some(
            fc.config
                .lookup("flowchart", "wrappingWidth")
                .and_then(|v| v.as_f64())
                .unwrap_or(NODE_WRAP),
        ),
        algorithm: Some(algorithm.to_string()),
        grid: (algorithm == "grid")
            .then(|| fc.config.raw.as_ref().and_then(|r| r.get("grid")).cloned())
            .flatten(),
        ..LayoutData::default()
    }
}

fn grid_meta(metadata: Option<&crate::config::Value>) -> crate::grid::GridItemMeta {
    metadata.map_or_else(Default::default, crate::grid::GridItemMeta::from_value)
}

/// Lays the flowchart out with Mermaid's grid layout (`layout: grid`).
/// `labels` are the edge labels as the label helper nodes measure them.
/// The placement's points are the routes clipped to the node outlines, and
/// `grid_paths` the drawn path of each edge.
pub(crate) fn place_grid(
    mut data: LayoutData,
    fc: &Flowchart,
    labels: &[Option<Label>],
) -> Result<Placement, crate::grid::GridError> {
    // The laid-out edges are the flowchart's less those a collapsed
    // subgraph hides: the flowchart index of each.
    let collapse = Collapse::new(fc);
    let fc_index: Vec<usize> = (0..fc.edges.len())
        .filter(|&i| collapse.edge(fc, &fc.edges[i]).is_some())
        .collect();
    let painted = crate::grid::lay_out(&mut data, |k| {
        labels
            .get(*fc_index.get(k)?)?
            .as_ref()
            .map(|l| (l.width, l.height))
    })?;
    let p = |x: Option<f64>, y: Option<f64>| Some(Point { x: x?, y: y? });
    let by_id: HashMap<&str, usize> = data
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let nodes = fc
        .nodes
        .iter()
        .map(|n| {
            let d = &data.nodes[*by_id.get(n.id.as_str())?];
            if d.is_group {
                return None;
            }
            p(d.x, d.y)
        })
        .collect();
    let sg_index: HashMap<&str, usize> = fc
        .subgraphs
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();
    let mut clusters = vec![None; fc.subgraphs.len()];
    let mut collapsed = vec![None; fc.subgraphs.len()];
    let mut cluster_order = Vec::new();
    for d in &data.nodes {
        let Some(&s) = sg_index.get(d.id.as_str()) else {
            continue;
        };
        if !d.is_group && d.shape.as_deref() == Some("collapsedGroup") {
            collapsed[s] = p(d.x, d.y);
        }
        if let (true, Some(c), Some(w), Some(h)) = (d.is_group, p(d.x, d.y), d.width, d.height) {
            clusters[s] = Some((c, w, h));
            cluster_order.push(s);
        }
    }
    let mut labels_at = Vec::with_capacity(fc.edges.len());
    let mut points = Vec::with_capacity(fc.edges.len());
    let mut curves = Vec::with_capacity(fc.edges.len());
    let mut paths = Vec::with_capacity(fc.edges.len());
    let mut laid_out = data.edges.iter().zip(painted);
    for e in &fc.edges {
        let Some((e, painted)) = collapse.edge(fc, e).and_then(|_| laid_out.next()) else {
            labels_at.push(None);
            points.push(None);
            curves.push(None);
            paths.push(None);
            continue;
        };
        labels_at.push(
            e.label_node_id
                .as_deref()
                .and_then(|id| by_id.get(id))
                .and_then(|&i| p(data.nodes[i].x, data.nodes[i].y)),
        );
        let Some(painted) = painted else {
            points.push(None);
            curves.push(None);
            paths.push(None);
            continue;
        };
        points.push(Some(
            painted
                .points
                .iter()
                .map(|q| Point { x: q.x, y: q.y })
                .collect(),
        ));
        curves.push(e.curve.clone());
        paths.push(Some(painted.d));
    }
    Ok(Placement {
        nodes,
        clusters,
        collapsed,
        group_nodes: vec![None; fc.subgraphs.len()],
        cluster_order,
        labels: labels_at,
        points,
        curves,
        data,
        dagre: None,
        edge_order: None,
        dagre_root: None,
        grid_paths: Some(paths),
        layered: None,
        fallback: false,
    })
}

/// Lays the flowchart out with ELK.
pub(crate) fn place(mut data: LayoutData, fc: &Flowchart) -> Option<Placement> {
    mermaid::layout(&mut data).ok()?;
    Some(placement(data, fc, None))
}

/// Lays the flowchart out with Mermaid 12.4's `layered` engine, or with
/// dagre where that fails (`render.ts`).
pub(crate) fn place_layered(mut data: LayoutData, fc: &Flowchart) -> Option<Placement> {
    let collapse = Collapse::new(fc);
    for (d, e) in data
        .edges
        .iter_mut()
        .zip(fc.edges.iter().filter(|e| collapse.edge(fc, e).is_some()))
    {
        d.render.minlen = Some(e.length as f64);
        d.curve = e
            .curve
            .clone()
            .or_else(|| fc.default_curve.clone())
            .or_else(|| {
                fc.config
                    .lookup("flowchart", "curve")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            });
    }
    let raw = fc.config.raw.as_ref();
    // `flowRenderer-v3-unified.ts`: `conf.nodeSpacing || 50`.
    let settings = crate::layered::mermaid::Settings::from_config(
        raw,
        crate::layered::mermaid::or_50(raw, "flowchart.nodeSpacing"),
        crate::layered::mermaid::or_50(raw, "flowchart.rankSpacing"),
    );
    // The hops `lineHops.ts` draws read `layered.lineHops`.
    data.elk = Some(crate::layered::mermaid::line_hops_config(raw));
    match crate::layered::mermaid::run(&mut data, &settings) {
        Ok(routes) => Some(placement(data, fc, Some(routes))),
        Err(_) => {
            let mut pl = place_dagre(data, fc, &[])?;
            pl.fallback = true;
            Some(pl)
        }
    }
}

/// Where the laid out `LayoutData` puts everything, by flowchart index.
fn placement(
    data: LayoutData,
    fc: &Flowchart,
    mut routes: Option<crate::layered::mermaid::Routes>,
) -> Placement {
    let p = |x: Option<f64>, y: Option<f64>| Some(Point { x: x?, y: y? });
    let by_id: HashMap<&str, usize> = data
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let nodes = fc
        .nodes
        .iter()
        .map(|n| {
            let d = &data.nodes[*by_id.get(n.id.as_str())?];
            if d.is_group {
                return None;
            }
            p(d.x, d.y)
        })
        .collect();
    let sg_index: HashMap<&str, usize> = fc
        .subgraphs
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();
    let mut clusters = vec![None; fc.subgraphs.len()];
    let mut collapsed = vec![None; fc.subgraphs.len()];
    let mut cluster_order = Vec::new();
    // `render.ts` `paintOrder`: every subgraph before the ones inside it.
    let order: Vec<usize> = match routes {
        Some(_) => crate::layered::mermaid::paint_order(&data.nodes),
        None => (0..data.nodes.len()).collect(),
    };
    for d in order.into_iter().map(|i| &data.nodes[i]) {
        let Some(&s) = sg_index.get(d.id.as_str()) else {
            continue;
        };
        if !d.is_group {
            if d.shape.as_deref() == Some("collapsedGroup") {
                collapsed[s] = p(d.x, d.y);
            }
            continue;
        }
        if let (Some(c), Some(w), Some(h)) = (p(d.x, d.y), d.width, d.height) {
            clusters[s] = Some((c, w, h));
            cluster_order.push(s);
        }
    }
    let mut labels = Vec::new();
    let mut points = Vec::new();
    let mut curves = Vec::new();
    let mut layered = routes.as_ref().map(|_| Vec::with_capacity(fc.edges.len()));
    let collapse = Collapse::new(fc);
    let mut laid_out = data.edges.iter().enumerate();
    for e in &fc.edges {
        let Some((k, e)) = collapse.edge(fc, e).and_then(|_| laid_out.next()) else {
            labels.push(None);
            points.push(None);
            curves.push(None);
            if let Some(l) = layered.as_mut() {
                l.push(None);
            }
            continue;
        };
        if let (Some(l), Some(r)) = (layered.as_mut(), routes.as_mut()) {
            l.push(r[k].take().map(|route| {
                crate::layered::route_path::RoutedEdge::new(
                    route,
                    e.curve.as_deref(),
                    e.arrow_type_start.as_deref(),
                    e.arrow_type_end.as_deref(),
                )
            }));
        }
        labels.push(p(e.x, e.y));
        points.push(
            e.points
                .as_ref()
                .map(|ps| ps.iter().map(|q| Point { x: q.x, y: q.y }).collect()),
        );
        curves.push(e.curve.clone());
    }
    Placement {
        nodes,
        clusters,
        collapsed,
        group_nodes: vec![None; fc.subgraphs.len()],
        cluster_order,
        labels,
        points,
        curves,
        data,
        dagre: None,
        edge_order: None,
        dagre_root: None,
        grid_paths: None,
        layered,
        fallback: false,
    }
}

/// Lays the flowchart out with Mermaid's dagre renderer. `group_sizes`:
/// by subgraph, the size of an empty one drawn as a plain node.
pub(crate) fn place_dagre(
    mut data: LayoutData,
    fc: &Flowchart,
    group_sizes: &[Option<(f64, f64)>],
) -> Option<Placement> {
    for (d, e) in data.edges.iter_mut().zip(
        fc.edges
            .iter()
            .filter(|e| Collapse::new(fc).edge(fc, e).is_some()),
    ) {
        d.render.minlen = Some(e.length as f64);
    }
    let num = |key: &str| {
        fc.config
            .raw
            .as_ref()
            .and_then(|r| r.path(key))
            .and_then(|v| v.as_f64())
    };
    let spacing = |top: &str, flow: &str, default: f64| {
        num(top)
            .filter(|&v| v != 0.0)
            .or_else(|| num(flow).filter(|&v| v != 0.0))
            .unwrap_or(default)
    };
    let opts = crate::dagre::mermaid::DagreOptions {
        nodesep: spacing("nodeSpacing", "flowchart.nodeSpacing", 50.0),
        ranksep: spacing("rankSpacing", "flowchart.rankSpacing", 50.0),
        title_total: num("flowchart.subGraphTitleMargin.top").unwrap_or(0.0)
            + num("flowchart.subGraphTitleMargin.bottom").unwrap_or(0.0),
    };
    // `recursiveRender` inserts a group without children as an ordinary
    // node, which then has a size.
    for (s, size) in group_sizes.iter().enumerate() {
        let Some((w, h)) = *size else { continue };
        let id = fc.subgraphs[s].id.as_str();
        if data
            .nodes
            .iter()
            .any(|n| n.parent_id.as_deref() == Some(id))
        {
            continue;
        }
        if let Some(n) = data.nodes.iter_mut().find(|n| n.is_group && n.id == id) {
            n.width = Some(w);
            n.height = Some(h);
        }
    }
    let mut counter = 0;
    let laid = crate::dagre::mermaid::layout(&mut data, opts, &mut counter).ok()?;
    let p = |x: Option<f64>, y: Option<f64>| Some(Point { x: x?, y: y? });
    let by_id: HashMap<&str, usize> = data
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let nodes = fc
        .nodes
        .iter()
        .map(|n| {
            let d = &data.nodes[*by_id.get(n.id.as_str())?];
            if d.is_group {
                return None;
            }
            p(d.x, d.y)
        })
        .collect();
    let sg_index: HashMap<&str, usize> = fc
        .subgraphs
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();
    let mut clusters = vec![None; fc.subgraphs.len()];
    let collapsed = vec![None; fc.subgraphs.len()];
    let mut group_nodes = vec![None; fc.subgraphs.len()];
    let mut cluster_order = Vec::new();
    // Every cluster drawn, in any root.
    fn all_clusters(r: &DagreRoot, out: &mut Vec<usize>) {
        out.extend(&r.clusters);
        for item in &r.items {
            if let DagreItem::Root(r) = item {
                all_clusters(r, out);
            }
        }
    }
    let mut painted = Vec::new();
    all_clusters(&laid.root, &mut painted);
    for &i in &painted {
        let d = &data.nodes[i];
        let Some(&s) = sg_index.get(d.id.as_str()) else {
            continue;
        };
        if !d.is_group {
            return None;
        }
        if let (Some(c), Some(w), Some(h)) = (p(d.x, d.y), d.width, d.height) {
            clusters[s] = Some((c, w, h));
            cluster_order.push(s);
        }
    }
    let default_curve = fc
        .default_curve
        .clone()
        .or_else(|| {
            fc.config
                .lookup("flowchart", "curve")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "basis".into());
    let mut labels = Vec::new();
    let mut points = Vec::new();
    let mut curves = Vec::new();
    let mut dagre = Vec::new();
    let collapse = Collapse::new(fc);
    let mut k = 0;
    let mut fc_index = Vec::new();
    for (i, e) in fc.edges.iter().enumerate() {
        if collapse.edge(fc, e).is_some() {
            fc_index.push(i);
        }
    }
    let edge_order = laid
        .root
        .paint_order()
        .iter()
        .map(|&k| fc_index[k])
        .collect();
    // The roots by flowchart index, and how far each item moved.
    let node_index: HashMap<&str, usize> = fc
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let mut shifts = Shifts {
        nodes: vec![Point { x: 0.0, y: 0.0 }; fc.nodes.len() + fc.subgraphs.len()],
        clusters: vec![Point { x: 0.0, y: 0.0 }; fc.subgraphs.len()],
        edges: vec![Point { x: 0.0, y: 0.0 }; fc.edges.len()],
    };
    struct Maps<'a> {
        data: &'a LayoutData,
        nodes: &'a HashMap<&'a str, usize>,
        sgs: &'a HashMap<&'a str, usize>,
        fc_index: &'a [usize],
        node_count: usize,
    }
    /// Items by flowchart index; an empty subgraph's node is numbered
    /// after the nodes.
    fn map_root(
        r: &DagreRoot,
        at: Point,
        m: &Maps,
        shifts: &mut Shifts,
        group_nodes: &mut [Option<Point>],
    ) -> DagreRoot {
        let Maps {
            data,
            nodes,
            sgs,
            fc_index,
            node_count,
        } = *m;
        let clusters: Vec<usize> = r
            .clusters
            .iter()
            .filter_map(|&i| sgs.get(data.nodes[i].id.as_str()).copied())
            .collect();
        for &s in &clusters {
            shifts.clusters[s] = at;
        }
        let edges: Vec<usize> = r.edges.iter().map(|&k| fc_index[k]).collect();
        for &k in &edges {
            shifts.edges[k] = at;
        }
        let items = r
            .items
            .iter()
            .filter_map(|item| match item {
                DagreItem::Node(i) => {
                    let d = &data.nodes[*i];
                    if d.is_group {
                        let s = *sgs.get(d.id.as_str())?;
                        group_nodes[s] = Some(Point { x: d.x?, y: d.y? });
                        shifts.nodes[node_count + s] = at;
                        return Some(DagreItem::Node(node_count + s));
                    }
                    let n = *nodes.get(d.id.as_str())?;
                    shifts.nodes[n] = at;
                    Some(DagreItem::Node(n))
                }
                DagreItem::Root(inner) => {
                    let p = Point {
                        x: at.x + inner.translate.0,
                        y: at.y + inner.translate.1,
                    };
                    Some(DagreItem::Root(Box::new(map_root(
                        inner,
                        p,
                        m,
                        shifts,
                        group_nodes,
                    ))))
                }
            })
            .collect();
        DagreRoot {
            translate: r.translate,
            clusters,
            edges,
            items,
        }
    }
    let root = map_root(
        &laid.root,
        Point { x: 0.0, y: 0.0 },
        &Maps {
            data: &data,
            nodes: &node_index,
            sgs: &sg_index,
            fc_index: &fc_index,
            node_count: fc.nodes.len(),
        },
        &mut shifts,
        &mut group_nodes,
    );
    for e in &fc.edges {
        if collapse.edge(fc, e).is_none() {
            labels.push(None);
            points.push(None);
            curves.push(None);
            dagre.push(None);
            continue;
        }
        let d = laid.edges.get(k).cloned().flatten();
        k += 1;
        labels.push(d.as_ref().and_then(|d| d.label));
        points.push(d.as_ref().map(|d| {
            d.data_points
                .iter()
                .map(|q| Point { x: q.x, y: q.y })
                .collect()
        }));
        curves.push(Some(
            e.curve.clone().unwrap_or_else(|| default_curve.clone()),
        ));
        dagre.push(d);
    }
    Some(Placement {
        nodes,
        clusters,
        collapsed,
        group_nodes,
        cluster_order,
        labels,
        points,
        curves,
        data,
        dagre: Some(dagre),
        edge_order: Some(edge_order),
        dagre_root: Some((root, shifts)),
        grid_paths: None,
        layered: None,
        fallback: false,
    })
}

#[cfg(test)]
mod tests {
    //! `ELK_MERMAID=/path/layouts.jsonl cargo test --lib
    //! flowchart::elk_layout::tests::layout_data_matches_mermaid -- --nocapture`
    //! compares the `LayoutData` built here with the one Mermaid built
    //! (`ELK_CASE=flowchart-0414,...` filters the records).
    use super::*;
    use crate::elk::json::Json;
    use crate::elk::mermaid::tests::data_from;

    fn close(a: Option<f64>, b: Option<f64>) -> bool {
        match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-9,
            (None, None) => true,
            _ => false,
        }
    }

    fn outline_str(o: &Outline, w: f64) -> String {
        let r = |v: f64| format!("{:.6}", v / w.max(1.0) * 1000.0);
        match o {
            Outline::Polygon(p) => {
                let p: Vec<String> = p.iter().map(|q| format!("{},{}", r(q.x), r(q.y))).collect();
                format!("poly[{}]", p.join(" "))
            }
            Outline::Ellipse { rx, ry } => format!("ell({},{})", r(*rx), r(*ry)),
            Outline::Cylinder { rx, ry } => format!("cyl({},{})", r(*rx), r(*ry)),
            Outline::TiltedCylinder { rx, ry } => format!("tcyl({},{})", r(*rx), r(*ry)),
            o => format!("{o:?}"),
        }
    }

    fn compare(ours: &LayoutData, theirs: &LayoutData, rough: bool) -> Vec<String> {
        let mut d = Vec::new();
        if ours.nodes.len() != theirs.nodes.len() {
            d.push(format!(
                "node count {} vs {}",
                ours.nodes.len(),
                theirs.nodes.len()
            ));
        }
        for (a, b) in ours.nodes.iter().zip(&theirs.nodes) {
            let id = &b.id;
            if a.id != b.id {
                d.push(format!("node id {} vs {}", a.id, b.id));
                continue;
            }
            if a.parent_id != b.parent_id {
                d.push(format!(
                    "{id}: parent {:?} vs {:?}",
                    a.parent_id, b.parent_id
                ));
            }
            if a.is_group != b.is_group {
                d.push(format!("{id}: isGroup {} vs {}", a.is_group, b.is_group));
            }
            if a.is_group && a.shape != b.shape {
                d.push(format!("{id}: shape {:?} vs {:?}", a.shape, b.shape));
            }
            if a.is_group && a.label != b.label {
                d.push(format!("{id}: label {:?} vs {:?}", a.label, b.label));
            }
            if !close(a.padding, b.padding) {
                d.push(format!("{id}: padding {:?} vs {:?}", a.padding, b.padding));
            }
            if a.label_bbox != b.label_bbox {
                d.push(format!(
                    "{id}: labelBBox {:?} vs {:?}",
                    a.label_bbox, b.label_bbox
                ));
            }
            let norm = |s: &Option<String>| {
                s.as_deref()
                    .map(|s| if s == "TD" { "TB" } else { s })
                    .map(str::to_string)
            };
            if norm(&a.dir) != norm(&b.dir) {
                d.push(format!("{id}: dir {:?} vs {:?}", a.dir, b.dir));
            }
            if a.metadata_algorithm != b.metadata_algorithm {
                d.push(format!(
                    "{id}: algorithm {:?} vs {:?}",
                    a.metadata_algorithm, b.metadata_algorithm
                ));
            }
            if rough {
                continue;
            }
            if !close(a.width, b.width) || !close(a.height, b.height) {
                d.push(format!(
                    "{id} ({:?}): size {:?}x{:?} vs {:?}x{:?}",
                    b.shape, a.width, a.height, b.width, b.height
                ));
            }
            let w = b.width.unwrap_or(1.0);
            let (oa, ob) = (outline_str(&a.outline, w), outline_str(&b.outline, w));
            if oa != ob {
                d.push(format!("{id} ({:?}): outline {oa} vs {ob}", b.shape));
            }
        }
        if ours.edges.len() != theirs.edges.len() {
            d.push(format!(
                "edge count {} vs {}",
                ours.edges.len(),
                theirs.edges.len()
            ));
        }
        for (a, b) in ours.edges.iter().zip(&theirs.edges) {
            let id = &b.id;
            if a.id != b.id || a.start != b.start || a.end != b.end {
                d.push(format!(
                    "edge {}:{:?}->{:?} vs {}:{:?}->{:?}",
                    a.id, a.start, a.end, b.id, b.start, b.end
                ));
                continue;
            }
            if a.label != b.label {
                d.push(format!("{id}: label {:?} vs {:?}", a.label, b.label));
            }
            if !close(a.width, b.width) || !close(a.height, b.height) {
                d.push(format!(
                    "{id}: label size {:?}x{:?} vs {:?}x{:?}",
                    a.width, a.height, b.width, b.height
                ));
            }
            if a.arrow_type_start != b.arrow_type_start || a.arrow_type_end != b.arrow_type_end {
                d.push(format!(
                    "{id}: arrows {:?}/{:?} vs {:?}/{:?}",
                    a.arrow_type_start, a.arrow_type_end, b.arrow_type_start, b.arrow_type_end
                ));
            }
        }
        let norm = |s: &Option<String>| {
            s.as_deref()
                .map(|s| if s == "TD" { "TB" } else { s })
                .map(str::to_string)
        };
        if norm(&ours.direction) != norm(&theirs.direction) {
            d.push(format!(
                "direction {:?} vs {:?}",
                ours.direction, theirs.direction
            ));
        }
        if ours.algorithm != theirs.algorithm {
            d.push(format!(
                "algorithm {:?} vs {:?}",
                ours.algorithm, theirs.algorithm
            ));
        }
        let (ea, eb) = (format!("{:?}", ours.elk), format!("{:?}", theirs.elk));
        if ea != eb {
            d.push(format!("elk {ea} vs {eb}"));
        }
        d
    }

    #[test]
    fn layout_data_matches_mermaid() {
        let Ok(path) = std::env::var("ELK_MERMAID") else {
            return;
        };
        let filter: Option<Vec<String>> = std::env::var("ELK_CASE")
            .ok()
            .filter(|s| !s.is_empty())
            .map(|s| s.split(',').map(str::to_string).collect());
        let corpus = std::env::var("ELK_CORPUS").unwrap_or("/tmp/mermaid/e2e/diagrams".into());
        let text = std::fs::read_to_string(path).unwrap();
        let (mut ok, mut total) = (0, 0);
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let rec = Json::parse(line).unwrap();
            if rec.get("type").and_then(Json::as_str) != Some("flowchart") {
                continue;
            }
            let case = format!(
                "flowchart-{:04}",
                rec.get("index").and_then(Json::as_f64).unwrap_or(0.0) as usize
            );
            if filter.as_ref().is_some_and(|f| !f.contains(&case)) {
                continue;
            }
            let file = rec.get("file").and_then(Json::as_str).unwrap();
            let src = std::fs::read_to_string(format!("{corpus}/{file}")).unwrap();
            let layout = &rec.get("layouts").unwrap().as_arr()[0];
            let theirs = data_from(layout);
            total += 1;
            let fc = match crate::flowchart::parse(&src) {
                Ok(fc) => fc,
                Err(e) => {
                    println!("{case}: parse error {e}");
                    continue;
                }
            };
            let Some(ours) = super::super::neo::elk_layout_data(&fc) else {
                println!("{case}: not an ELK layout");
                continue;
            };
            let rough = line.contains("\"look\":\"handDrawn\"");
            let diffs = compare(&ours, &theirs, rough);
            if diffs.is_empty() {
                ok += 1;
            } else {
                println!("{case} ({} differences):", diffs.len());
                for d in diffs.iter().take(8) {
                    println!("    {d}");
                }
            }
        }
        println!("layout data: {ok}/{total} match");
    }
}
