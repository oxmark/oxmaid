//! `swimlane-beta` diagrams (and `layout: swimlane` flowcharts) as Mermaid
//! 12.3 draws them: the flowchart data prepared for lanes
//! (`prepareLayoutForSwimlanes`, `createEdgeLabelNodes`), the swimlane
//! layout ([`super::lanes`]), then the common painter: lanes and nested
//! subgraphs, links docked on their nodes, nodes and edge-label nodes.

use super::lanes::{self, pt, LEdge, LNode, Layout, Pt};
use super::neo::{
    self, build_label, class_props, label_div, marker_gap, marker_name, split_styles, style_attr,
    write_node, Label, CLUSTER_COLORS, NODE_WRAP,
};
use super::path_length::chromium_length;
use super::{Arrow, Direction, Flowchart, LabelType, NodeShape, Stroke};
use crate::browser_math::{BrowserMath, BrowserMath64};
use crate::dom::js_num as js;
use crate::elk::base64;
use crate::elk::mermaid::intersect::Outline;
use crate::elk::mermaid::line_jump::{
    apply_line_jumps_to_svg, rewrite_dasharray_style, EdgeGeom, JumpStyle, LineJumpConfig,
    RenderedEdgePath,
};
use crate::elk::mermaid::P;
use crate::layout::Point;
use crate::options::RenderOptions;
use crate::svg::esc;
use crate::theme::Theme;
use std::collections::HashMap;
use std::fmt::Write;

const DEFAULT_LANE: &str = "__swimlane_default__";
/// `markerOffsets` of the point, circle and cross arrow heads.
const AXIS_TOLERANCE: f64 = 0.5;
const CORNER_RADIUS: f64 = 5.0;
const VIEW_PADDING: f64 = 8.0;

pub(crate) fn render(fc: &Flowchart, o: &RenderOptions) -> String {
    let look = fc.config.look.as_deref();
    if look == Some("classic") {
        return super::swimlane_legacy::render(fc, o);
    }
    let theme = Theme::resolve(&fc.config, "flowchart");
    neo::with_theme_font(&theme, &fc.config, || render_neo(fc, o, &theme))
}

