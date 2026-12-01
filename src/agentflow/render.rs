//! Agentflow rendering, as Mermaid 12.3's `agentflow` renderer draws it: the
//! flowchart `neo` drawing (ELK layout) with Agentflow's stylesheet, markers,
//! flow containers, collapsed flows and reference documents.

use std::fmt::Write;

use super::{Agentflow, NodeKind};
use crate::color;
use crate::config::Value;
use crate::elk::{
    self, base64, basis_path, dist, js, points_json, pull, rounded_length, rounded_path, End,
    GCluster, GEdge, GNode, Geometry, Graph, Spacing,
};
use crate::flowchart::neo::{
    build_label, class_props, declaration_order, label_div, marker_gap, marker_name, shape,
    split_styles, style_attr, Label, Shape, CLUSTER_PADDING, CLUSTER_TITLE_GAP, EDGE_SPACING,
    EDGE_WRAP, MARGIN, MARKERS, NODE_SPACING, NODE_WRAP, RANK_SPACING, VIEW_PADDING,
};
use crate::flowchart::{self, Arrow, EdgeEnd, Flowchart, Node, NodeShape, Stroke};
use crate::layout::Point;
use crate::styles::{self, fill, StyleOptions};
use crate::svg::esc;
use crate::text::{arial_width, FontStyle};
use crate::theme::{Theme, V};
use crate::RenderOptions;

/// Mermaid's agentflow style template (`styles.ts`), verbatim.
const STYLES: &str = include_str!("styles.css");

/// `getIconStyles()` of Mermaid's `globalStyles.ts`.
const ICON_STYLES: &str = "
  /* Font Awesome icon styling - consolidated */
  .label-icon {
    display: inline-block;
    height: 1em;
    overflow: visible;
    vertical-align: -0.125em;
  }

  .node .label-icon path {
    fill: currentColor;
    stroke: revert;
    stroke-width: revert;
  }
";

/// The `hierarchy` markers Agentflow asks for on top of the flowchart ones.
const HIERARCHY_MARKERS: &str = r#"<marker id="ID_agentflow-hierarchyEnd" class="marker hierarchy agentflow" viewBox="0 0 12 10" refX="10" refY="5" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="10" orient="auto"><path d="M 0 0 L 6 5 L 0 10 M 4 0 L 10 5 L 4 10" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0; fill: none;"></path></marker><marker id="ID_agentflow-hierarchyStart" class="marker hierarchy agentflow" viewBox="0 0 12 10" refX="2" refY="5" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="10" orient="auto"><path d="M 12 0 L 6 5 L 12 10 M 8 0 L 2 5 L 8 10" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0; fill: none;"></path></marker>"#;

/// Kinds in palette slot order (`colorSlots.ts`).
const KINDS: [NodeKind; 7] = [
    NodeKind::Tool,
    NodeKind::Task,
    NodeKind::Decision,
    NodeKind::Input,
    NodeKind::Refdoc,
    NodeKind::Connector,
    NodeKind::Action,
];

/// Layer spacing inside a flow (`spacing.baseValue` of a nested ELK graph).
const FLOW_RANK_SPACING: f64 = 24.0;

/// A collapsed flow (`collapsedGroup.ts`): padding, separator gap, indicator row.
const COLLAPSED_PADDING: f64 = 8.0;
const SEPARATOR_GAP: f64 = 8.0;
const INDICATOR_ROW_HEIGHT: f64 = 20.0;
const COLLAPSED_MIN_WIDTH: f64 = 80.0;

/// The graph as drawn: collapsed flows become nodes.
struct Visible {
    fc: Flowchart,
    /// Per node: drawn as a collapsed flow.
    collapsed: Vec<bool>,
    /// Per node: Agentflow kind.
    kinds: Vec<Option<NodeKind>>,
    /// Per node (collapsed flows) and per cluster: container order.
    node_order: Vec<usize>,
    cluster_order: Vec<usize>,
}

