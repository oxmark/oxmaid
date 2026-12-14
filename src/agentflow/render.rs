//! Agentflow rendering, as Mermaid 12.3's `agentflow` renderer draws it: the
//! flowchart `neo` drawing with Agentflow's stylesheet, markers, flow
//! containers, collapsed flows and reference documents. The layout is the
//! `LayoutData` of Agentflow's `getData()` run through Mermaid's ELK glue
//! (`crate::elk::mermaid`), drawn as `rendering-util/render.ts` paints it.

use crate::browser_math::{BrowserMath, BrowserMath64};
use std::collections::HashMap;
use std::fmt::Write;

use super::{Agentflow, NodeKind};
use crate::color;
use crate::config::Value;
use crate::elk::mermaid::geometry::hypot;
use crate::elk::mermaid::line_hops;
use crate::elk::mermaid::line_jump::{rewrite_dasharray_style, RenderedEdgePath};
use crate::elk::mermaid::{
    self, Edge as MEdge, ElkConfig, LayoutData, Node as MNode, OptValue, Outline as MOutline, Size,
    P,
};
use crate::elk::{base64, js, points_json, pull, Rect};
use crate::flowchart::neo::{
    build_label, class_props, label_div, marker_gap, marker_name, shape, split_styles, style_attr,
    Label, Shape, EDGE_WRAP, MARKERS, NODE_WRAP, VIEW_PADDING,
};
use crate::flowchart::path_length::chromium_length;
use crate::flowchart::{self, Arrow, Direction, EdgeEnd, Flowchart, Node, NodeShape, Stroke};
use crate::layered::mermaid as layered_mermaid;
use crate::layered::route_path::RoutedEdge;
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
    let theme = Theme::resolve(&vis.fc.config, "agentflow");
    crate::flowchart::neo::with_theme_font(&theme, &vis.fc.config, || {
        render_themed(agent, &vis, &theme, options)
    })
}