fn render_neo(fc: &Flowchart, o: &RenderOptions, theme: &Theme) -> String {
    let id = esc(&o.id_prefix);
    let palette = matches!(theme.name.as_str(), "redux-color" | "redux-dark-color");
    let html_labels = fc
        .config
        .lookup("flowchart", "htmlLabels")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let use_max_width = fc
        .config
        .lookup("flowchart", "useMaxWidth")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let direction = match fc.direction {
        Direction::TopBottom => "TB",
        Direction::BottomTop => "BT",
        Direction::LeftRight => "LR",
        Direction::RightLeft => "RL",
    };
    let horizontal = fc.direction.is_horizontal();

    // Node labels, outlines and styles, as `neo` measures them.
    let neo::Measured {
        node_styles,
        node_labels,
        shapes,
        ..
    } = neo::measure(fc);
    // Each shape's `node.intersect`.
    let outlines: Vec<Option<Outline>> = fc
        .nodes
        .iter()
        .zip(&node_labels)
        .zip(&shapes)
        .map(|((n, l), s)| Some(super::elk_layout::outline(n.shape, l, s)))
        .collect();

    // `getData`: subgraphs (last closed first), then vertices.
    let declared = neo::declaration_order(fc);
    let mut nodes: Vec<LNode> = Vec::new();
    let mut color_index: HashMap<String, usize> = HashMap::new();
    let mut subgraph_of: HashMap<String, usize> = HashMap::new();
    for s in (0..fc.subgraphs.len()).rev() {
        let sg = &fc.subgraphs[s];
        color_index.insert(sg.id.clone(), declared[s]);
        subgraph_of.insert(sg.id.clone(), s);
        nodes.push(LNode {
            id: sg.id.clone(),
            is_group: true,
            parent_id: sg.parent.map(|p| fc.subgraphs[p].id.clone()),
            padding: Some(8.0),
            shape: if sg.parent.is_none() {
                "swimlane".into()
            } else {
                "rect".into()
            },
            ..LNode::default()
        });
    }
    let mut vertex_of: HashMap<String, usize> = HashMap::new();
    for (i, n) in fc.nodes.iter().enumerate() {
        vertex_of.insert(n.id.clone(), i);
        nodes.push(LNode {
            id: n.id.clone(),
            parent_id: n.subgraph.map(|s| fc.subgraphs[s].id.clone()),
            // `updateNodeBounds`: the outline's `getBBox`, in floats.
            width: Some(f64::from(shapes[i].w as f32)),
            height: Some(f64::from(shapes[i].h as f32)),
            shape: match n.shape {
                NodeShape::Diamond => "diamond".into(),
                NodeShape::Hexagon => "hexagon".into(),
                other => other.name().into(),
            },
            ..LNode::default()
        });
    }
    // Loose nodes go to a synthesized lane, drawn last.
    let default_color = fc.subgraphs.len();
    if nodes.iter().any(|n| !n.is_group && n.parent_id.is_none()) {
        for n in nodes
            .iter_mut()
            .filter(|n| !n.is_group && n.parent_id.is_none())
        {
            n.parent_id = Some(DEFAULT_LANE.into());
        }
        nodes.push(LNode {
            id: DEFAULT_LANE.into(),
            is_group: true,
            padding: Some(20.0),
            shape: "swimlane".into(),
            ..LNode::default()
        });
    }

    // `createEdgeLabelNodes`: a node per labeled link, in the target's lane
    // when the link crosses lanes.
    let parent_of: HashMap<String, Option<String>> = nodes
        .iter()
        .map(|n| (n.id.clone(), n.parent_id.clone()))
        .collect();
    let mut edges: Vec<LEdge> = Vec::new();
    let mut extra_edges: Vec<LEdge> = Vec::new();
    let mut label_nodes: Vec<LNode> = Vec::new();
    let mut edge_labels: HashMap<String, (usize, Label)> = HashMap::new();
    for (k, e) in fc.edges.iter().enumerate() {
        let start = fc.end_id(e.from).to_string();
        let end = fc.end_id(e.to).to_string();
        let mut edge = LEdge {
            id: e.id.clone(),
            start: start.clone(),
            end: end.clone(),
            curve: e.curve.clone(),
            source: Some(k),
            ..LEdge::default()
        };
        if let Some(text) = e.label.as_deref().filter(|t| !t.is_empty()) {
            if let (Some(sp), Some(tp)) = (parent_of.get(&start), parent_of.get(&end)) {
                let label_id = format!("edge-label-{start}-{end}-{}", e.id);
                let lane = if sp != tp { tp.clone() } else { sp.clone() };
                let label = build_label(text, e.label_type, NODE_WRAP, 0.0);
                label_nodes.push(LNode {
                    id: label_id.clone(),
                    parent_id: lane,
                    width: Some(label.width),
                    height: Some(label.height),
                    shape: "labelRect".into(),
                    is_edge_label: true,
                    ..LNode::default()
                });
                edge_labels.insert(label_id.clone(), (k, label));
                edge.label_node_id = Some(label_id.clone());
                extra_edges.push(LEdge {
                    id: format!("{}-to-label", e.id),
                    start: start.clone(),
                    end: label_id.clone(),
                    is_layout_only: true,
                    ..LEdge::default()
                });
                extra_edges.push(LEdge {
                    id: format!("{}-from-label", e.id),
                    start: label_id,
                    end: end.clone(),
                    is_layout_only: true,
                    ..LEdge::default()
                });
            }
        }
        edges.push(edge);
    }
    nodes.extend(label_nodes);
    edges.extend(extra_edges);

    let swimlane_flag = |key: &str, default: bool| {
        fc.config
            .lookup("swimlane", key)
            .and_then(|v| v.as_bool())
            .unwrap_or(default)
    };
    let spacing = |key: &str| {
        fc.config
            .raw
            .as_ref()
            .and_then(|r| r.path(&format!("flowchart.{key}")))
            .and_then(|v| v.as_f64())
            .filter(|v| *v != 0.0)
            .unwrap_or(50.0)
    };
    let mut layout = Layout {
        nodes,
        edges,
        direction: direction.into(),
        node_gap: spacing("nodeSpacing"),
        layer_gap: spacing("rankSpacing"),
        ignore_cross_lane_edges: swimlane_flag("ignoreCrossLaneEdges", true),
        optimize_ranks_by_crossings: swimlane_flag("optimizeRanksByCrossings", true),
        automatic_lane_ordering: swimlane_flag("automaticLaneOrdering", false),
    };
    lanes::run_layout_core(&mut layout);

    let mut bbox = BBox::default();
    let by_id = layout.index();
    let cluster_bkg = theme.s("clusterBkg");
    // The hand-drawn look draws lanes and links with rough.js.
    let hd_seed =
        (fc.config.look.as_deref() == Some("handDrawn")).then(|| fc.config.hand_drawn_seed());
    let look = if hd_seed.is_some() {
        "handDrawn"
    } else {
        "neo"
    };
    let cluster_border = theme.s("clusterBorder");

    // Clusters, in node order.
    let mut clusters = String::new();
    for n in layout.nodes.iter().filter(|n| n.is_group) {
        let (Some(x), Some(y), Some(w), Some(h)) = (n.x, n.y, n.width, n.height) else {
            continue;
        };
        let sg = subgraph_of.get(&n.id).map(|&s| &fc.subgraphs[s]);
        let (title, label_type) =
            sg.map_or(("", LabelType::Text), |s| (s.title.as_str(), s.label_type));
        let props: Vec<(String, String)> = sg
            .map(|s| {
                class_props(fc, &s.classes)
                    .filter(|_| true)
                    .chain(s.styles.iter())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let (style, label_style) = split_styles(&props);
        let classes: String = sg
            .map(|s| s.classes.iter().map(|c| format!(" {}", esc(c))).collect())
            .unwrap_or_default();
        let color = if palette {
            let index = color_index.get(&n.id).copied().unwrap_or(default_color);
            format!(r#" data-color-id="color-{}""#, index % CLUSTER_COLORS)
        } else {
            String::new()
        };
        let padding = n.padding.unwrap_or(0.0);
        if n.shape == "swimlane" {
            let text = if html_labels {
                let l = build_label(title, label_type, w, 0.0);
                let (bw, bh) = (l.width, l.height);
                (
                    format!(
                        r#"<foreignObject width="{}" height="{}">{}</foreignObject>"#,
                        js(bw),
                        js(bh),
                        label_div(&l, Some(w), 0.0, "", "nodeLabel").replacen(
                            &format!("max-width: {}px", js(w)),
                            &format!("max-width: {}px", css_num(w)),
                            1
                        )
                    ),
                    bw,
                    bh,
                    None,
                )
            } else {
                // `createText` without `markdown: false`: the title is markdown,
                // and a `\n` the parser turned into a line break stays as typed.
                let raw = if label_type == LabelType::Markdown {
                    title.to_string()
                } else {
                    title.replace('\n', "\\n")
                };
                let l = neo::build_svg_label(&raw, LabelType::Markdown, w, false, false);
                let svg = l.svg.as_ref().map_or_else(String::new, |t| {
                    neo::svg_text_group(t, false, r#" style="stroke: none""#, "")
                });
                (svg, l.width, l.height, l.svg.map(|t| t.bbox))
            };
            let (label_svg, bw, bh, text_box) = text;
            let width = if w <= bw + padding { bw + padding } else { w };
            let lane_top = y - h / 2.0;
            let lane_left = x - width / 2.0;
            let content_top = n.swimlane_content_top.unwrap_or(lane_top + h / 3.0);
            let (title_rect, body_rect, transform) = if horizontal {
                let tw = bh + 8.0;
                (
                    [lane_left, lane_top, tw, h],
                    [lane_left + tw, lane_top, (width - tw).max(0.0), h],
                    format!(
                        "translate({}, {}) rotate(-90) translate({}, {})",
                        js(lane_left + tw / 2.0),
                        js(y),
                        js(-bw / 2.0),
                        js(-bh / 2.0)
                    ),
                )
            } else {
                let th = bh.min((content_top - lane_top).max(0.0));
                let body_y = lane_top + th;
                (
                    [lane_left, lane_top, width, th],
                    [lane_left, body_y, width, (y + h / 2.0 - body_y).max(0.0)],
                    format!(
                        "translate({}, {})",
                        js(x - bw / 2.0),
                        js(lane_top + (th - bh) / 2.0)
                    ),
                )
            };
            // The synthesized lane has no `domId`.
            let dom_id = if sg.is_some() {
                format!("{id}-{}", esc(&n.id))
            } else {
                esc(&n.id).to_string()
            };
            let _ = write!(
                clusters,
                r#"<g class="cluster swimlane{classes}" id="{dom_id}" data-id="{}" data-et="cluster" data-look="{look}"{color}>"#,
                esc(&n.id),
            );
            for (class, [rx, ry, rw, rh], fill) in [
                ("swimlane-body", body_rect, "none"),
                ("swimlane-title", title_rect, cluster_bkg.as_str()),
            ] {
                if let Some(seed) = hd_seed {
                    let title = class == "swimlane-title";
                    // `title_fill_weight`: the TB title band's hachures are 3 wide.
                    let weight = if title && !horizontal { 3.0 } else { 1.5 };
                    let (svg, b) = rough_lane_rect(
                        [rx, ry, rw, rh],
                        fill,
                        &cluster_border,
                        &props,
                        seed,
                        weight,
                        title,
                    );
                    if let Some((bx, by, bw, bh)) = b {
                        bbox.rect(bx, by, bw, bh);
                    }
                    let _ = write!(clusters, r#"<g class="{class}">{svg}</g>"#);
                    continue;
                }
                bbox.rect(rx, ry, rw, rh);
                let _ = write!(
                    clusters,
                    r#"<rect class="{class}" style="{}" x="{}" y="{}" width="{}" height="{}" fill="{}" stroke="{}"></rect>"#,
                    esc(&style),
                    js(rx),
                    js(ry),
                    js(rw),
                    js(rh),
                    esc(fill),
                    esc(&cluster_border)
                );
            }
            // The title's text, through the label's transform.
            if let Some(t) = text_box.filter(|t| t.w > 0.0 || t.h > 0.0) {
                let (tx, ty, tw, th) = (t.x, t.y, t.w, t.h);
                if horizontal {
                    let cx = title_rect[0] + title_rect[2] / 2.0;
                    let (u0, u1) = (tx - bw / 2.0, tx + tw - bw / 2.0);
                    let v0 = ty - bh / 2.0;
                    bbox.rect(cx + v0, y - u1, th, u1 - u0);
                } else {
                    let th_band = title_rect[3];
                    bbox.rect(
                        x - bw / 2.0 + tx,
                        lane_top + (th_band - bh) / 2.0 + ty,
                        tw,
                        th,
                    );
                }
            }
            let _ = write!(
                clusters,
                r#"<g class="cluster-label swimlane-label" transform="{transform}">{label_svg}</g></g>"#
            );
            let _ = label_style;
            continue;
        }
        // A subgraph nested in a lane: a plain `neo` cluster.
        let l = build_label(title, label_type, f64::INFINITY, 0.0);
        let width = if w <= l.width + padding {
            l.width + padding
        } else {
            w
        };
        let (rx, ry) = (x - width / 2.0, y - h / 2.0);
        match (sg, super::hand_drawn::Hd::of(fc)) {
            (Some(sg), Some(hd)) => {
                let (svg, b) = super::hand_drawn::cluster(fc, sg, (rx, ry, width, h), &hd);
                if let Some((bx, by, bw, bh)) = b {
                    bbox.rect(bx, by, bw, bh);
                }
                let _ = write!(
                    clusters,
                    r#"<g class="cluster{classes}" id="{id}-{}" data-look="handDrawn"{color}>{svg}"#,
                    esc(&n.id),
                );
            }
            _ => {
                bbox.rect(rx, ry, width, h);
                let _ = write!(
                    clusters,
                    r#"<g class="cluster{classes}" id="{id}-{}" data-look="neo"{color}><rect style="{}" x="{}" y="{}" width="{}" height="{}"></rect>"#,
                    esc(&n.id),
                    esc(&style),
                    js(rx),
                    js(ry),
                    js(width),
                    js(h)
                );
            }
        }
        let _ = write!(
            clusters,
            r#"<g class="cluster-label"{} transform="translate({}, {})"><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
            if label_style.is_empty() {
                String::new()
            } else {
                style_attr(&label_style)
            },
            js(rx + (width - l.width) / 2.0),
            js(ry),
            js(l.width),
            js(l.height),
            label_div(&l, None, 0.0, "", "nodeLabel")
        );
    }

    // Links.
    let mut paths = String::new();
    let mut colored: Vec<(String, String, String)> = Vec::new();
    let mut geoms: Vec<EdgeGeom> = Vec::new();
    let mut rendered: Vec<RenderedEdgePath> = Vec::new();
    let mut parts: Vec<(String, String)> = Vec::new();
    for edge in layout.edges.iter().filter(|e| !e.is_layout_only) {
        let Some(k) = edge.source else { continue };
        let e = &fc.edges[k];
        let Some(raw) = edge.points.as_ref().filter(|p| p.len() >= 2) else {
            continue;
        };
        let (Some(&si), Some(&ti)) = (by_id.get(&edge.start), by_id.get(&edge.end)) else {
            continue;
        };
        let (tail, head) = (&layout.nodes[si], &layout.nodes[ti]);
        let outline = |id: &str| vertex_of.get(id).and_then(|&i| outlines[i].as_ref());
        let ends = [(tail, outline(&edge.start)), (head, outline(&edge.end))];
        let points = dock(raw, ends, e.end);
        let curve = e
            .curve
            .clone()
            .or_else(|| fc.default_curve.clone())
            .or_else(|| {
                fc.config
                    .lookup("flowchart", "curve")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
            .filter(|c| c != "basis");
        let (shown, d, len) = match curve.as_deref() {
            // Other curves are drawn straight between the route's points.
            Some(c) if c != "rounded" => {
                let line = fix_corners(&points);
                let mut d = String::new();
                for (i, p) in line.iter().enumerate() {
                    let _ = write!(
                        d,
                        "{}{},{}",
                        if i == 0 { "M" } else { "L" },
                        js(p.x),
                        js(p.y)
                    );
                }
                let len = f64::from(chromium_length(&d));
                (line, d, len)
            }
            _ => {
                let shown = offset_markers(&points, e.start, e.end);
                let d = rounded_path(&shown, CORNER_RADIUS);
                let len = f64::from(chromium_length(&d));
                (shown, d, len)
            }
        };
        // The hand-drawn look: `rc.path(linePath, { roughness: 0.3 })`.
        let d = match hd_seed {
            Some(seed) => {
                let mut o = crate::rough::Options::default();
                o.roughness = 0.3;
                o.seed = seed;
                let shape = crate::rough::path(&d, &o);
                if let Some((bx, by, bw, bh)) = shape.bbox() {
                    bbox.rect(bx, by, bw, bh);
                }
                shape.sets.first().map(|s| s.to_path()).unwrap_or_default()
            }
            None => {
                for p in &shown {
                    bbox.point(p.x, p.y);
                }
                d
            }
        };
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
                    .filter(|a| *a == "fast" || *a == "slow")
                    .unwrap_or("fast")
            )
        } else {
            String::new()
        };
        let (os, oe) = (marker_gap(e.start), marker_gap(e.end));
        let mut style = String::new();
        if !animated && hd_seed.is_none() {
            let dash = if e.stroke == Stroke::Dotted {
                let pairs = ((len - os - oe) / 4.0).floor().max(0.0) as usize;
                format!("0 {} {} {}", js(os), vec!["2 2"; pairs].join(" "), js(oe))
            } else {
                format!("0 {} {} {}", js(os), js(len - os - oe), js(oe))
            };
            let _ = write!(style, "stroke-dasharray: {dash}; stroke-dashoffset: 0;");
        }
        let mut list = String::new();
        super::write_link_styles(&mut list, fc, e);
        let decls: Vec<&str> = list.split(';').filter(|s| !s.is_empty()).collect();
        if hd_seed.is_none() {
            for d in &decls {
                let _ = write!(style, "{d};");
            }
            style.push(';');
        }
        for d in &decls {
            let _ = write!(style, ";{d}");
        }
        let head = format!(
            r#"{} id="{id}-{}" class="edge-thickness-{thickness} edge-pattern-{pattern}{} edge-thickness-normal edge-pattern-solid flowchart-link{animation_class}""#,
            if hd_seed.is_some() {
                r##" stroke="#000" stroke-width="1" fill="none""##
            } else {
                ""
            },
            esc(&e.id),
            if hd_seed.is_some() { " transition" } else { "" },
        );
        let mut tail = format!(
            r#" data-edge="true" data-et="edge" data-id="{}" data-points="{}" data-look="{look}""#,
            esc(&e.id),
            base64(points_json(&points).as_bytes())
        );
        geoms.push(EdgeGeom {
            id: e.id.clone(),
            points: raw.iter().map(|p| P::new(p.x, p.y)).collect(),
            curve: edge.curve.clone(),
            corner_radius: None,
            arrow_type_start: Some(arrow_type(e.start).into()),
            arrow_type_end: Some(arrow_type(e.end).into()),
        });
        // A colored link gets copies of its markers in that color.
        let color = style
            .split(';')
            .find_map(|d| d.strip_prefix("stroke:"))
            .map(str::to_string);
        rendered.push(RenderedEdgePath {
            id: e.id.clone(),
            data_points: Some(points.iter().map(|p| P::new(p.x, p.y)).collect()),
            d,
            style,
        });
        for (attr, m) in [
            ("marker-start", marker_name(e.start, false)),
            ("marker-end", marker_name(e.end, true)),
        ] {
            let Some(m) = m else { continue };
            // Only the neo look draws the margin markers.
            let m = if hd_seed.is_some() {
                m.trim_end_matches("-margin")
            } else {
                m
            };
            let base = format!("{id}_swimlane-{m}");
            let marker_id = match &color {
                Some(c) => {
                    let suffix: String = c
                        .chars()
                        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
                        .collect();
                    let marker_id = format!("{base}_{suffix}");
                    if !colored.iter().any(|(k, _, _)| *k == marker_id) {
                        colored.push((marker_id.clone(), base.clone(), c.clone()));
                    }
                    marker_id
                }
                None => base,
            };
            let _ = write!(tail, r#" {attr}="url(#{marker_id})""#);
        }
        tail.push_str("></path>");
        parts.push((head, tail));
    }
    // `applySwimlaneLineJumps`: hops where links cross.
    let line_hops = fc.config.lookup("swimlane", "lineHops");
    if !matches!(line_hops, Some(crate::config::Value::Bool(false))) {
        let config = LineJumpConfig {
            enabled: true,
            jump_radius: 6.0,
            jump_style: if line_hops.and_then(|v| v.as_str()) == Some("gap") {
                JumpStyle::Gap
            } else {
                JumpStyle::Arc
            },
        };
        for rw in apply_line_jumps_to_svg(&rendered, &geoms, &config) {
            let path = &mut rendered[rw.path];
            if let Some((s, e)) = rw.dasharray {
                let len = f64::from(chromium_length(&rw.d));
                path.style = rewrite_dasharray_style(&path.style, len, s, e);
            }
            path.d = rw.d;
        }
    }
    for (r, (head, tail)) in rendered.iter().zip(&parts) {
        let _ = write!(
            paths,
            r#"<path d="{}"{head} style="{}"{tail}"#,
            r.d,
            esc(&r.style)
        );
    }

    // Nodes, then edge-label nodes, in node order.
    let mut node_svg = String::new();
    for n in layout.nodes.iter().filter(|n| !n.is_group) {
        let (Some(x), Some(y)) = (n.x, n.y) else {
            continue;
        };
        if let Some((_, l)) = edge_labels.get(&n.id) {
            bbox.rect(x - l.width / 2.0, y - l.height / 2.0, l.width, l.height);
            let _ = write!(
                node_svg,
                r#"<g class="label edgeLabel" id="{}" transform="translate({}, {})"><rect width="0.1" height="0.1"></rect><g class="label" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}">{}</foreignObject></g></g>"#,
                esc(&n.id),
                js(x),
                js(y),
                js(-l.width / 2.0),
                js(-l.height / 2.0),
                js(l.width),
                js(l.height),
                label_div(l, Some(NODE_WRAP), 0.0, "", "nodeLabel")
            );
            continue;
        }
        let Some(&i) = vertex_of.get(&n.id) else {
            continue;
        };
        let s = &shapes[i];
        bbox.rect(x - s.w / 2.0, y - s.h / 2.0, s.w, s.h);
        let mut one = String::new();
        write_node(
            &mut one,
            &id,
            &fc.nodes[i],
            s,
            &node_labels[i],
            &node_styles[i].1,
            Point { x, y },
        );
        node_svg.push_str(&with_label_style(one, &node_styles[i].1));
    }

    // Document.
    let (vx, vy, vw, vh) = bbox.view_box();
    let mut dom = crate::doc::root(&id);
    dom.attr(crate::dom::Dom::ROOT, "class", "flowchart");
    crate::doc::configure_size(&mut dom, js(vh), js(vw), use_max_width);
    dom.attr(
        crate::dom::Dom::ROOT,
        "viewBox",
        format!("{} {} {} {}", js(vx), js(vy), js(vw), js(vh)),
    );
    let mut body = String::new();
    // Labels break lines with `<br>` here.
    let clusters = clusters.replace("<br/>", "<br>");
    let node_svg = node_svg.replace("<br/>", "<br>");
    let markers = neo::MARKERS
        .replace("id=\"ID_", &format!("id=\"{id}_"))
        .replace("flowchart-v2", "swimlane");
    body.push_str(&markers);
    let _ = write!(
        body,
        r#"<g class="root"><g class="clusters">{clusters}</g><g class="edges edgePaths">{paths}</g><g class="edgeLabels"></g><g class="nodes">{node_svg}</g></g>"#
    );
    for (marker_id, base, color) in &colored {
        let open = format!(r#"<marker id="{base}""#);
        let Some(at) = markers.find(&open) else {
            continue;
        };
        let Some(len) = markers[at..].find("</marker>") else {
            continue;
        };
        let def = &markers[at..at + len + "</marker>".len()];
        let def = def.replacen(&open, &format!(r#"<marker id="{marker_id}""#), 1);
        let c = esc(color);
        let def = match def.find("></") {
            Some(k) if def[..k].ends_with('"') => {
                let mut d = def.clone();
                d.insert_str(k, &format!(r#" stroke="{c}" fill="{c}""#));
                d
            }
            _ => def,
        };
        body.push_str(&def);
    }
    let mut css = stylesheet(fc, &theme, &id);
    if html_labels {
        css.push_str(&neo::class_css(fc, &id));
    } else {
        css.push_str(&shape_class_css(fc, &id));
    }
    let svg = crate::doc::finish(
        dom,
        &id,
        "swimlane",
        fc.acc_title.as_deref(),
        fc.acc_descr.as_deref(),
        css,
    );
    // `insertLookDefs`: the shadow is tinted against the background.
    let flood = if theme.name.contains("dark") {
        "#FFFFFF"
    } else {
        "#000000"
    };
    let defs = format!(
        r##"<defs><filter id="{id}-drop-shadow" height="130%" width="130%"><feDropShadow dx="4" dy="4" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs><defs><filter id="{id}-drop-shadow-small" height="150%" width="150%"><feDropShadow dx="2" dy="2" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs>"##
    );
    // The placeholder `<g>` from `root` holds the drawing; the filters follow it.
    svg.replacen("<g></g>", &format!("<g>{body}</g>{defs}"), 1)
}

/// Swimlanes' `getStyles`: the flowchart styles, then the lane rules.
fn stylesheet(fc: &Flowchart, theme: &Theme, id: &str) -> String {
    let svg_id = crate::css::id_selector(id);
    let o = crate::styles::StyleOptions {
        theme,
        look: fc.config.look.as_deref().unwrap_or("neo"),
        svg_id: &svg_id,
    };
    let diagram = format!(
        "{}\n  .swimlane.cluster:not([data-color-id]) rect {{\n    stroke: {} !important;\n  }}\n  [data-look=\"neo\"].cluster rect {{\n    filter: none;\n  }}\n",
        super::styles::diagram_styles(&o),
        theme.s("clusterBorder")
    );
    crate::styles::stylesheet(&o, &diagram, &crate::styles::user_styles(&fc.config))
}

/// `classDef` rules without HTML labels: on the shapes, and the text color
/// on `<tspan>`s.
fn shape_class_css(fc: &Flowchart, id: &str) -> String {
    // `idSelector`: the id as `CSS.escape` writes it.
    let id = &crate::css::id_selector(id)[1..];
    let mut out = String::new();
    for def in &fc.class_defs {
        if !def
            .name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        {
            continue;
        }
        let decl = |k: &str, v: &str| -> Option<String> {
            let v = crate::svg::safe_css_value(v)?;
            k.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
                .then(|| format!("{k}:{}!important;", crate::svg::css_color(v)))
        };
        let decls: String = def
            .styles
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .filter_map(|(k, v)| decl(k, v))
            .collect();
        if !decls.is_empty() {
            for el in ["rect", "polygon", "ellipse", "circle", "path"] {
                let _ = write!(out, "#{id} .{} {el}{{{decls}}}", def.name);
            }
        }
        let text: String = def
            .styles
            .iter()
            .filter(|(k, v)| k.contains("color") && !v.is_empty())
            .filter_map(|(k, v)| decl(&k.replace("fill", "bgFill").replace("color", "fill"), v))
            .collect();
        if !text.is_empty() {
            let _ = write!(out, "#{id} .{} tspan{{{text}}}", def.name);
        }
    }
    out
}

/// Label styles also go on the label's `<div>` (as the browser serializes
/// them) and `<span>`.
fn with_label_style(svg: String, label_style: &str) -> String {
    if label_style.is_empty() {
        return svg;
    }
    let mut decls = Vec::new();
    for decl in label_style.split(';') {
        let Some((k, v)) = decl.split_once(':') else {
            continue;
        };
        let v = v.trim();
        let (v, important) = match v.strip_suffix("!important") {
            Some(v) => (v.trim(), " !important"),
            None => (v, ""),
        };
        let v = crate::dom::normalize_color(v).unwrap_or_else(|| v.to_string());
        decls.push(format!("{}: {v}{important};", k.trim()));
    }
    const OPEN: &str = r#"<div xmlns="http://www.w3.org/1999/xhtml" style=""#;
    let mut svg = svg;
    if let Some(at) = svg.find(OPEN) {
        let body = at + OPEN.len();
        if let Some(len) = svg[body..].find('"') {
            let style = svg[body..body + len].to_string();
            let div = format!(
                r#"<div style="{} {style}" xmlns="http://www.w3.org/1999/xhtml""#,
                esc(&decls.join(" "))
            );
            svg.replace_range(at..body + len + 1, &div);
        }
    }
    svg.replacen(
        r#"<span class="nodeLabel">"#,
        &format!(r#"<span style="{}" class="nodeLabel">"#, esc(label_style)),
        1,
    )
}

/// A CSS length as Chromium serializes it: six significant digits.
fn css_num(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return js(v);
    }
    let digits = v.abs().log10().floor() as i32 + 1;
    let decimals = (6 - digits).max(0) as usize;
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    s
}

// ---------------------------------------------------------------------------
// Links

fn shares_column(a: Pt, b: Pt) -> bool {
    (a.x - b.x).abs() < AXIS_TOLERANCE
}

fn shares_row(a: Pt, b: Pt) -> bool {
    (a.y - b.y).abs() < AXIS_TOLERANCE
}

fn coincides(a: Pt, b: Pt) -> bool {
    shares_column(a, b) && shares_row(a, b)
}

/// `intersectLine`.
fn intersect_line(p1: Pt, p2: Pt, q1: Pt, q2: Pt) -> Option<Pt> {
    let same_sign = |a: f64, b: f64| a * b > 0.0;
    let a1 = p2.y - p1.y;
    let b1 = p1.x - p2.x;
    let c1 = p2.x * p1.y - p1.x * p2.y;
    let r3 = a1 * q1.x + b1 * q1.y + c1;
    let r4 = a1 * q2.x + b1 * q2.y + c1;
    if r3 != 0.0 && r4 != 0.0 && same_sign(r3, r4) {
        return None;
    }
    let a2 = q2.y - q1.y;
    let b2 = q1.x - q2.x;
    let c2 = q2.x * q1.y - q1.x * q2.y;
    let r1 = a2 * p1.x + b2 * p1.y + c2;
    let r2 = a2 * p2.x + b2 * p2.y + c2;
    if r1.abs() < 1e-6 && r2.abs() < 1e-6 && same_sign(r1, r2) {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    Some(pt((b1 * c2 - b2 * c1) / denom, (a2 * c1 - a1 * c2) / denom))
}

/// `intersect.polygon`.
fn intersect_polygon(n: &LNode, poly: &[Pt], p: Pt) -> Pt {
    let (x, y) = (n.x.unwrap_or(0.0), n.y.unwrap_or(0.0));
    let min_x = poly.iter().map(|q| q.x).fold(f64::INFINITY, f64::min);
    let min_y = poly.iter().map(|q| q.y).fold(f64::INFINITY, f64::min);
    let left = x - n.width.unwrap_or(0.0) / 2.0 - min_x;
    let top = y - n.height.unwrap_or(0.0) / 2.0 - min_y;
    let mut hits: Vec<Pt> = Vec::new();
    for i in 0..poly.len() {
        let (q1, q2) = (poly[i], poly[(i + 1) % poly.len()]);
        if let Some(h) = intersect_line(
            pt(x, y),
            p,
            pt(left + q1.x, top + q1.y),
            pt(left + q2.x, top + q2.y),
        ) {
            hits.push(h);
        }
    }
    if hits.is_empty() {
        return pt(x, y);
    }
    let d = |q: &Pt| ((q.x - p.x) * (q.x - p.x) + (q.y - p.y) * (q.y - p.y)).sqrt();
    lanes::js_sort(&mut hits, |a, b| {
        let (da, db) = (d(a), d(b));
        if da < db {
            std::cmp::Ordering::Less
        } else if da == db {
            std::cmp::Ordering::Equal
        } else {
            std::cmp::Ordering::Greater
        }
    });
    hits[0]
}

/// The node's `intersect`: polygons for diamonds and hexagons, the box for
/// the other shapes.
fn intersect((n, outline): (&LNode, Option<&Outline>), p: Pt) -> Pt {
    let (w, h) = (n.width.unwrap_or(0.0), n.height.unwrap_or(0.0));
    if let Some(o) = outline {
        let node = crate::elk::mermaid::intersect::Bounds {
            x: n.x.unwrap_or(0.0),
            y: n.y.unwrap_or(0.0),
            width: w,
            height: h,
        };
        if let Some(q) = o.intersect(node, P::new(p.x, p.y)) {
            return pt(q.x, q.y);
        }
    }
    match n.shape.as_str() {
        "diamond" => {
            let s = w;
            let poly = [
                pt(s / 2.0, 0.0),
                pt(s, -s / 2.0),
                pt(s / 2.0, -s),
                pt(0.0, -s / 2.0),
            ];
            intersect_polygon(n, &poly, p)
        }
        "hexagon" => {
            let m = h / 3.5;
            let poly = [
                pt(m, 0.0),
                pt(w - m, 0.0),
                pt(w, -h / 2.0),
                pt(w - m, -h),
                pt(m, -h),
                pt(0.0, -h / 2.0),
            ];
            intersect_polygon(n, &poly, p)
        }
        _ => intersect_rect(n, p),
    }
}

/// `intersect.rect`.
fn intersect_rect(n: &LNode, p: Pt) -> Pt {
    let (x, y) = (n.x.unwrap_or(0.0), n.y.unwrap_or(0.0));
    let (dx, dy) = (p.x - x, p.y - y);
    let (mut w, mut h) = (n.width.unwrap_or(0.0) / 2.0, n.height.unwrap_or(0.0) / 2.0);
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { h * dx / dy };
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { w * dy / dx };
    }
    pt(x + sx, y + sy)
}

fn keeps_arrival_axis(last: Pt, inner: Pt, candidate: Pt) -> bool {
    if shares_column(last, inner) && !shares_row(last, inner) {
        return shares_column(candidate, inner);
    }
    if shares_row(last, inner) && !shares_column(last, inner) {
        return shares_row(candidate, inner);
    }
    shares_column(candidate, inner) || shares_row(candidate, inner)
}

fn dock_final_point(last: Pt, inner: Pt, before: Pt, candidate: Pt) -> Pt {
    let orthogonal = shares_column(last, inner) || shares_row(last, inner);
    if orthogonal && !keeps_arrival_axis(last, inner, candidate) {
        return last;
    }
    let (heading, from) = if coincides(last, inner) {
        (inner, before)
    } else {
        (last, inner)
    };
    if (heading.x - from.x) * (candidate.x - inner.x)
        + (heading.y - from.y) * (candidate.y - inner.y)
        < 0.0
    {
        return inner;
    }
    if shares_row(heading, from) && !shares_column(heading, from) {
        return pt(candidate.x, inner.y);
    }
    if shares_column(heading, from) && !shares_row(heading, from) {
        return pt(inner.x, candidate.y);
    }
    candidate
}

fn marker_offset(a: Arrow) -> f64 {
    match a {
        Arrow::None => 0.0,
        Arrow::Point => 4.0,
        Arrow::Circle | Arrow::Cross => 0.0,
    }
}

/// `insertEdge`'s swimlane branch: the route docked on both nodes.
fn dock(points: &[Pt], ends: [(&LNode, Option<&Outline>); 2], end: Arrow) -> Vec<Pt> {
    let [tail, head] = ends;
    if points.len() == 2 {
        let (first, last) = (points[0], points[1]);
        return if shares_column(first, last) || shares_row(first, last) {
            vec![intersect(tail, first), intersect(head, last)]
        } else {
            vec![intersect(tail, last), intersect(head, first)]
        };
    }
    let inner = &points[1..points.len() - 1];
    let (first_inner, last_inner) = (inner[0], inner[inner.len() - 1]);
    let new_first = intersect(tail, first_inner);
    let original_last = points[points.len() - 1];
    let candidate = intersect(head, last_inner);
    let before = if inner.len() >= 2 {
        inner[inner.len() - 2]
    } else {
        points[0]
    };
    let new_last = dock_final_point(original_last, last_inner, before, candidate);
    let turned = !coincides(original_last, last_inner);
    let length = (new_last.x - last_inner.x).hypot(new_last.y - last_inner.y);
    let final_point = if length >= AXIS_TOLERANCE.max(marker_offset(end)) {
        Some(new_last)
    } else if turned && length >= AXIS_TOLERANCE {
        Some(original_last)
    } else {
        None
    };
    let duplicate = (new_first.x - first_inner.x).abs() < AXIS_TOLERANCE
        && (new_first.y - first_inner.y).abs() < AXIS_TOLERANCE;
    let mut out = Vec::new();
    if !duplicate {
        out.push(new_first);
    }
    out.extend_from_slice(inner);
    out.extend(final_point);
    out
}

/// `fixCorners`: right-angle corners of straight-drawn links cut by a
/// small diagonal.
fn fix_corners(points: &[Pt]) -> Vec<Pt> {
    let corner = |i: usize| {
        let (prev, cur, next) = (points[i - 1], points[i], points[i + 1]);
        (prev.x == cur.x
            && cur.y == next.y
            && (cur.x - next.x).abs() > 5.0
            && (cur.y - prev.y).abs() > 5.0)
            || (prev.y == cur.y
                && cur.x == next.x
                && (cur.x - prev.x).abs() > 5.0
                && (cur.y - next.y).abs() > 5.0)
    };
    let adjacent = |a: Pt, b: Pt, distance: f64| {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let ratio = distance / (dx * dx + dy * dy).sqrt();
        pt(b.x - ratio * dx, b.y - ratio * dy)
    };
    let mut out = Vec::new();
    for i in 0..points.len() {
        if i == 0 || i + 1 >= points.len() || !corner(i) {
            out.push(points[i]);
            continue;
        }
        let (prev, cur, next) = (points[i - 1], points[i], points[i + 1]);
        let new_prev = adjacent(prev, cur, 5.0);
        let new_next = adjacent(next, cur, 5.0);
        let (dx, dy) = (new_next.x - new_prev.x, new_next.y - new_prev.y);
        out.push(new_prev);
        let a = 2.0_f64.sqrt() * 2.0;
        let mut new_corner = cur;
        if (next.x - prev.x).abs() > 10.0 && (next.y - prev.y).abs() >= 10.0 {
            let r = 5.0;
            new_corner = if cur.x == new_prev.x {
                pt(
                    if dx < 0.0 {
                        new_prev.x - r + a
                    } else {
                        new_prev.x + r - a
                    },
                    if dy < 0.0 {
                        new_prev.y - a
                    } else {
                        new_prev.y + a
                    },
                )
            } else {
                pt(
                    if dx < 0.0 {
                        new_prev.x - a
                    } else {
                        new_prev.x + a
                    },
                    if dy < 0.0 {
                        new_prev.y - r + a
                    } else {
                        new_prev.y + r - a
                    },
                )
            };
        }
        out.push(new_corner);
        out.push(new_next);
    }
    out
}

/// `applyMarkerOffsetsToPoints`.
fn offset_markers(points: &[Pt], start: Arrow, end: Arrow) -> Vec<Pt> {
    let mut out = points.to_vec();
    let n = points.len();
    if n < 2 {
        return out;
    }
    let o = marker_offset(start);
    if o != 0.0 {
        let angle = (points[1].y - points[0].y).browser_atan2(points[1].x - points[0].x);
        out[0] = pt(
            points[0].x + o * angle.browser_cos(),
            points[0].y + o * angle.browser_sin(),
        );
    }
    let o = marker_offset(end);
    if o != 0.0 {
        let (a, b) = (points[n - 2], points[n - 1]);
        let angle = (b.y - a.y).browser_atan2(b.x - a.x);
        out[n - 1] = pt(b.x - o * angle.browser_cos(), b.y - o * angle.browser_sin());
    }
    out
}

/// One piece of `generateRoundedPath`: a line to `to`, or a quadratic
/// corner through `ctrl`.
enum Piece {
    Line(Pt),
    Quad(Pt, Pt),
}

fn rounded_pieces(points: &[Pt], radius: f64) -> Vec<Piece> {
    let mut out = Vec::new();
    let n = points.len();
    for i in 1..n {
        let cur = points[i];
        if i == n - 1 {
            out.push(Piece::Line(cur));
            continue;
        }
        let (prev, next) = (points[i - 1], points[i + 1]);
        let (dx1, dy1) = (cur.x - prev.x, cur.y - prev.y);
        let (dx2, dy2) = (next.x - cur.x, next.y - cur.y);
        let (len1, len2) = (dx1.hypot(dy1), dx2.hypot(dy2));
        if len1 < 1e-5 || len2 < 1e-5 {
            out.push(Piece::Line(cur));
            continue;
        }
        let (nx1, ny1, nx2, ny2) = (dx1 / len1, dy1 / len1, dx2 / len2, dy2 / len2);
        let dot = (nx1 * nx2 + ny1 * ny2).clamp(-1.0, 1.0);
        let angle = dot.browser_acos();
        if angle < 1e-5 || (std::f64::consts::PI - angle).abs() < 1e-5 {
            out.push(Piece::Line(cur));
            continue;
        }
        let cut = (radius / (angle / 2.0).browser_sin())
            .min(len1 / 2.0)
            .min(len2 / 2.0);
        out.push(Piece::Line(pt(cur.x - nx1 * cut, cur.y - ny1 * cut)));
        out.push(Piece::Quad(cur, pt(cur.x + nx2 * cut, cur.y + ny2 * cut)));
    }
    out
}

/// `generateRoundedPath`.
fn rounded_path(points: &[Pt], radius: f64) -> String {
    let mut d = String::new();
    if points.len() < 2 {
        return d;
    }
    let _ = write!(d, "M{},{}", js(points[0].x), js(points[0].y));
    for piece in rounded_pieces(points, radius) {
        match piece {
            Piece::Line(p) => {
                let _ = write!(d, "L{},{}", js(p.x), js(p.y));
            }
            Piece::Quad(c, p) => {
                let _ = write!(d, "Q{},{} {},{}", js(c.x), js(c.y), js(p.x), js(p.y));
            }
        }
    }
    d
}

/// `data-points`: the docked route as JSON.
fn points_json(points: &[Pt]) -> String {
    let mut out = String::from("[");
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, r#"{{"x":{},"y":{}}}"#, js(p.x), js(p.y));
    }
    out.push(']');
    out
}

// ---------------------------------------------------------------------------
// Bounds

/// The drawing's `getBBox()`, accumulated in `float` as Chromium does.
#[derive(Default)]
struct BBox {
    b: Option<crate::rough::RectF>,
}

impl BBox {
    /// `getBBox` of the drawing: its parts' boxes united one by one
    /// (`UnionEvenIfEmpty`).
    fn add(&mut self, r: crate::rough::RectF) {
        self.b = Some(match self.b {
            None => r,
            Some(b) => b.union(r),
        });
    }

    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.add(crate::rough::RectF::from_f64((x, y, w, h)));
    }

    fn point(&mut self, x: f64, y: f64) {
        self.add(crate::rough::RectF::from_f64((x, y, 0.0, 0.0)));
    }

    fn view_box(&self) -> (f64, f64, f64, f64) {
        let (x, y, w, h) = self.b.map_or((0.0, 0.0, 0.0, 0.0), |b| b.to_f64());
        (
            x - VIEW_PADDING,
            y - VIEW_PADDING,
            w + 2.0 * VIEW_PADDING,
            h + 2.0 * VIEW_PADDING,
        )
    }
}

/// The arrow types of Mermaid's edge data.
fn arrow_type(a: Arrow) -> &'static str {
    match a {
        Arrow::None => "none",
        Arrow::Point => "arrow_point",
        Arrow::Circle => "arrow_circle",
        Arrow::Cross => "arrow_cross",
    }
}

/// A hand-drawn lane band (`swimlane.js`): `rc.rectangle` with the lane's
/// paint, its first path (the hachures) styled with the background
/// declarations and its second with the border ones on the title band.
fn rough_lane_rect(
    [x, y, w, h]: [f64; 4],
    fill: &str,
    stroke: &str,
    props: &[(String, String)],
    seed: i32,
    fill_weight: f64,
    styled: bool,
) -> (String, Option<(f64, f64, f64, f64)>) {
    let get = |k: &str| {
        props
            .iter()
            .rev()
            .find(|(key, v)| key == k && !v.is_empty())
            .map(|(_, v)| v.as_str())
    };
    let stroke_width =
        get("stroke-width").map_or_else(|| "1.3".to_string(), |w| w.replacen("px", "", 1));
    let dash = match get("stroke-dasharray") {
        None => "0 0".to_string(),
        Some(s) => {
            let nums: Vec<f64> = s
                .split_whitespace()
                .map(|v| v.parse::<f64>().unwrap_or(f64::NAN))
                .collect();
            let f = |v: f64| if v.is_nan() { 0.0 } else { v };
            let (a, b) = if nums.len() == 1 {
                (f(nums[0]), f(nums[0]))
            } else {
                (f(nums[0]), f(nums.get(1).copied().unwrap_or(0.0)))
            };
            format!("{} {}", js(a), js(b))
        }
    };
    let mut o =
        crate::rough::Options::mermaid_node(stroke_width.trim().parse().unwrap_or(1.3), seed);
    o.fill_weight = fill_weight;
    o.stroke = stroke != "none";
    let d = crate::rough::rectangle(x, y, w, h, &o);
    // `styles2String`: the border and background declarations.
    let (mut border, mut background) = (Vec::new(), Vec::new());
    let mut seen: Vec<&str> = Vec::new();
    for (k, _) in props.iter().rev() {
        if seen.contains(&k.as_str()) {
            continue;
        }
        seen.push(k);
    }
    for k in seen.iter().rev() {
        let v = get(k).unwrap_or("");
        let decl = format!("{k}:{v} !important");
        if k.contains("stroke") {
            border.push(decl.clone());
        }
        if *k == "fill" {
            background.push(decl);
        }
    }
    let background = background.join(";").replacen("fill", "stroke", 1);
    let border = border.join(";");
    let mut out = String::new();
    for (i, set) in d.sets.iter().enumerate() {
        let path = set.to_path();
        let (color, width, dashes) = match set.kind {
            crate::rough::SetKind::FillSketch => (fill, js(fill_weight), "0 0"),
            _ => (stroke, stroke_width.clone(), dash.as_str()),
        };
        let style = if !styled {
            String::new()
        } else {
            format!(
                r#" style="{}""#,
                esc(if i == 0 { &background } else { &border })
            )
        };
        let _ = write!(
            out,
            r#"<path d="{path}" stroke="{}" stroke-width="{width}" fill="none" stroke-dasharray="{dashes}"{style}></path>"#,
            esc(color),
        );
    }
    let b = d.bbox().map(|(x, y, w, h)| {
        let r = crate::rough::RectF::from_f64((x, y, w, h));
        (f64::from(r.x), f64::from(r.y), w, h)
    });
    (out, b)
}