pub(crate) fn render(agent: &Agentflow, options: &RenderOptions) -> String {
    let vis = visible_graph(agent);
    let fc = &vis.fc;
    let theme = Theme::resolve(&fc.config, "agentflow");
    let id = esc(&options.id_prefix);
    let dir = fc.direction;
    let palette: Vec<String> = match theme.get("borderColorArray") {
        V::Arr(a) => a.iter().map(V::to_js_string).collect(),
        _ => Vec::new(),
    };
    let color_theme =
        matches!(theme.name.as_str(), "redux-color" | "redux-dark-color") && !palette.is_empty();
    // `containerSlot` and `stampColorSlot`.
    let color_id = |n: usize| {
        color_theme.then(|| {
            let len = palette.len();
            let count = len.saturating_sub(KINDS.len()).max(1);
            (KINDS.len() + n % count) % len
        })
    };
    let flow_stroke = {
        let v = theme.get("flowContainerStroke");
        if v.truthy() {
            v.to_js_string()
        } else {
            theme.s("secondaryBorderColor")
        }
    };

    // Nodes: label, outline and size.
    let node_styles: Vec<(String, String)> = fc
        .nodes
        .iter()
        .map(|n| {
            let props: Vec<(String, String)> = class_props(fc, &n.classes)
                .chain(n.styles.iter())
                .cloned()
                .collect();
            split_styles(&props)
        })
        .collect();
    let node_labels: Vec<Label> = fc
        .nodes
        .iter()
        .zip(&vis.collapsed)
        .map(|(n, &collapsed)| {
            let min = if collapsed || n.label.is_empty() {
                0.0
            } else {
                NODE_WRAP
            };
            build_label(&n.label, n.label_type, NODE_WRAP, min)
        })
        .collect();
    let shapes: Vec<Shape> = (0..fc.nodes.len())
        .map(|i| {
            let (style, _) = &node_styles[i];
            let label = &node_labels[i];
            if vis.collapsed[i] {
                collapsed_shape(label, style, &flow_stroke)
            } else if vis.kinds[i] == Some(NodeKind::Refdoc) {
                refdoc_shape(label, style, &theme)
            } else {
                let mut s = shape(fc.nodes[i].shape, label, style);
                // `getBBox` answers in single precision.
                s.w = f64::from(s.w as f32);
                s.h = f64::from(s.h as f32);
                s
            }
        })
        .collect();
    let edge_labels: Vec<Option<Label>> = fc
        .edges
        .iter()
        .map(|e| {
            e.label
                .as_ref()
                .map(|l| build_label(l, e.label_type, EDGE_WRAP, 0.0))
        })
        .collect();
    let cluster_labels: Vec<Label> = fc
        .subgraphs
        .iter()
        .map(|s| build_label(&s.title, s.label_type, f64::INFINITY, 0.0))
        .collect();

    // Layout and link routes.
    let gnodes: Vec<GNode> = shapes
        .iter()
        .zip(&fc.nodes)
        .map(|(s, n)| GNode {
            w: s.w,
            h: s.h,
            cluster: n.subgraph,
        })
        .collect();
    let end = |e: EdgeEnd| match e {
        EdgeEnd::Node(i) => End::Node(i),
        EdgeEnd::Subgraph(s) => End::Cluster(s),
    };
    let gedges: Vec<GEdge> = fc
        .edges
        .iter()
        .zip(&edge_labels)
        .map(|(e, l)| GEdge {
            from: end(e.from),
            to: end(e.to),
            min_len: e.length,
            label: l.as_ref().map(|l| (l.width, l.height)),
        })
        .collect();
    let gclusters: Vec<GCluster> = fc
        .subgraphs
        .iter()
        .zip(&cluster_labels)
        .map(|(s, l)| GCluster {
            parent: s.parent,
            title: (l.width, l.height),
        })
        .collect();
    // Links end on the bounding box; the outline is found afterwards, as
    // Mermaid's `cutter2` does it.
    let extent = |_: usize, w: f64, h: f64, vertical: bool, _: f64, _: bool| {
        if vertical {
            h / 2.0
        } else {
            w / 2.0
        }
    };
    let graph = Graph {
        dir,
        nodes: &gnodes,
        edges: &gedges,
        clusters: &gclusters,
        spacing: Spacing {
            node: NODE_SPACING,
            rank: RANK_SPACING,
            edge: EDGE_SPACING,
            cluster_padding: CLUSTER_PADDING,
            title_gap: CLUSTER_TITLE_GAP,
            margin: MARGIN,
        },
        extent: &extent,
    };
    let Geometry {
        node_rects,
        cluster_rects,
        label_rects,
        mut polylines,
        bounds: (mut x0, mut y0, mut x1, y1),
    } = elk::geometry_with(&graph, Some(FLOW_RANK_SPACING));
    let outlines: Vec<Outline> = (0..fc.nodes.len())
        .map(|i| outline(&fc.nodes[i], vis.collapsed[i], &shapes[i], &node_labels[i]))
        .collect();
    for (k, e) in gedges.iter().enumerate() {
        let Some(line) = polylines[k].as_mut() else {
            continue;
        };
        if line.len() < 2 || e.from == e.to {
            continue;
        }
        // ELK puts the hierarchical ports of a straight link between two
        // aligned flows in the middle of their facing sides.
        if let (End::Cluster(a), End::Cluster(b), 2) = (e.from, e.to, line.len()) {
            if let (Some(ra), Some(rb)) = (cluster_rects[a], cluster_rects[b]) {
                let (ca, cb) = (ra.center(), rb.center());
                if line[0].y == line[1].y && ca.y == cb.y {
                    line[0].y = ca.y;
                    line[1].y = ca.y;
                } else if line[0].x == line[1].x && ca.x == cb.x {
                    line[0].x = ca.x;
                    line[1].x = ca.x;
                }
            }
        }
        if let End::Node(i) = e.from {
            let r = node_rects[i];
            if let Some(p) = attach(&outlines[i], r.center(), r.w, r.h, line[0], line[1]) {
                if (p.x - line[0].x).abs() > 1e-6 || (p.y - line[0].y).abs() > 1e-6 {
                    line.insert(0, p);
                }
            }
        }
        if let End::Node(i) = e.to {
            let r = node_rects[i];
            let n = line.len();
            if let Some(p) = attach(&outlines[i], r.center(), r.w, r.h, line[n - 1], line[n - 2]) {
                if (p.x - line[n - 1].x).abs() > 1e-6 || (p.y - line[n - 1].y).abs() > 1e-6 {
                    line.push(p);
                }
            }
        }
        // `cutter2` drops a last point too close to the one before.
        let n = line.len();
        if n > 2 && dist(line[n - 1], line[n - 2]) < 2.0 {
            line.pop();
        }
    }
    let depth = |s: usize| elk::depth(&gclusters, s);
    let title = fc.title.as_deref().filter(|t| !t.trim().is_empty());
    let title_x = (x0 + x1) / 2.0;
    let title_y = -fc
        .config
        .lookup("agentflow", "titleTopMargin")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(0.0);
    if let Some(t) = title {
        let tw = arial_width(t, 18.0, FontStyle::Regular);
        x0 = x0.min(title_x - tw / 2.0);
        x1 = x1.max(title_x + tw / 2.0);
        y0 = y0.min(title_y - 16.0);
    }
    let padding = fc
        .config
        .lookup("agentflow", "diagramPadding")
        .and_then(Value::as_f64)
        .unwrap_or(VIEW_PADDING);
    let (vx, vy) = (x0 - padding, y0 - padding);
    let (vw, vh) = (x1 - x0 + 2.0 * padding, y1 - y0 + 2.0 * padding);
    let max_width = fc
        .config
        .lookup("agentflow", "useMaxWidth")
        .and_then(Value::as_bool)
        != Some(false);

    // SVG.
    let mut out = String::with_capacity(32 * 1024);
    if max_width {
        let _ = write!(
            out,
            r#"<svg id="{id}" width="100%" xmlns="http://www.w3.org/2000/svg" class="agentflow" style="max-width: {}px;" viewBox="{} {} {} {}" role="graphics-document document" aria-roledescription="agentflow""#,
            js(vw),
            js(vx),
            js(vy),
            js(vw),
            js(vh)
        );
    } else {
        let _ = write!(
            out,
            r#"<svg id="{id}" width="{}" xmlns="http://www.w3.org/2000/svg" class="agentflow" height="{}" viewBox="{} {} {} {}" role="graphics-document document" aria-roledescription="agentflow""#,
            js(vw),
            js(vh),
            js(vx),
            js(vy),
            js(vw),
            js(vh)
        );
    }
    flowchart::finish_svg_header(&mut out, fc, &id);
    out.push_str("<style>");
    out.push_str(&stylesheet(fc, &theme, options));
    out.push_str("</style><g>");
    out.push_str(
        &MARKERS
            .replace("id=\"ID_flowchart-v2-", &format!("id=\"{id}_agentflow-"))
            .replace(" flowchart-v2\"", " agentflow\""),
    );
    out.push_str(&HIERARCHY_MARKERS.replace("id=\"ID_", &format!("id=\"{id}_")));
    out.push_str(r#"<g class="root"><g class="clusters">"#);

    // Clusters: outer ones first, later declarations first among equals.
    let mut draw: Vec<usize> = (0..fc.subgraphs.len()).collect();
    let declared = declaration_order(fc);
    draw.sort_by_key(|&s| (depth(s), std::cmp::Reverse(declared[s])));
    for s in draw {
        let Some(r) = cluster_rects[s] else { continue };
        let sg = &fc.subgraphs[s];
        let props: Vec<(String, String)> = class_props(fc, &sg.classes)
            .chain(sg.styles.iter())
            .cloned()
            .collect();
        let (_, label_style) = split_styles(&props);
        let classes: String = sg.classes.iter().map(|c| format!(" {}", esc(c))).collect();
        let l = &cluster_labels[s];
        let _ = write!(
            out,
            r#"<g class="cluster flow-cluster{classes}" id="{id}-{}" data-look="neo""#,
            esc(&sg.id),
        );
        if let Some(slot) = color_id(vis.cluster_order[s]) {
            let _ = write!(out, r#" data-color-id="color-{slot}""#);
        }
        let _ = write!(
            out,
            r#"><rect rx="10" ry="10" x="{}" y="{}" width="{}" height="{}" fill="none" stroke="{}" stroke-width="0.75px"></rect>"#,
            js(r.x),
            js(r.y),
            js(r.w),
            js(r.h),
            esc(&flow_stroke)
        );
        if !sg.title.trim().is_empty() {
            let _ = write!(
                out,
                r#"<g class="cluster-label"{} transform="translate({}, {})"><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
                if label_style.is_empty() {
                    String::new()
                } else {
                    style_attr(&label_style)
                },
                js(r.x + (r.w - l.width) / 2.0),
                js(r.y),
                js(l.width),
                js(l.height),
                label_div(l, None, 0.0, "", "nodeLabel")
            );
        } else {
            out.push_str(r#"<g class="cluster-label"></g></g>"#);
        }
    }
    out.push_str(r#"</g><g class="edges edgePaths">"#);

    let default_curve = fc.default_curve.clone().or_else(|| {
        fc.config
            .lookup("flowchart", "curve")
            .and_then(|v| v.as_str())
            .map(str::to_string)
    });
    for (k, e) in fc.edges.iter().enumerate() {
        let Some(line) = &polylines[k] else { continue };
        if line.len() < 2 {
            continue;
        }
        let mut pts = line.clone();
        let n = pts.len();
        if e.start == Arrow::Point {
            pts[0] = pull(pts[0], pts[1], 4.0);
        }
        if e.end == Arrow::Point {
            pts[n - 1] = pull(pts[n - 1], pts[n - 2], 4.0);
        }
        let curve = e.curve.clone().or_else(|| default_curve.clone());
        let (d, len) = match curve.as_deref() {
            Some("basis") => (basis_path(&pts), rounded_length(&pts)),
            Some("linear") => {
                let mut d = String::new();
                for (i, p) in pts.iter().enumerate() {
                    let _ = write!(
                        d,
                        "{}{},{}",
                        if i == 0 { "M" } else { "L" },
                        js(p.x),
                        js(p.y)
                    );
                }
                (d, pts.windows(2).map(|w| dist(w[0], w[1])).sum())
            }
            _ => (rounded_path(&pts), rounded_length(&pts)),
        };
        // Chromium measures the path drawn, in single precision.
        let len = path_length(&d).unwrap_or(len);
        let (thickness, pattern) = match e.stroke {
            Stroke::Normal => ("normal", "solid"),
            Stroke::Thick => ("thick", "solid"),
            Stroke::Dotted => ("normal", "dotted"),
            Stroke::Invisible => ("invisible", "solid"),
        };
        let animated = e.animate || e.animation.is_some();
        let animation_class = if animated {
            format!(
                " edge-animation-{}",
                e.animation
                    .as_deref()
                    .filter(|a| *a == "fast")
                    .unwrap_or("slow")
            )
        } else {
            String::new()
        };
        let (os, oe) = (marker_gap(e.start), marker_gap(e.end));
        let mut style = String::new();
        if !animated {
            let dash = if e.stroke == Stroke::Dotted {
                let pairs = ((len - os - oe) / 4.0).floor().max(0.0) as usize;
                format!("0 {} {} {}", js(os), vec!["2 2"; pairs].join(" "), js(oe))
            } else {
                format!("0 {} {} {}", js(os), js(len - os - oe), js(oe))
            };
            let _ = write!(style, "stroke-dasharray: {dash}; stroke-dashoffset: 0;");
        }
        // Agentflow edges carry an empty style list, joined with `;`.
        style.push(';');
        flowchart::write_link_styles(&mut style, fc, e);
        let _ = write!(
            out,
            r#"<path d="{d}" id="{id}-{}" class="edge-thickness-{thickness} edge-pattern-{pattern} edge-thickness-normal edge-pattern-solid flowchart-link{animation_class}" style="{}" data-edge="true" data-et="edge" data-id="{}" data-points="{}" data-look="neo""#,
            esc(&e.id),
            esc(&style),
            esc(&e.id),
            base64(points_json(line).as_bytes())
        );
        if let Some(m) = marker_name(e.start, false) {
            let _ = write!(out, r#" marker-start="url(#{id}_agentflow-{m})""#);
        }
        if let Some(m) = marker_name(e.end, true) {
            let _ = write!(out, r#" marker-end="url(#{id}_agentflow-{m})""#);
        }
        out.push_str("></path>");
    }
    out.push_str(r#"</g><g class="edgeLabels">"#);
    for (k, e) in fc.edges.iter().enumerate() {
        let (Some(l), Some(r)) = (&edge_labels[k], label_rects[k]) else {
            continue;
        };
        if polylines[k].is_none() {
            continue;
        }
        let cx = r.x + l.width / 2.0;
        let cy = r.y + l.height / 2.0;
        let _ = write!(
            out,
            r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{}" transform="translate({}, {})"><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
            js(cx),
            js(cy),
            esc(&e.id),
            js(-l.width / 2.0),
            js(-l.height / 2.0),
            js(l.width),
            js(l.height),
            label_div(l, Some(EDGE_WRAP), 0.0, "labelBkg", "edgeLabel")
        );
    }
    out.push_str(r#"</g><g class="nodes">"#);
    for (i, n) in fc.nodes.iter().enumerate() {
        let c = node_rects[i].center();
        if vis.collapsed[i] {
            write_collapsed(
                &mut out,
                &id,
                n,
                &shapes[i],
                &node_labels[i],
                &node_styles[i].1,
                c,
                color_id(vis.node_order[i]),
            );
        } else {
            write_node(
                &mut out,
                &id,
                n,
                &shapes[i],
                &node_labels[i],
                &node_styles[i].1,
                c,
                vis.kinds[i] == Some(NodeKind::Refdoc),
            );
        }
    }
    out.push_str("</g></g></g>");
    // `insertLookDefs`.
    let flood = if theme.name.contains("dark") {
        "#FFFFFF"
    } else {
        "#000000"
    };
    let _ = write!(
        out,
        r##"<defs><filter id="{id}-drop-shadow" height="130%" width="130%"><feDropShadow dx="4" dy="4" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs><defs><filter id="{id}-drop-shadow-small" height="150%" width="150%"><feDropShadow dx="2" dy="2" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs>"##
    );
    if theme.get("useGradient").truthy() {
        let _ = write!(
            out,
            r#"<linearGradient id="{id}-gradient" gradientUnits="objectBoundingBox" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="{}" stop-opacity="1"></stop><stop offset="100%" stop-color="{}" stop-opacity="1"></stop></linearGradient>"#,
            esc(&theme.get("gradientStart").to_js_string()),
            esc(&theme.get("gradientStop").to_js_string())
        );
    }
    if let Some(t) = title {
        let _ = write!(
            out,
            r#"<text text-anchor="middle" x="{}" y="{}" class="agentflowTitleText">{}</text>"#,
            js(title_x),
            js(title_y),
            esc(t)
        );
    }
    out.push_str("</svg>");
    out
}

#[allow(clippy::too_many_arguments)]
fn write_node(
    out: &mut String,
    id: &str,
    n: &Node,
    shape: &Shape,
    label: &Label,
    label_style: &str,
    c: Point,
    refdoc: bool,
) {
    let classes: String = n.classes.iter().map(|c| format!(" {}", esc(c))).collect();
    let linked = flowchart::write_link_open(out, n);
    let _ = write!(
        out,
        r#"<g class="node default{classes}" id="{id}-agentflow-{}-{}" data-look="neo" transform="translate({}, {})">"#,
        esc(&n.id),
        n.dom_index,
        js(c.x),
        js(c.y)
    );
    if let Some(t) = &n.tooltip {
        let _ = write!(out, "<title>{}</title>", esc(t));
    }
    out.push_str(&shape.svg);
    let min = if label.width > 0.0 { NODE_WRAP } else { 0.0 };
    // `linedWaveEdgedRect` writes its own transform, without a space.
    let sep = if refdoc { "," } else { ", " };
    let _ = write!(
        out,
        r#"<g class="label" style="{}" transform="translate({}{sep}{})"><rect></rect><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
        esc(label_style),
        js(shape.label_dx - label.width / 2.0),
        js(shape.label_dy - label.height / 2.0),
        js(label.width),
        js(label.height),
        label_div(label, Some(NODE_WRAP), min, "", "nodeLabel")
    );
    if linked {
        out.push_str("</a>");
    }
}

#[allow(clippy::too_many_arguments)]
fn write_collapsed(
    out: &mut String,
    id: &str,
    n: &Node,
    shape: &Shape,
    label: &Label,
    label_style: &str,
    c: Point,
    slot: Option<usize>,
) {
    let classes: String = n.classes.iter().map(|c| format!(" {}", esc(c))).collect();
    let _ = write!(out, r#"<g class="node{classes}" id="{id}-{}""#, esc(&n.id));
    if let Some(slot) = slot {
        let _ = write!(out, r#" data-color-id="color-{slot}""#);
    }
    let _ = write!(
        out,
        r#" data-look="neo" transform="translate({}, {})">"#,
        js(c.x),
        js(c.y)
    );
    let (rect, rest) = shape
        .svg
        .split_at(shape.svg.find("</rect>").map_or(0, |i| i + 7));
    out.push_str(rect);
    let _ = write!(
        out,
        r#"<g class="label" style="{}" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}">{}</foreignObject></g>"#,
        esc(label_style),
        js(-label.width / 2.0),
        js(shape.label_dy - label.height / 2.0),
        js(label.width),
        js(label.height),
        label_div(label, Some(NODE_WRAP), 0.0, "", "nodeLabel")
    );
    out.push_str(rest);
    out.push_str("</g>");
}

/// `collapsedGroup` with the `flow` container style.
fn collapsed_shape(label: &Label, style: &str, stroke: &str) -> Shape {
    let (bw, bh) = (label.width, label.height);
    let w = (bw + COLLAPSED_PADDING * 2.0).max(COLLAPSED_MIN_WIDTH);
    let h = bh + SEPARATOR_GAP + INDICATOR_ROW_HEIGHT + COLLAPSED_PADDING * 2.0;
    let (x, y) = (-w / 2.0, -h / 2.0);
    let stroke = esc(stroke);
    let mut svg = format!(
        r#"<rect class="basic label-container flow-collapsed" style="{}" rx="10" ry="10" x="{}" y="{}" width="{}" height="{}" fill="none" stroke="{stroke}" stroke-width="0.75px"></rect>"#,
        esc(style),
        js(x),
        js(y),
        js(w),
        js(h)
    );
    let sep = y + COLLAPSED_PADDING + bh + SEPARATOR_GAP;
    let _ = write!(
        svg,
        r#"<line class="collapsed-separator" x1="{}" y1="{}" x2="{}" y2="{}" stroke="{stroke}" stroke-dasharray="3, 3"></line>"#,
        js(x + 8.0),
        js(sep),
        js(x + w - 8.0),
        js(sep)
    );
    for i in -1..=1 {
        let _ = write!(
            svg,
            r#"<circle class="collapsed-indicator" cx="{}" cy="{}" r="2.5" fill="{stroke}"></circle>"#,
            i * 10,
            js(sep + INDICATOR_ROW_HEIGHT / 2.0)
        );
    }
    Shape {
        w,
        h,
        svg,
        label_dx: 0.0,
        label_dy: -(SEPARATOR_GAP + INDICATOR_ROW_HEIGHT) / 2.0,
    }
}

/// `linedWaveEdgedRect` in the neo look: a rough.js polygon with roughness 0.
///
/// rough.js still draws each side as two curves whose control points sit at
/// a random fraction of the side (`Math.random`), so Mermaid's output varies
/// between runs; the fraction is fixed here.
fn refdoc_shape(label: &Label, style: &str, theme: &Theme) -> Shape {
    let (bw, bh) = (label.width, label.height);
    let w = bw + 32.0;
    let h = bh + 24.0;
    let wave = h / 4.0;
    let fh = h + wave;
    let x1 = -w / 2.0 - (w / 2.0) * 0.1;
    let x2 = w / 2.0 + (w / 2.0) * 0.1;
    let mut pts = vec![(x1, -fh / 2.0), (x1, fh / 2.0)];
    // `generateFullSineWavePoints(x1, fh/2, x2, fh/2, wave, 0.8)`.
    let delta = x2 - x1;
    let frequency = 2.0 * std::f64::consts::PI / (delta / 0.8);
    for i in 0..=50 {
        let t = f64::from(i) / 50.0;
        let x = x1 + t * delta;
        pts.push((x, fh / 2.0 + wave * (frequency * (x - x1)).sin()));
    }
    pts.extend([
        (x2, -fh / 2.0),
        (x1, -fh / 2.0),
        (-w / 2.0, -fh / 2.0),
        (-w / 2.0, (fh / 2.0) * 1.1),
        (-w / 2.0, -fh / 2.0),
    ]);
    let mut fill_d = String::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        let _ = write!(
            fill_d,
            "{}{} {}",
            if i == 0 { "M" } else { " L" },
            js(*x),
            js(*y)
        );
    }
    let mut stroke_d = String::new();
    for i in 0..pts.len() {
        let (ax, ay) = pts[i];
        let (bx, by) = pts[(i + 1) % pts.len()];
        for _ in 0..2 {
            let d = 0.3;
            let _ = write!(
                stroke_d,
                "{}M{} {} C{} {}, {} {}, {} {}",
                if stroke_d.is_empty() { "" } else { " " },
                js(ax),
                js(ay),
                js(ax + (bx - ax) * d),
                js(ay + (by - ay) * d),
                js(ax + 2.0 * (bx - ax) * d),
                js(ay + 2.0 * (by - ay) * d),
                js(bx),
                js(by)
            );
        }
    }
    let style = esc(style);
    let svg = format!(
        r#"<g class="basic label-container outer-path" transform="translate(0,{})"><path d="{fill_d}" stroke="none" stroke-width="0" fill="{}" fill-rule="evenodd" style="{style}"></path><path d="{stroke_d}" stroke="{}" stroke-width="1.3" fill="none" stroke-dasharray="0 0" style="{style}"></path></g>"#,
        js(-wave / 2.0),
        esc(&theme.s("mainBkg")),
        esc(&theme.s("nodeBorder")),
    );
    let (y0, y1) = pts
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
            (a.min(p.1), b.max(p.1))
        });
    Shape {
        w: f64::from((x2 - x1) as f32),
        h: f64::from((y1 - y0) as f32),
        svg,
        // The label box's top left is where Mermaid puts it.
        label_dx: -w / 2.0 + 15.0 + (w / 2.0) * 0.1 / 2.0 + bw / 2.0,
        label_dy: -h / 2.0 + 15.0 - wave + bh / 2.0,
    }
}

// ---------------------------------------------------------------------------
// Where links meet node outlines (`outlineAttachPoint` in Mermaid's ELK
// geometry), with Mermaid's arithmetic.

/// The outline a node's `intersect` follows.
enum Outline {
    Rect,
    /// `intersect.polygon` with these points.
    Polygon(Vec<Point>),
}

fn outline(n: &Node, collapsed: bool, s: &Shape, label: &Label) -> Outline {
    if collapsed {
        return Outline::Rect;
    }
    let p = |x: f64, y: f64| Point { x, y };
    let (lw, lh) = (label.width, label.height);
    match n.shape {
        NodeShape::LeanRight => {
            let h = lh + 15.0;
            let w = lw + 30.0;
            Outline::Polygon(vec![
                p(-3.0 * h / 6.0, 0.0),
                p(w, 0.0),
                p(w + 3.0 * h / 6.0, -h),
                p(0.0, -h),
            ])
        }
        NodeShape::Diamond => {
            let side = s.w;
            Outline::Polygon(vec![
                p(side / 2.0, 0.0),
                p(side, -side / 2.0),
                p(side / 2.0, -side),
                p(0.0, -side / 2.0),
            ])
        }
        NodeShape::Hexagon => {
            let h = lh + 70.0;
            let m = h / 3.5;
            let w = lw + 2.0 * m + 32.0;
            Outline::Polygon(vec![
                p(m, 0.0),
                p(w - m, 0.0),
                p(w, -h / 2.0),
                p(w - m, -h),
                p(m, -h),
                p(0.0, -h / 2.0),
            ])
        }
        NodeShape::Subroutine => {
            let w = lw + 28.0;
            let h = lh + 12.0;
            Outline::Polygon(vec![
                p(0.0, 0.0),
                p(w, 0.0),
                p(w, -h),
                p(0.0, -h),
                p(0.0, 0.0),
                p(-8.0, 0.0),
                p(w + 8.0, 0.0),
                p(w + 8.0, -h),
                p(-8.0, -h),
                p(-8.0, 0.0),
            ])
        }
        NodeShape::LinedDocument => {
            // Same points as `refdoc_shape`.
            let w = lw + 32.0;
            let h = lh + 24.0;
            let wave = h / 4.0;
            let fh = h + wave;
            let x1 = -w / 2.0 - (w / 2.0) * 0.1;
            let x2 = w / 2.0 + (w / 2.0) * 0.1;
            let delta = x2 - x1;
            let frequency = 2.0 * std::f64::consts::PI / (delta / 0.8);
            let mut pts = vec![p(x1, -fh / 2.0), p(x1, fh / 2.0)];
            for i in 0..=50 {
                let x = x1 + f64::from(i) / 50.0 * delta;
                pts.push(p(x, fh / 2.0 + wave * (frequency * (x - x1)).sin()));
            }
            pts.extend([
                p(x2, -fh / 2.0),
                p(x1, -fh / 2.0),
                p(-w / 2.0, -fh / 2.0),
                p(-w / 2.0, (fh / 2.0) * 1.1),
                p(-w / 2.0, -fh / 2.0),
            ]);
            Outline::Polygon(pts)
        }
        _ => Outline::Rect,
    }
}

/// V8's `Math.hypot`: scaled, with Kahan summation.
fn hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    let max = a.max(b);
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut compensation = 0.0;
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

/// `intersectLine`.
fn intersect_line(p1: Point, p2: Point, q1: Point, q2: Point) -> Option<Point> {
    let a1 = p2.y - p1.y;
    let b1 = p1.x - p2.x;
    let c1 = p2.x * p1.y - p1.x * p2.y;
    let r3 = a1 * q1.x + b1 * q1.y + c1;
    let r4 = a1 * q2.x + b1 * q2.y + c1;
    if r3 != 0.0 && r4 != 0.0 && r3 * r4 > 0.0 {
        return None;
    }
    let a2 = q2.y - q1.y;
    let b2 = q1.x - q2.x;
    let c2 = q2.x * q1.y - q1.x * q2.y;
    let r1 = a2 * p1.x + b2 * p1.y + c2;
    let r2 = a2 * p2.x + b2 * p2.y + c2;
    if r1.abs() < 1e-6 && r2.abs() < 1e-6 && r1 * r2 > 0.0 {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    Some(Point {
        x: (b1 * c2 - b2 * c1) / denom,
        y: (a2 * c1 - a1 * c2) / denom,
    })
}

/// `node.intersect(point)` for a node centred on `c`.
fn intersect(o: &Outline, c: Point, w: f64, h: f64, point: Point) -> Point {
    match o {
        Outline::Rect => {
            let (dx, dy) = (point.x - c.x, point.y - c.y);
            let (mut hw, mut hh) = (w / 2.0, h / 2.0);
            let (sx, sy);
            if dy.abs() * hw > dx.abs() * hh {
                if dy < 0.0 {
                    hh = -hh;
                }
                sx = if dy == 0.0 { 0.0 } else { hh * dx / dy };
                sy = hh;
            } else {
                if dx < 0.0 {
                    hw = -hw;
                }
                sx = hw;
                sy = if dx == 0.0 { 0.0 } else { hw * dy / dx };
            }
            Point {
                x: c.x + sx,
                y: c.y + sy,
            }
        }
        Outline::Polygon(pts) => {
            let min_x = pts.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
            let min_y = pts.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
            let left = c.x - w / 2.0 - min_x;
            let top = c.y - h / 2.0 - min_y;
            let mut hits: Vec<Point> = (0..pts.len())
                .filter_map(|i| {
                    let (p1, p2) = (pts[i], pts[(i + 1) % pts.len()]);
                    intersect_line(
                        c,
                        point,
                        Point {
                            x: left + p1.x,
                            y: top + p1.y,
                        },
                        Point {
                            x: left + p2.x,
                            y: top + p2.y,
                        },
                    )
                })
                .collect();
            if hits.is_empty() {
                return c;
            }
            let d = |p: &Point| {
                let (dx, dy) = (p.x - point.x, p.y - point.y);
                (dx * dx + dy * dy).sqrt()
            };
            // A stable sort, as `Array.prototype.sort`.
            hits.sort_by(|p, q| d(p).total_cmp(&d(q)));
            hits[0]
        }
    }
}

fn inside_outline(o: &Outline, c: Point, w: f64, h: f64, probe: Point) -> bool {
    let crossing = intersect(o, c, w, h, probe);
    hypot(probe.x - c.x, probe.y - c.y) <= hypot(crossing.x - c.x, crossing.y - c.y) + 1e-9
}

/// `outlineAttachPoint`: bisects along the departure axis, from the centre
/// line to the port on the bounding box.
fn attach(o: &Outline, c: Point, w: f64, h: f64, port: Point, next: Point) -> Option<Point> {
    let (dx, dy) = (next.x - port.x, next.y - port.y);
    if dx == 0.0 && dy == 0.0 || dx.abs() > 1e-6 && dy.abs() > 1e-6 {
        return None;
    }
    let horizontal = dx.abs() > dy.abs();
    let along = |t: f64| {
        if horizontal {
            Point { x: t, y: port.y }
        } else {
            Point { x: port.x, y: t }
        }
    };
    let (mut inner, mut outer) = if horizontal {
        (c.x, port.x)
    } else {
        (c.y, port.y)
    };
    if !inside_outline(o, c, w, h, along(inner)) {
        return None;
    }
    if inside_outline(o, c, w, h, along(outer)) {
        return Some(port);
    }
    for _ in 0..20 {
        let mid = (inner + outer) / 2.0;
        if inside_outline(o, c, w, h, along(mid)) {
            inner = mid;
        } else {
            outer = mid;
        }
    }
    Some(along(inner))
}

// ---------------------------------------------------------------------------
// Path length, as Chromium's `getTotalLength` measures it in single precision

/// The length of a path made of `M`, `L` and `Q` commands with absolute
/// coordinates, or `None` for anything else.
fn path_length(d: &str) -> Option<f64> {
    let mut cmds: Vec<(char, Vec<f32>)> = Vec::new();
    let mut num = String::new();
    let flush = |num: &mut String, cmds: &mut Vec<(char, Vec<f32>)>| -> Option<()> {
        if !num.is_empty() {
            let v: f64 = num.parse().ok()?;
            cmds.last_mut()?.1.push(v as f32);
            num.clear();
        }
        Some(())
    };
    for c in d.chars() {
        match c {
            'M' | 'L' | 'Q' => {
                flush(&mut num, &mut cmds)?;
                cmds.push((c, Vec::new()));
            }
            ',' | ' ' => flush(&mut num, &mut cmds)?,
            '-' if !num.is_empty() && !num.ends_with('e') => {
                flush(&mut num, &mut cmds)?;
                num.push(c);
            }
            '0'..='9' | '.' | '-' | 'e' | '+' => num.push(c),
            _ => return None,
        }
    }
    flush(&mut num, &mut cmds)?;
    let mut total = 0f32;
    let mut at = (0f32, 0f32);
    for (c, v) in cmds {
        match (c, v.as_slice()) {
            ('M', [x, y]) => at = (*x, *y),
            ('L', [x, y]) => {
                total += sk_distance(at, (*x, *y));
                at = (*x, *y);
            }
            ('Q', [cx, cy, x, y]) => {
                total += quad_len([at, (*cx, *cy), (*x, *y)]);
                at = (*x, *y);
            }
            _ => return None,
        }
    }
    Some(f64::from(total))
}

fn sk_distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    (dx * dx + dy * dy).sqrt()
}

/// Length of a quadratic curve. Chromium's own approximation is not
/// reproduced: this is the exact length, which it is within 1e-4 of.
fn quad_len(p: [(f32, f32); 3]) -> f32 {
    let pt = |(x, y): (f32, f32)| Point {
        x: f64::from(x),
        y: f64::from(y),
    };
    let (a, c, b) = (pt(p[0]), pt(p[1]), pt(p[2]));
    let at = |t: f64| Point {
        x: (1.0 - t).powi(2) * a.x + 2.0 * (1.0 - t) * t * c.x + t * t * b.x,
        y: (1.0 - t).powi(2) * a.y + 2.0 * (1.0 - t) * t * c.y + t * t * b.y,
    };
    let steps = 256;
    (0..steps)
        .map(|i| dist(at(f64::from(i) / 256.0), at(f64::from(i + 1) / 256.0)))
        .sum::<f64>() as f32
}

// ---------------------------------------------------------------------------
// Styles

/// Mermaid's agentflow `getStyles` (`styles.ts`), with the shared base rules.
fn stylesheet(fc: &Flowchart, theme: &Theme, options: &RenderOptions) -> String {
    let svg_id = format!("#{}", options.id_prefix);
    let look = fc.config.look.as_deref().unwrap_or("neo");
    let o = StyleOptions {
        theme,
        look,
        svg_id: &svg_id,
    };
    let text = || {
        let v = theme.get("nodeTextColor");
        if v.truthy() {
            v.to_js_string()
        } else {
            theme.s("textColor")
        }
    };
    let stroke = |default: &str| match theme.get("strokeWidth") {
        v if v.is_nullish() => default.to_string(),
        v => v.to_js_string(),
    };
    let diagram = fill(STYLES, &o, &mut |expr| match expr {
        "genColor(options)" => palette_rules(theme, look),
        "options.nodeTextColor || options.textColor" => text(),
        "options.strokeWidth ?? 1" => stroke("1"),
        "options.strokeWidth ?? 2" => stroke("2"),
        "fade(options.edgeLabelBackground, 0.5)" => {
            let c = theme.s("edgeLabelBackground");
            color::rgba(
                color::channel(&c, 'r'),
                color::channel(&c, 'g'),
                color::channel(&c, 'b'),
                0.5,
            )
        }
        "getIconStyles()" => ICON_STYLES.to_string(),
        e => panic!("agentflow style {e}"),
    });
    styles::stylesheet(&o, &diagram, &styles::user_styles(&fc.config))
}

/// `genColor`: one rule per node kind, then one per container slot, only for
/// the colour themes.
fn palette_rules(theme: &Theme, look: &str) -> String {
    if !matches!(theme.name.as_str(), "redux-color" | "redux-dark-color") {
        return String::new();
    }
    let list = |name: &str| match theme.get(name) {
        V::Arr(a) => a.iter().map(V::to_js_string).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let borders = list("borderColorArray");
    if borders.is_empty() {
        return String::new();
    }
    let fills = list("bkgColorArray");
    let look = if !look.is_empty()
        && look
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        look
    } else {
        "classic"
    };
    let border = |slot: usize| &borders[slot % borders.len()];
    let fill = |slot: usize| {
        if fills.is_empty() {
            String::new()
        } else {
            format!("fill: {};", fills[slot % fills.len()])
        }
    };
    let mut out = String::new();
    for (slot, kind) in KINDS.iter().enumerate() {
        let sel = format!("[data-look=\"{look}\"].node.af-kind-{}", kind.name());
        let _ = write!(
            out,
            "\n\n    {sel} rect,\n    {sel} path,\n    {sel} polygon {{\n      stroke: {};\n      {}\n    }}\n",
            border(slot),
            fill(slot)
        );
    }
    let len = borders.len();
    let count = len.saturating_sub(KINDS.len()).max(1);
    for i in 0..count {
        let slot = (KINDS.len() + i % count) % len;
        let expanded = format!("[data-look=\"{look}\"][data-color-id=\"color-{slot}\"].cluster");
        let collapsed = format!("[data-look=\"{look}\"][data-color-id=\"color-{slot}\"].node");
        let _ = write!(
            out,
            "\n\n    {expanded} rect, {collapsed} rect,\n    {expanded} path, {collapsed} path {{\n      stroke: {};\n      {}\n    }}\n",
            border(slot),
            fill(slot)
        );
    }
    out
}

// ---------------------------------------------------------------------------
// Graph

fn visible_graph(agent: &Agentflow) -> Visible {
    let mut graph = agent.graph.clone();
    let original = &agent.graph;
    let collapsed: Vec<bool> = original
        .subgraphs
        .iter()
        .map(|s| {
            agent
                .metadata
                .get(&s.id)
                .and_then(|m| m.get("view"))
                .and_then(Value::as_str)
                == Some("collapsed")
        })
        .collect();
    let top_collapsed = |mut parent: Option<usize>| {
        let mut visible = None;
        while let Some(i) = parent {
            if collapsed[i] {
                visible = Some(i);
            }
            parent = original.subgraphs[i].parent;
        }
        visible
    };

    graph.nodes.clear();
    graph.subgraphs.clear();
    let mut vis_collapsed = Vec::new();
    let mut kinds = Vec::new();
    let mut node_order = Vec::new();
    let mut cluster_order = Vec::new();
    let mut flow_ends = vec![None; original.subgraphs.len()];
    let mut node_ends = Vec::with_capacity(original.nodes.len());
    let order = container_order(original);
    for (i, group) in original.subgraphs.iter().enumerate() {
        if top_collapsed(group.parent).is_some() {
            continue;
        }
        if collapsed[i] {
            flow_ends[i] = Some(EdgeEnd::Node(graph.nodes.len()));
            graph.nodes.push(Node {
                id: group.id.clone(),
                label: group.title.clone(),
                label_type: group.label_type,
                shape: NodeShape::Rect,
                classes: group.classes.clone(),
                styles: group.styles.clone(),
                subgraph: group.parent,
                ..Node::default()
            });
            vis_collapsed.push(true);
            kinds.push(None);
            node_order.push(order[i]);
        } else {
            flow_ends[i] = Some(EdgeEnd::Subgraph(graph.subgraphs.len()));
            graph.subgraphs.push(group.clone());
            cluster_order.push(order[i]);
        }
    }
    for (i, group) in original.subgraphs.iter().enumerate() {
        if let Some(ancestor) = top_collapsed(group.parent) {
            flow_ends[i] = flow_ends[ancestor];
        }
    }
    for node in &original.nodes {
        if let Some(ancestor) = top_collapsed(node.subgraph) {
            node_ends.push(flow_ends[ancestor].unwrap());
        } else {
            let mut node = node.clone();
            let kind = agent.kinds.get(&node.id).copied();
            if let Some(kind) = kind {
                node.classes.push(format!("af-kind-{}", kind.name()));
            }
            node_ends.push(EdgeEnd::Node(graph.nodes.len()));
            graph.nodes.push(node);
            vis_collapsed.push(false);
            kinds.push(kind);
            node_order.push(0);
        }
    }
    let parent = |old: Option<usize>| match old.and_then(|i| flow_ends[i]) {
        Some(EdgeEnd::Subgraph(i)) => Some(i),
        _ => None,
    };
    for node in &mut graph.nodes {
        node.subgraph = parent(node.subgraph);
    }
    for group in &mut graph.subgraphs {
        group.parent = parent(group.parent);
    }
    let endpoint = |e: EdgeEnd| match e {
        EdgeEnd::Node(i) => node_ends[i],
        EdgeEnd::Subgraph(i) => flow_ends[i].unwrap(),
    };
    let elk = graph.config.layout.as_deref().unwrap_or("elk") == "elk";
    graph.edges.retain_mut(|edge| {
        let original_loop = edge.from == edge.to;
        edge.from = endpoint(edge.from);
        edge.to = endpoint(edge.to);
        if elk {
            edge.length = 1;
        }
        original_loop || edge.from != edge.to
    });
    Visible {
        fc: graph,
        collapsed: vis_collapsed,
        kinds,
        node_order,
        cluster_order,
    }
}

/// Containers in the order their `flow` lines appear (`containerOrder`).
fn container_order(graph: &Flowchart) -> Vec<usize> {
    let mut children = vec![Vec::new(); graph.subgraphs.len() + 1];
    let root = graph.subgraphs.len();
    for (i, subgraph) in graph.subgraphs.iter().enumerate() {
        children[subgraph.parent.unwrap_or(root)].push(i);
    }
    let mut stack: Vec<_> = children[root].iter().rev().copied().collect();
    let mut order = vec![0; root];
    let mut ordinal = 0;
    while let Some(i) = stack.pop() {
        order[i] = ordinal;
        ordinal += 1;
        stack.extend(children[i].iter().rev().copied());
    }
    order
}