fn render_themed(
    agent: &Agentflow,
    vis: &Visible,
    theme: &Theme,
    options: &RenderOptions,
) -> String {
    let fc = &vis.fc;
    let id = esc(&options.id_prefix);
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
    let hd = flowchart::hand_drawn::Hd::of(fc);
    let shapes: Vec<Shape> = (0..fc.nodes.len())
        .map(|i| {
            let (style, _) = &node_styles[i];
            let label = &node_labels[i];
            if let Some(hd) = &hd {
                return if vis.collapsed[i] {
                    hd_collapsed_shape(label, &flow_stroke, hd)
                } else if vis.kinds[i] == Some(NodeKind::Refdoc) {
                    hd_refdoc_shape(label, theme, hd)
                } else {
                    let st = flowchart::hand_drawn::NodeStyles::new(fc, &fc.nodes[i], style);
                    flowchart::hand_drawn::shape(fc.nodes[i].shape, label, &st, hd)
                };
            }
            if vis.collapsed[i] {
                collapsed_shape(label, style, &flow_stroke)
            } else if vis.kinds[i] == Some(NodeKind::Refdoc) {
                refdoc_shape(label, style, theme, fc.config.hand_drawn_seed())
            } else {
                let mut s = shape(fc.nodes[i].shape, label, style);
                // `getBBox` answers in single precision.
                s.w = f64::from(s.w as f32);
                s.h = f64::from(s.h as f32);
                s
            }
        })
        .collect();
    let grid = fc.config.layout.as_deref() == Some("grid");
    // grid: edge labels are helper nodes, measured as node labels.
    let edge_wrap = if grid { NODE_WRAP } else { EDGE_WRAP };
    let edge_labels: Vec<Option<Label>> = fc
        .edges
        .iter()
        .map(|e| {
            e.label
                .as_ref()
                .filter(|l| !grid || !l.is_empty())
                .map(|l| build_label(l, e.label_type, edge_wrap, 0.0))
        })
        .collect();
    let cluster_labels: Vec<Label> = fc
        .subgraphs
        .iter()
        .map(|s| build_label(&s.title, s.label_type, f64::INFINITY, 0.0))
        .collect();

    // Layout: the `LayoutData` Mermaid's `getData()` builds, laid out by
    // Mermaid's ELK glue.
    let outlines: Vec<Outline> = (0..fc.nodes.len())
        .map(|i| {
            let n = &fc.nodes[i];
            if hd.is_some() && !vis.collapsed[i] {
                if vis.kinds[i] == Some(NodeKind::Refdoc) {
                    let pts = hd_refdoc_points(node_labels[i].width, node_labels[i].height).0;
                    return Outline::Polygon(pts.iter().map(|&(x, y)| Point { x, y }).collect());
                }
                if let Some(o) =
                    flowchart::hand_drawn::outline(n.shape, &node_labels[i], &shapes[i])
                {
                    return Outline::Hd(o);
                }
            }
            outline(n, vis.collapsed[i], &shapes[i], &node_labels[i])
        })
        .collect();
    // What each node draws, around its center, for the bounding box.
    let extents: Vec<[f64; 4]> = (0..fc.nodes.len())
        .map(|i| {
            let (w, h) = (shapes[i].w, shapes[i].h);
            if vis.collapsed[i] {
                [-w / 2.0, -h / 2.0, w / 2.0, h / 2.0]
            } else if vis.kinds[i] == Some(NodeKind::Refdoc) {
                let l = &node_labels[i];
                let wave = (l.height + 24.0) / 4.0;
                if let Some((x, y, w, h)) = shapes[i].bbox {
                    return [x, y - wave / 2.0, x + w, y + h - wave / 2.0];
                }
                let pts = refdoc_points(l.width, l.height);
                let (y0, y1) = pts
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                        (a.min(p.1), b.max(p.1))
                    });
                [pts[0].0, y0 - wave / 2.0, -pts[0].0, y1 - wave / 2.0]
            } else if fc.nodes[i].shape == NodeShape::Diamond {
                // `question` draws its polygon half a pixel to the right.
                [-w / 2.0 + 0.5, -h / 2.0, w / 2.0 + 0.5, h / 2.0]
            } else {
                [-w / 2.0, -h / 2.0, w / 2.0, h / 2.0]
            }
        })
        .collect();
    let laid = elk_layout(
        agent,
        vis,
        &shapes,
        &outlines,
        &extents,
        &edge_labels,
        &cluster_labels,
    );
    let node_rects = &laid.node_rects;
    let cluster_rects = &laid.cluster_rects;
    let (mut x0, mut y0, mut x1, y1) = laid.bounds;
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
    // `getBBox` answers in single precision.
    let size = |a: f64, b: f64| f64::from(b as f32 - a as f32);
    let (vw, vh) = (size(x0, x1) + 2.0 * padding, size(y0, y1) + 2.0 * padding);
    let max_width = fc
        .config
        .lookup("agentflow", "useMaxWidth")
        .and_then(Value::as_bool)
        != Some(false);
    // The hand-drawn look: the root's groups' boxes (clusters, edge paths,
    // edge labels, nodes), each uniting its children in turn.
    let mut hd_groups: [Option<crate::rough::RectF>; 4] = [None; 4];
    let mut hd_add = |g: usize, r: crate::rough::RectF| {
        hd_groups[g] = Some(hd_groups[g].map_or(r, |b| b.union(r)));
    };

    // SVG.
    let mut out = String::with_capacity(32 * 1024);
    let header = |out: &mut String, vx: f64, vy: f64, vw: f64, vh: f64| {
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
        flowchart::finish_svg_header(out, fc, &id);
    };
    header(&mut out, vx, vy, vw, vh);
    let header_len = out.len();
    out.push_str("<style>");
    // Escaped like the browser serializes SVG `<style>` text.
    crate::dom::escape_text(&stylesheet(fc, theme, options), &mut out);
    out.push_str("</style><g>");
    out.push_str(
        &MARKERS
            .replace("id=\"ID_flowchart-v2-", &format!("id=\"{id}_agentflow-"))
            .replace(" flowchart-v2\"", " agentflow\""),
    );
    out.push_str(&HIERARCHY_MARKERS.replace("id=\"ID_", &format!("id=\"{id}_")));
    out.push_str(r#"<g class="root"><g class="clusters">"#);

    // Clusters, in the order Mermaid paints the laid out nodes.
    for s in laid.paint.iter().filter_map(|p| match *p {
        Paint::Cluster(s) => Some(s),
        Paint::Node(_) => None,
    }) {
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
            r#"<g class="cluster flow-cluster{classes}" id="{id}-{}" data-look="{}""#,
            esc(&sg.id),
            if hd.is_some() { "handDrawn" } else { "neo" },
        );
        if let Some(slot) = color_id(vis.cluster_order[s]) {
            let _ = write!(out, r#" data-color-id="color-{slot}""#);
        }
        if let Some(hd) = &hd {
            // `createContainerGroup`: `rc.path` of the rounded frame, unfilled.
            let p = flowchart::hand_drawn::Paint {
                fill: "none".into(),
                stroke: flow_stroke.clone(),
                stroke_width: "0.75".into(),
                dash: "0 0".into(),
            };
            let mut o = p.options(hd, true);
            o.fill_weight = 0.0;
            let d = crate::rough::path(
                &flowchart::hand_drawn::rounded_rect_path(r.x, r.y, r.w, r.h, 10.0),
                &o,
            );
            out.push_str("><g>");
            flowchart::hand_drawn::write_sets(&mut out, &d, &p);
            out.push_str("</g>");
            if let Some(b) = d.bbox() {
                hd_add(0, crate::rough::RectF::from_f64(b));
            }
            if !sg.title.trim().is_empty() {
                hd_add(
                    0,
                    fo_box(r.x + (r.w - l.width) / 2.0, r.y, l.width, l.height),
                );
            }
        } else {
            let _ = write!(
                out,
                r#"><rect rx="10" ry="10" x="{}" y="{}" width="{}" height="{}" fill="none" stroke="{}" stroke-width="0.75px"></rect>"#,
                js(r.x),
                js(r.y),
                js(r.w),
                js(r.h),
                esc(&flow_stroke)
            );
        }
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

    // Edges are drawn first and written once the line hops are known.
    let mut drawn: Vec<(usize, RenderedEdgePath)> = Vec::new();
    for (k, e) in fc.edges.iter().enumerate() {
        let Some(line) = &laid.edges[k].points else {
            continue;
        };
        if line.len() < 2 {
            continue;
        }
        let d = if let Some(r) = &laid.edges[k].routed {
            r.path.d.clone()
        } else if let Some(d) = &laid.edges[k].d {
            d.clone()
        } else {
            straight_path(line, e, laid.edges[k].curve.as_deref())
        };
        // Chromium measures the path drawn, in single precision.
        let len = f64::from(chromium_length(&d));
        let animated = e.animate || e.animation.is_some();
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
        drawn.push((
            k,
            RenderedEdgePath {
                id: e.id.clone(),
                data_points: Some(line.iter().map(|p| P::new(p.x, p.y)).collect()),
                d,
                style,
            },
        ));
    }
    // `applyElkLineJumps`, after painting.
    let paths: Vec<RenderedEdgePath> = drawn.iter().map(|(_, p)| p.clone()).collect();
    let hops = if grid {
        line_hops::apply_grid_line_jumps(&laid.data, &paths)
    } else {
        line_hops::apply_elk_line_jumps(&laid.data, &paths)
    };
    for hop in hops {
        let path = &mut drawn[hop.path].1;
        if let Some((s, e)) = hop.dasharray {
            let len = f64::from(chromium_length(&hop.d));
            path.style = rewrite_dasharray_style(&path.style, len, s, e);
        }
        path.d = hop.d;
    }
    for (k, path) in &drawn {
        let e = &fc.edges[*k];
        let (thickness, pattern) = match e.stroke {
            Stroke::Normal => ("normal", "solid"),
            Stroke::Thick => ("thick", "solid"),
            Stroke::Dotted => ("normal", "dotted"),
            Stroke::Invisible => ("invisible", "solid"),
        };
        let animation_class = if e.animate || e.animation.is_some() {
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
        let line: Vec<Point> = path
            .data_points
            .iter()
            .flatten()
            .map(|p| Point { x: p.x, y: p.y })
            .collect();
        // The hand-drawn look: `rc.path(linePath, { roughness: 0.3, seed })`.
        let (d, head, transition, style, look) = match &hd {
            Some(hd) => {
                let mut o = crate::rough::Options::default();
                o.roughness = 0.3;
                o.seed = hd.seed;
                let shape = crate::rough::path(&path.d, &o);
                if let Some(b) = shape.bbox() {
                    hd_add(1, crate::rough::RectF::from_f64(b));
                }
                let mut style = String::new();
                for decl in flowchart::link_style_text(fc, e) {
                    style.push(';');
                    style.push_str(decl);
                }
                (
                    shape.sets.first().map(|s| s.to_path()).unwrap_or_default(),
                    r##"stroke="#000" stroke-width="1" fill="none" "##,
                    " transition",
                    style,
                    "handDrawn",
                )
            }
            None => (path.d.clone(), "", "", path.style.clone(), "neo"),
        };
        let _ = write!(
            out,
            r#"<path d="{}" {head}id="{id}-{}" class="edge-thickness-{thickness} edge-pattern-{pattern}{transition} edge-thickness-normal edge-pattern-solid flowchart-link{animation_class}" style="{}" data-edge="true" data-et="edge" data-id="{}" data-points="{}" data-look="{look}""#,
            d,
            esc(&e.id),
            esc(&style),
            esc(&e.id),
            base64(
                match &laid.edges[*k].routed {
                    Some(r) => crate::layered::route_path::points_json(&r.route),
                    None => points_json(&line),
                }
                .as_bytes()
            )
        );
        let trim = |m: &'static str| {
            if hd.is_some() {
                m.trim_end_matches("-margin")
            } else {
                m
            }
        };
        if let Some(m) = marker_name(e.start, false).map(trim) {
            let _ = write!(out, r#" marker-start="url(#{id}_agentflow-{m})""#);
        }
        if let Some(m) = marker_name(e.end, true).map(trim) {
            let _ = write!(out, r#" marker-end="url(#{id}_agentflow-{m})""#);
        }
        out.push_str("></path>");
    }
    out.push_str(r#"</g><g class="edgeLabels">"#);
    // grid: the label helper nodes, painted after the nodes.
    let mut label_nodes = String::new();
    for (k, e) in fc.edges.iter().enumerate() {
        let Some(l) = &edge_labels[k] else {
            continue;
        };
        if let Some(helper) = &laid.edges[k].label_node {
            if let (Some(cx), Some(cy)) = (laid.edges[k].x, laid.edges[k].y) {
                let _ = write!(
                    label_nodes,
                    r#"<g class="label edgeLabel" id="{}" transform="translate({}, {})"><rect width="0.1" height="0.1"></rect><g class="label" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
                    esc(helper),
                    js(cx),
                    js(cy),
                    js(-l.width / 2.0),
                    js(-l.height / 2.0),
                    js(l.width),
                    js(l.height),
                    label_div(l, Some(NODE_WRAP), 0.0, "", "nodeLabel")
                );
            }
            continue;
        }
        let le = &laid.edges[k];
        let (Some(cx), Some(cy)) = (le.x, le.y) else {
            continue;
        };
        if le.points.is_none() {
            continue;
        }
        if hd.is_some() {
            hd_add(
                2,
                fo_box(-l.width / 2.0, -l.height / 2.0, l.width, l.height).translate_attr(cx, cy),
            );
        }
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
    for i in laid.paint.iter().filter_map(|p| match *p {
        Paint::Node(i) => Some(i),
        Paint::Cluster(_) => None,
    }) {
        let n = &fc.nodes[i];
        let c = node_rects[i].center();
        if hd.is_some() {
            let (sh, l) = (&shapes[i], &node_labels[i]);
            let label = fo_box(
                sh.label_dx - l.width / 2.0,
                sh.label_dy - l.height / 2.0,
                l.width,
                l.height,
            );
            let b = hd_box(sh.bbox.map(crate::rough::RectF::from_f64), label);
            hd_add(3, b.translate_attr(c.x, c.y));
        }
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
    out.push_str(&label_nodes);
    out.push_str("</g></g></g>");
    if let Some(r) = hd_groups
        .iter()
        .flatten()
        .copied()
        .reduce(crate::rough::RectF::union)
        .filter(|_| hd.is_some() && title.is_none())
    {
        let (bx, by, bw, bh) = r.to_f64();
        let mut head = String::new();
        header(
            &mut head,
            bx - padding,
            by - padding,
            bw + 2.0 * padding,
            bh + 2.0 * padding,
        );
        out.replace_range(..header_len, &head);
    }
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

/// The path of an ELK route: pulled back for point markers, `linear` or
/// rounded.
fn straight_path(line: &[Point], e: &flowchart::Edge, curve: Option<&str>) -> String {
    let mut pts = line.to_vec();
    let n = pts.len();
    if e.start == Arrow::Point {
        pts[0] = pull(pts[0], pts[1], 4.0);
    }
    if e.end == Arrow::Point {
        pts[n - 1] = pull(pts[n - 1], pts[n - 2], 4.0);
    }
    match curve {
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
            d
        }
        _ => rounded_path(&pts),
    }
}

/// A laid out edge: Mermaid's `edge.points`, `edge.curve` and label center.
#[derive(Default)]
struct LaidEdge {
    points: Option<Vec<Point>>,
    /// grid: the drawn path.
    d: Option<String>,
    /// grid: the label helper node.
    label_node: Option<String>,
    curve: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    /// The `layout: layered` route, drawn by `routePath`.
    routed: Option<RoutedEdge>,
}

/// What Mermaid paints for a laid out node.
#[derive(Clone, Copy)]
enum Paint {
    Cluster(usize),
    Node(usize),
}

/// The ELK layout, read back from Mermaid's `LayoutData`.
struct Laid {
    node_rects: Vec<Rect>,
    cluster_rects: Vec<Option<Rect>>,
    edges: Vec<LaidEdge>,
    /// Clusters and nodes in Mermaid's paint order.
    paint: Vec<Paint>,
    /// The drawing's bounding box: `(x0, y0, x1, y1)`.
    bounds: (f64, f64, f64, f64),
    data: LayoutData,
}

/// `config.elk`, with Mermaid's defaults.
fn elk_config(fc: &Flowchart) -> ElkConfig {
    let raw = fc.config.raw.as_ref();
    let get = |key: &str| raw.and_then(|r| r.path(&format!("elk.{key}")));
    let s = |key: &str, default: Option<&str>| {
        get(key)
            .and_then(Value::as_str)
            .or(default)
            .map(str::to_string)
    };
    let b = |key: &str, default: Option<bool>| get(key).and_then(Value::as_bool).or(default);
    ElkConfig {
        merge_edges: b("mergeEdges", Some(false)),
        straighten_edges: b("straightenEdges", Some(true)),
        line_hops: Some(match get("lineHops") {
            Some(Value::Bool(v)) => OptValue::Bool(*v),
            Some(Value::Str(v)) => OptValue::Str(v.clone()),
            _ => OptValue::Bool(true),
        }),
        preset: s("preset", Some("default")),
        node_placement_strategy: s("nodePlacementStrategy", None),
        node_placement_alignment: s("nodePlacementAlignment", None),
        cycle_breaking_strategy: s("cycleBreakingStrategy", None),
        layering_strategy: s("layeringStrategy", None),
        layering_layer_bound: Some(
            get("layeringLayerBound")
                .and_then(Value::as_f64)
                .unwrap_or(4.0),
        ),
        force_node_model_order: b("forceNodeModelOrder", Some(false)),
        consider_model_order: s("considerModelOrder", Some("NODES_AND_EDGES")),
        keep_entry_node_on_top: b("keepEntryNodeOnTop", Some(false)),
        orient_feedback_edges: b("orientFeedbackEdges", Some(true)),
    }
}

fn direction_name(d: Direction) -> &'static str {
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

/// The Mermaid shape a node is drawn with (`normaliseNodeShapes`).
fn shape_name(n: &Node, collapsed: bool) -> &'static str {
    if collapsed {
        return "collapsedGroup";
    }
    match n.shape {
        NodeShape::Subroutine => "subroutine",
        NodeShape::LeanRight => "lean-right",
        NodeShape::Diamond => "diamond",
        NodeShape::LinedDocument => "lin-doc",
        NodeShape::Hexagon => "hexagon",
        _ => "roundedRect",
    }
}

/// Builds the `LayoutData` of Mermaid's agentflow `getData()` (groups in
/// reverse completion order, then the vertices, then the edges) and lays it
/// out with Mermaid's ELK glue.
fn elk_layout(
    agent: &Agentflow,
    vis: &Visible,
    shapes: &[Shape],
    outlines: &[Outline],
    extents: &[[f64; 4]],
    edge_labels: &[Option<Label>],
    cluster_labels: &[Label],
) -> Laid {
    let fc = &vis.fc;
    let grid = fc.config.layout.as_deref() == Some("grid");
    let wrap = fc
        .config
        .lookup("flowchart", "wrappingWidth")
        .and_then(Value::as_f64)
        .unwrap_or(NODE_WRAP);
    let parent_id = |s: Option<usize>| s.map(|s| fc.subgraphs[s].id.clone());
    let mut nodes: Vec<MNode> = Vec::new();
    let mut ids: Vec<(String, Paint)> = Vec::new();
    // Containers, last completed first: open ones as groups, collapsed ones
    // as nodes.
    for group in agent.graph.subgraphs.iter().rev() {
        if let Some(s) = fc.subgraphs.iter().position(|g| g.id == group.id) {
            let sg = &fc.subgraphs[s];
            let l = &cluster_labels[s];
            nodes.push(MNode {
                id: sg.id.clone(),
                parent_id: parent_id(sg.parent),
                is_group: true,
                shape: Some("flowGroup".into()),
                label: Some(sg.title.clone()),
                padding: Some(8.0),
                label_bbox: Some(Size {
                    width: l.width,
                    height: l.height,
                }),
                dir: sg.direction.map(|d| direction_name(d).to_string()),
                grid: grid_meta(agent, &sg.id),
                ..MNode::default()
            });
            ids.push((sg.id.clone(), Paint::Cluster(s)));
        } else if let Some(i) =
            (0..fc.nodes.len()).find(|&i| vis.collapsed[i] && fc.nodes[i].id == group.id)
        {
            let mut node = leaf(fc, i, true, &shapes[i], &outlines[i], wrap);
            node.grid = grid_meta(agent, &node.id);
            nodes.push(node);
            ids.push((fc.nodes[i].id.clone(), Paint::Node(i)));
        }
    }
    for i in (0..fc.nodes.len()).filter(|&i| !vis.collapsed[i]) {
        let mut node = leaf(fc, i, false, &shapes[i], &outlines[i], wrap);
        node.grid = grid_meta(agent, &node.id);
        nodes.push(node);
        ids.push((fc.nodes[i].id.clone(), Paint::Node(i)));
    }
    let end_id = |e: EdgeEnd| match e {
        EdgeEnd::Node(i) => fc.nodes[i].id.clone(),
        EdgeEnd::Subgraph(s) => fc.subgraphs[s].id.clone(),
    };
    let edges: Vec<MEdge> = fc
        .edges
        .iter()
        .zip(edge_labels)
        .map(|(e, l)| MEdge {
            id: e.id.clone(),
            start: Some(end_id(e.from)),
            end: Some(end_id(e.to)),
            label: Some(e.label.clone().unwrap_or_default()),
            width: l.as_ref().map(|l| l.width),
            height: l.as_ref().map(|l| l.height),
            arrow_type_start: Some(arrow_type(e.start).into()),
            arrow_type_end: Some(arrow_type(e.end).into()),
            ..MEdge::default()
        })
        .collect();
    let mut data = LayoutData {
        nodes,
        edges,
        direction: Some(direction_name(fc.direction).into()),
        elk: Some(elk_config(fc)),
        flowchart_wrapping_width: Some(wrap),
        algorithm: Some(if grid { "grid" } else { "elk.layered" }.into()),
        grid: grid
            .then(|| fc.config.raw.as_ref().and_then(|r| r.get("grid")).cloned())
            .flatten(),
        ..LayoutData::default()
    };
    // `layout: layered`: the routed edges, by `data.edges` index. Where the
    // glue fails Mermaid falls back to dagre; this falls back to ELK.
    let mut routed: Option<Vec<Option<RoutedEdge>>> = None;
    if fc.config.layout.as_deref() == Some("layered") {
        let raw = fc.config.raw.as_ref();
        // `getData`: `minlen: rawEdge.length`, and the curve of the edge,
        // the diagram, or `flowchart.curve`.
        let flow_curve = fc
            .config
            .lookup("flowchart", "curve")
            .and_then(|v| v.as_str());
        for (d, e) in data.edges.iter_mut().zip(&fc.edges) {
            d.render.minlen = Some(e.length as f64);
            d.curve = e
                .curve
                .as_deref()
                .or(fc.default_curve.as_deref())
                .or(flow_curve)
                .map(str::to_string);
        }
        // `renderer.ts`: `conf?.nodeSpacing || 50`.
        let settings = layered_mermaid::Settings::from_config(
            raw,
            layered_mermaid::or_50(raw, "agentflow.nodeSpacing"),
            layered_mermaid::or_50(raw, "agentflow.rankSpacing"),
        );
        if let Ok(routes) = layered_mermaid::run(&mut data, &settings) {
            data.elk = Some(layered_mermaid::line_hops_config(raw));
            routed = Some(layered_mermaid::routed_edges(&data, routes));
        } else {
            for d in &mut data.edges {
                d.render.minlen = None;
                d.curve = None;
            }
        }
    }
    let mut painted = Vec::new();
    let ok = if grid {
        match crate::grid::lay_out(&mut data, |k| {
            edge_labels.get(k)?.as_ref().map(|l| (l.width, l.height))
        }) {
            Ok(p) => {
                painted = p;
                true
            }
            Err(_) => false,
        }
    } else {
        routed.is_some() || mermaid::layout(&mut data).is_ok()
    };
    let label_centers: HashMap<&str, (Option<f64>, Option<f64>)> = data
        .nodes
        .iter()
        .filter(|n| n.is_edge_label)
        .map(|n| (n.id.as_str(), (n.x, n.y)))
        .collect();
    // `render.ts` `paintOrder` under `layered`.
    let order = if routed.is_some() {
        layered_mermaid::paint_order(&data.nodes)
    } else {
        (0..data.nodes.len()).collect()
    };

    let mut node_rects = vec![Rect::around(Point { x: 0.0, y: 0.0 }, 0.0, 0.0); fc.nodes.len()];
    let mut cluster_rects = vec![None; fc.subgraphs.len()];
    let mut paint = Vec::new();
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut extend = |[a, b, c, d]: [f64; 4]| {
        x0 = x0.min(a);
        y0 = y0.min(b);
        x1 = x1.max(c);
        y1 = y1.max(d);
    };
    for n in order.iter().map(|&k| &data.nodes[k]) {
        let Some(&(_, p)) = ids.iter().find(|(id, _)| *id == n.id) else {
            continue;
        };
        paint.push(p);
        let c = Point {
            x: n.x.unwrap_or(0.0),
            y: n.y.unwrap_or(0.0),
        };
        let r = Rect::around(c, n.width.unwrap_or(0.0), n.height.unwrap_or(0.0));
        if ok {
            // `getBBox` adds up the drawn coordinates in single precision.
            let at = |a: f64, b: f64| f64::from(a as f32 + b as f32);
            extend(match p {
                Paint::Cluster(_) => {
                    // The flow's `<rect>` attributes, as Chromium reads them.
                    let [x, y, w, h] = [r.x, r.y, r.w, r.h].map(crate::svg::css_length);
                    [x, y, x + w, y + h].map(f64::from)
                }
                Paint::Node(i) => {
                    let [a, b, d, e] = extents[i];
                    [at(c.x, a), at(c.y, b), at(c.x, d), at(c.y, e)]
                }
            });
        }
        match p {
            Paint::Cluster(s) => cluster_rects[s] = Some(r),
            Paint::Node(i) => node_rects[i] = r,
        }
    }
    let mut routed = routed.unwrap_or_default().into_iter();
    let laid_edges: Vec<LaidEdge> = data
        .edges
        .iter()
        .zip(edge_labels)
        .enumerate()
        .map(|(k, (e, l))| {
            let painted = painted.get_mut(k).and_then(Option::take);
            let points: Option<Vec<Point>> = match &painted {
                Some(p) => Some(p.points.iter().map(|p| Point { x: p.x, y: p.y }).collect()),
                None if grid => None,
                None => e
                    .points
                    .as_ref()
                    .map(|ps| ps.iter().map(|p| Point { x: p.x, y: p.y }).collect()),
            };
            let (x, y) = match e.label_node_id.as_deref() {
                Some(id) => label_centers.get(id).copied().unwrap_or((None, None)),
                None => (e.x, e.y),
            };
            let routed = routed.next().flatten();
            match &routed {
                Some(r) => r.drawn_points().for_each(|p| extend([p.x, p.y, p.x, p.y])),
                None => {
                    for p in points.iter().flatten() {
                        extend([p.x, p.y, p.x, p.y]);
                    }
                }
            }
            if let (Some(l), Some(x), Some(y)) = (l, x, y) {
                let (hw, hh) = (l.width / 2.0, l.height / 2.0);
                extend([x - hw, y - hh, x + hw, y + hh]);
            }
            LaidEdge {
                points,
                d: painted.map(|p| p.d),
                label_node: e.label_node_id.clone(),
                curve: e.curve.clone(),
                x,
                y,
                routed,
            }
        })
        .collect();
    if !x0.is_finite() {
        (x0, y0, x1, y1) = (0.0, 0.0, 0.0, 0.0);
    }
    let f = |v: f64| f64::from(v as f32);
    let (x0, y0, x1, y1) = (f(x0), f(y0), f(x1), f(y1));
    Laid {
        node_rects,
        cluster_rects,
        edges: laid_edges,
        paint,
        bounds: (x0, y0, x1, y1),
        data,
    }
}

/// The grid cell metadata of a node or flow (`row`, `column`, ...).
fn grid_meta(agent: &Agentflow, id: &str) -> crate::grid::GridItemMeta {
    agent
        .metadata
        .get(id)
        .map_or_else(Default::default, crate::grid::GridItemMeta::from_value)
}

/// A vertex (or a collapsed container) as `addNodeFromVertex` lays it out.
fn leaf(fc: &Flowchart, i: usize, collapsed: bool, s: &Shape, o: &Outline, wrap: f64) -> MNode {
    let n = &fc.nodes[i];
    let p = |p: &Point| P::new(p.x, p.y);
    MNode {
        id: n.id.clone(),
        parent_id: n.subgraph.map(|s| fc.subgraphs[s].id.clone()),
        shape: Some(shape_name(n, collapsed).into()),
        label: Some(n.label.clone()),
        padding: Some(if collapsed { COLLAPSED_PADDING } else { 15.0 }),
        wrapping_width: (!collapsed).then_some(wrap),
        outline: match o {
            Outline::Rect => MOutline::Rect,
            Outline::Polygon(pts) => MOutline::Polygon(pts.iter().map(p).collect()),
            Outline::Hd(o) => o.clone(),
        },
        width: Some(s.w),
        height: Some(s.h),
        ..MNode::default()
    }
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
    let (class, look) = if shape.draw.is_some() {
        ("rough-node", "handDrawn")
    } else {
        ("node", "neo")
    };
    let _ = write!(
        out,
        r#"<g class="{class} default{classes}" id="{id}-agentflow-{}-{}" data-look="{look}" transform="translate({}, {})">"#,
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
    let (class, look) = if shape.draw.is_some() {
        ("rough-node", "handDrawn")
    } else {
        ("node", "neo")
    };
    let _ = write!(
        out,
        r#"<g class="{class}{classes}" id="{id}-{}""#,
        esc(&n.id)
    );
    if let Some(slot) = slot {
        let _ = write!(out, r#" data-color-id="color-{slot}""#);
    }
    let _ = write!(
        out,
        r#" data-look="{look}" transform="translate({}, {})">"#,
        js(c.x),
        js(c.y)
    );
    let (rect, rest) = shape.svg.split_at(
        shape
            .svg
            .find("</rect>")
            .map(|i| i + 7)
            .or_else(|| shape.svg.find("</g>").map(|i| i + 4))
            .unwrap_or(0),
    );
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
        bbox: None,
        draw: None,
        rough_at: None,
    }
}

/// The outline points of `linedWaveEdgedRect` around a label of this size.
fn refdoc_points(bw: f64, bh: f64) -> Vec<(f64, f64)> {
    let w = bw + 32.0;
    let h = bh + 24.0;
    wave_points(w, h, h / 4.0)
}

/// `linedWaveEdgedRect`'s outline points for a box of `w` by `h`.
fn wave_points(w: f64, h: f64, wave: f64) -> Vec<(f64, f64)> {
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
        pts.push((x, fh / 2.0 + wave * (frequency * (x - x1)).browser_sin()));
    }
    pts.extend([
        (x2, -fh / 2.0),
        (x1, -fh / 2.0),
        (-w / 2.0, -fh / 2.0),
        (-w / 2.0, (fh / 2.0) * 1.1),
        (-w / 2.0, -fh / 2.0),
    ]);
    pts
}

/// `linedWaveEdgedRect` in the hand-drawn look: the points, `w`, `h` and
/// the wave's amplitude (the node's padding, 15, around the label).
fn hd_refdoc_points(bw: f64, bh: f64) -> (Vec<(f64, f64)>, f64, f64, f64) {
    let (w, h) = (bw + 30.0, bh + 30.0);
    let wave = h / 8.0;
    (wave_points(w, h, wave), w, h, wave)
}

/// The box `(x, y, w, h)` of a drawing's `getBBox` united with a label box.
fn hd_box(d: Option<crate::rough::RectF>, label: crate::rough::RectF) -> crate::rough::RectF {
    d.map_or(label, |d| d.union(label))
}

/// A `<foreignObject>` box at `(x, y)`, through its group's `translate`.
fn fo_box(x: f64, y: f64, w: f64, h: f64) -> crate::rough::RectF {
    crate::rough::RectF::from_f64((0.0, 0.0, w, h)).translate_attr(x, y)
}

/// `linedWaveEdgedRect` in the hand-drawn look: `rc.polygon` with
/// `userNodeOverrides`, sized by the node group's `getBBox`.
fn hd_refdoc_shape(label: &Label, theme: &Theme, hd: &flowchart::hand_drawn::Hd) -> Shape {
    let (bw, bh) = (label.width, label.height);
    let (pts, w, h, wave) = hd_refdoc_points(bw, bh);
    let points: Vec<crate::rough::Point> = pts.iter().map(|&(x, y)| [x, y]).collect();
    let d = crate::rough::polygon(&points, &crate::rough::Options::mermaid_node(1.3, hd.seed));
    let p = flowchart::hand_drawn::Paint {
        fill: theme.s("mainBkg"),
        stroke: theme.s("nodeBorder"),
        stroke_width: "1.3".into(),
        dash: "0 0".into(),
    };
    let mut svg = format!(
        r#"<g class="basic label-container outer-path" transform="translate(0,{})">"#,
        js(-wave / 2.0)
    );
    flowchart::hand_drawn::write_sets_with(&mut svg, &d, &p, true);
    svg.push_str("</g>");
    let (lx, ly) = (
        -w / 2.0 + 15.0 + (w / 2.0) * 0.1 / 2.0,
        -h / 2.0 + 15.0 - wave,
    );
    let outline = d
        .bbox()
        .map(|b| crate::rough::RectF::from_f64(b).translate_attr(0.0, -wave / 2.0));
    let b = hd_box(outline, fo_box(lx, ly, bw, bh));
    Shape {
        w: f64::from(b.w),
        h: f64::from(b.h),
        svg,
        label_dx: lx + bw / 2.0,
        label_dy: ly + bh / 2.0,
        bbox: Some(b.to_f64()),
        draw: Some((w, h)),
        rough_at: None,
    }
}

/// `collapsedGroup` with the `flow` container style, hand-drawn: `rc.path`
/// of the rounded box, unfilled.
fn hd_collapsed_shape(label: &Label, stroke: &str, hd: &flowchart::hand_drawn::Hd) -> Shape {
    let mut s = collapsed_shape(label, "", stroke);
    let (w, h) = (s.w, s.h);
    let p = flowchart::hand_drawn::Paint {
        fill: "none".into(),
        stroke: stroke.to_string(),
        stroke_width: "0.75".into(),
        dash: "0 0".into(),
    };
    let mut o = p.options(hd, true);
    o.fill_weight = 0.0;
    let d = crate::rough::path(
        &flowchart::hand_drawn::rounded_rect_path(-w / 2.0, -h / 2.0, w, h, 10.0),
        &o,
    );
    let mut svg = String::from(r#"<g class="basic label-container flow-collapsed" style="">"#);
    flowchart::hand_drawn::write_sets(&mut svg, &d, &p);
    svg.push_str("</g>");
    let rest = s.svg.find("</rect>").map_or("", |i| &s.svg[i + 7..]);
    svg.push_str(rest);
    let (bw, bh) = (label.width, label.height);
    let mut b = hd_box(
        d.bbox().map(crate::rough::RectF::from_f64),
        fo_box(-bw / 2.0, s.label_dy - bh / 2.0, bw, bh),
    );
    // The separator and the indicator dots.
    let sep = -h / 2.0 + COLLAPSED_PADDING + bh + SEPARATOR_GAP;
    let f = |v: f64| v as f32;
    b = b.union(crate::rough::RectF::from_bounds(
        f(-w / 2.0 + 8.0),
        f(sep),
        f(w / 2.0 - 8.0),
        f(sep),
    ));
    let cy = sep + INDICATOR_ROW_HEIGHT / 2.0;
    for cx in [-10.0, 0.0, 10.0] {
        b = b.union(crate::rough::RectF::from_bounds(
            f(cx - 2.5),
            f(cy - 2.5),
            f(cx + 2.5),
            f(cy + 2.5),
        ));
    }
    s.svg = svg;
    s.w = f64::from(b.w);
    s.h = f64::from(b.h);
    s.bbox = Some(b.to_f64());
    s.draw = Some((w, h));
    s
}

/// `linedWaveEdgedRect` in the neo look: a rough.js polygon with roughness 0.
///
/// rough.js still draws each side as two curves whose control points sit at
/// a random fraction of the side: seeded by `handDrawnSeed`, or `Math.random`
/// (fixed here) without one.
fn refdoc_shape(label: &Label, style: &str, theme: &Theme, seed: i32) -> Shape {
    let (bw, bh) = (label.width, label.height);
    let w = bw + 32.0;
    let h = bh + 24.0;
    let wave = h / 4.0;
    let pts = refdoc_points(bw, bh);
    let (fill_d, stroke_d, bbox) = if seed != 0 {
        // `rc.polygon(points, options)`, seeded.
        let points: Vec<crate::rough::Point> = pts.iter().map(|&(x, y)| [x, y]).collect();
        let shape =
            crate::rough::polygon(&points, &crate::rough::Options::mermaid_classic(1.3, seed));
        let d = |kind| shape.d(kind).unwrap_or_default();
        (
            d(crate::rough::SetKind::FillPath),
            d(crate::rough::SetKind::Path),
            shape.bbox(),
        )
    } else {
        let (fill_d, stroke_d) = refdoc_fixed_paths(&pts);
        (fill_d, stroke_d, None)
    };
    let style = esc(style);
    let svg = format!(
        r#"<g class="basic label-container outer-path" transform="translate(0,{})"><path d="{fill_d}" stroke="none" stroke-width="0" fill="{}" fill-rule="evenodd" style="{style}"></path><path d="{stroke_d}" stroke="{}" stroke-width="1.3" fill="none" stroke-dasharray="0 0" style="{style}"></path></g>"#,
        js(-wave / 2.0),
        esc(&theme.s("mainBkg")),
        esc(&theme.s("nodeBorder")),
    );
    // `getBBox` answers in single precision.
    let f = |v: f64| v as f32;
    let (bw_, bh_) = match bbox {
        Some((_, _, w, h)) => (w, h),
        None => {
            let (x1, x2) = (pts[0].0, pts[pts.len() - 5].0);
            let (y0, y1) = pts
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), p| {
                    (a.min(f(p.1)), b.max(f(p.1)))
                });
            (f64::from(f(x2) - f(x1)), f64::from(y1 - y0))
        }
    };
    Shape {
        w: bw_,
        h: bh_,
        svg,
        // The label box's top left is where Mermaid puts it.
        label_dx: -w / 2.0 + 15.0 + (w / 2.0) * 0.1 / 2.0 + bw / 2.0,
        label_dy: -h / 2.0 + 15.0 - wave + bh / 2.0,
        bbox,
        draw: None,
        rough_at: None,
    }
}

/// The paths of the unseeded outline: rough.js draws each side as two curves
/// whose control points sit at a random fraction of the side
/// (`Math.random`), fixed here.
fn refdoc_fixed_paths(pts: &[(f64, f64)]) -> (String, String) {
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
    (fill_d, stroke_d)
}

/// `generateRoundedPath(points, 5)`.
fn rounded_path(pts: &[Point]) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            let _ = write!(d, "M{},{}", js(p.x), js(p.y));
            continue;
        }
        if i + 1 < pts.len() {
            let (a, b) = (pts[i - 1], pts[i + 1]);
            let (dx1, dy1) = (p.x - a.x, p.y - a.y);
            let (dx2, dy2) = (b.x - p.x, b.y - p.y);
            let (l1, l2) = (hypot(dx1, dy1), hypot(dx2, dy2));
            if l1 >= 1e-5 && l2 >= 1e-5 {
                let (nx1, ny1) = (dx1 / l1, dy1 / l1);
                let (nx2, ny2) = (dx2 / l2, dy2 / l2);
                let angle = (nx1 * nx2 + ny1 * ny2).clamp(-1.0, 1.0).browser_acos();
                if angle >= 1e-5 && (std::f64::consts::PI - angle).abs() >= 1e-5 {
                    let cut = (5.0 / (angle / 2.0).browser_sin())
                        .min(l1 / 2.0)
                        .min(l2 / 2.0);
                    let _ = write!(
                        d,
                        "L{},{}Q{},{} {},{}",
                        js(p.x - nx1 * cut),
                        js(p.y - ny1 * cut),
                        js(p.x),
                        js(p.y),
                        js(p.x + nx2 * cut),
                        js(p.y + ny2 * cut)
                    );
                    continue;
                }
            }
        }
        let _ = write!(d, "L{},{}", js(p.x), js(p.y));
    }
    d
}

// ---------------------------------------------------------------------------
// The outlines nodes clip links with (`node.intersect`).

/// The outline a node's `intersect` follows.
enum Outline {
    Rect,
    /// `intersect.polygon` with these points.
    Polygon(Vec<Point>),
    /// The hand-drawn look's outline, as the flowchart's.
    Hd(MOutline),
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
        NodeShape::LinedDocument => Outline::Polygon(
            refdoc_points(lw, lh)
                .into_iter()
                .map(|(x, y)| p(x, y))
                .collect(),
        ),
        _ => Outline::Rect,
    }
}

// ---------------------------------------------------------------------------
// Styles

/// Mermaid's agentflow `getStyles` (`styles.ts`), with the shared base rules.
fn stylesheet(fc: &Flowchart, theme: &Theme, options: &RenderOptions) -> String {
    let svg_id = crate::css::id_selector(&options.id_prefix);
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
