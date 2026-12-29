//! The architecture layout: `src/layout/{layout,prepare,metrics,engine}.ts`. Measures every
//! label, sizes services, junctions and groups as v12 drew them, and lays the graph out with
//! the engine `layout` names (`compass` by default; a flow engine's model goes through
//! `honourSides`).

use super::{read_label, ArchitectureModel, Side};
use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::layout::layered::sides::honour_sides;
use crate::v13::core::layout::types::{
    Align, Ends, LayoutEdge, LayoutError, LayoutGraph, LayoutGroup, LayoutModel, LayoutNode,
    LayoutSpacing, LayoutWarning, Side as LSide, Sides4, Size,
};
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::layout::{compass, layered, title_ladder};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::label::{layout_label, LabelOptions, MeasuredLabel};
use crate::v13::core::text::FontKey;
use crate::v13::shared::config::readers::config_length;
use crate::v13::shared::layout::pin::with_config_pins;

/// `ArchitectureSizes`.
pub(crate) struct Sizes {
    pub(crate) icon_size: f64,
    pub(crate) arrow: f64,
    pub(crate) label_width: f64,
    pub(crate) anchor_y: f64,
    pub(crate) label_gap: f64,
    pub(crate) label_at: (f64, f64),
    pub(crate) group_icon: f64,
    pub(crate) group_label_gap: f64,
    pub(crate) group_dash: f64,
    pub(crate) arrow_tip: f64,
    pub(crate) service_corner: f64,
    pub(crate) icon_text_margin: f64,
}

/// `ArchitectureNodeView`.
pub(crate) struct NodeView {
    pub(crate) id: String,
    pub(crate) junction: bool,
    pub(crate) index: usize,
    pub(crate) label: Option<MeasuredLabel>,
}

/// `ArchitectureGroupView`.
pub(crate) struct GroupView {
    pub(crate) id: String,
    pub(crate) index: usize,
    pub(crate) label: Option<MeasuredLabel>,
    pub(crate) title: Option<Size>,
}

/// `ArchitectureEdgeView`.
pub(crate) struct EdgeView {
    pub(crate) id: String,
    pub(crate) index: usize,
    pub(crate) label: Option<MeasuredLabel>,
}

/// `ArchitectureLayout`.
pub(crate) struct ArchitectureLayout {
    pub(crate) model: LayoutModel,
    pub(crate) sizes: Sizes,
    pub(crate) font: FontKey,
    pub(crate) nodes: Vec<NodeView>,
    pub(crate) groups: Vec<GroupView>,
    pub(crate) edges: Vec<EdgeView>,
    pub(crate) always: bool,
}

pub(super) fn lside(s: Side) -> LSide {
    match s {
        Side::L => LSide::Left,
        Side::R => LSide::Right,
        Side::T => LSide::Top,
        Side::B => LSide::Bottom,
    }
}

/// `sizesOf` / `architectureSizes`.
fn sizes_of(ctx: &RenderContext<'_>, font: &FontKey) -> Sizes {
    let section: Option<&Map> = match ctx.config.at("architecture") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    };
    let icon_size = config_length(section, "iconSize", Some(80.0)).unwrap_or(80.0);
    let padding = config_length(section, "padding", Some(40.0)).unwrap_or(40.0);
    let line_height = ctx.measurer.metrics(font).line_height;
    let label_gap = font.size - line_height / 2.0;
    let _ = padding;
    Sizes {
        icon_size,
        arrow: icon_size / 6.0,
        label_width: icon_size * 1.5,
        anchor_y: icon_size / 2.0,
        label_gap,
        label_at: (icon_size / 2.0, icon_size + label_gap),
        group_icon: padding * 0.75,
        group_label_gap: 4.0,
        group_dash: 8.0,
        arrow_tip: 2.0,
        service_corner: js_min(5.0, icon_size / 2.0),
        icon_text_margin: 1.0,
    }
}

/// The document's `padding` (as `sizesOf` reads it).
fn padding_of(ctx: &RenderContext<'_>) -> f64 {
    let section: Option<&Map> = match ctx.config.at("architecture") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    };
    config_length(section, "padding", Some(40.0)).unwrap_or(40.0)
}

/// An edge between a right and a left side, with a label.
fn level(e: &LayoutEdge) -> bool {
    e.label.is_some()
        && e.sides.is_some_and(|s| {
            matches!(
                (s.source, s.target),
                (Some(LSide::Right), Some(LSide::Left)) | (Some(LSide::Left), Some(LSide::Right))
            )
        })
}

/// `flowEngine`: an engine that reads no side (`layered`, `dagre`, the `tidy-tree` plugin).
fn flow_engine(ctx: &RenderContext<'_>) -> bool {
    matches!(
        ctx.config.str("layout"),
        Some("layered" | "dagre" | "tidy-tree")
    )
}

fn run(
    engine: fn(&LayoutGraph) -> Result<LayoutModel, LayoutError>,
    graph: &LayoutGraph,
) -> LayoutModel {
    let call = |g: &LayoutGraph, _w: &mut Vec<LayoutWarning>| engine(g);
    title_ladder::layout_titles(&call, graph, &mut Vec::new()).unwrap_or_default()
}

/// `laidOut`: the graph the engine lays out, and its layout.
fn laid_out(graph: LayoutGraph, ctx: &RenderContext<'_>) -> LayoutModel {
    // `ctx.layout`: a layout plugin's engine (ELK maps the sides to fixed ports), else the
    // diagram's own.
    let plugin = |g: &LayoutGraph| crate::v13::layout::plugin_layout(ctx, g);
    if flow_engine(ctx) {
        let model = plugin(&graph).unwrap_or_else(|| run(layered::layered, &graph));
        return honour_sides(&graph, model);
    }
    let run = |engine: fn(&LayoutGraph) -> Result<LayoutModel, LayoutError>, g: &LayoutGraph| {
        plugin(g).unwrap_or_else(|| run(engine, g))
    };
    let engine = compass::compass;
    if !graph.edges.iter().any(level) {
        return run(engine, &graph);
    }
    let mut bare = graph.clone();
    for e in &mut bare.edges {
        if level(e) {
            e.label = None;
        }
    }
    let trial = run(engine, &bare);
    let straight = |e: &LayoutEdge| {
        trial
            .edges
            .get(&e.id)
            .is_some_and(|r| r.points.len() == 2 && (r.points[0].y - r.points[1].y).abs() < 0.5)
    };
    if graph.edges.iter().all(|e| !level(e) || straight(e)) {
        return trial;
    }
    let mut some = graph;
    for e in &mut some.edges {
        if level(e) && straight(e) {
            e.label = None;
        }
    }
    run(engine, &some)
}

/// `layoutArchitecture`.
pub(crate) fn layout(model: &ArchitectureModel, ctx: &RenderContext<'_>) -> ArchitectureLayout {
    let (mut layout, graph) = prepare(model, ctx);
    layout.model = laid_out(graph, ctx);
    layout
}

/// `prepareArchitecture`: the labels and the graph to lay out, the layout's model still empty.
pub(super) fn prepare(
    model: &ArchitectureModel,
    ctx: &RenderContext<'_>,
) -> (ArchitectureLayout, LayoutGraph) {
    let font = FontKey {
        family: ctx.theme.value("fontFamily"),
        size: ctx.theme.number("fontSize"),
        weight: 400.0,
    };
    let sizes = sizes_of(ctx, &font);
    let padding = padding_of(ctx);
    let always = ctx.config.flag("markdownAlwaysOn") == Some(true);
    let measure = |t: &Option<(String, bool)>, max_width: f64| -> Option<MeasuredLabel> {
        let (text, markdown) = t.as_ref()?;
        if js_trim(text).is_empty() {
            return None;
        }
        let source = read_label(text, *markdown, always);
        Some(layout_label(
            &source.text,
            &font,
            max_width,
            &ctx.measurer,
            LabelOptions {
                markup: source.markup,
                inline: Some(&ctx.inline),
                ..LabelOptions::default()
            },
        ))
    };
    let mut nodes = Vec::new();
    let mut layout_nodes = Vec::new();
    for (index, s) in model.services.iter().enumerate() {
        let label = measure(&s.title, sizes.label_width);
        let width = js_max(sizes.icon_size, label.as_ref().map_or(0.0, |l| l.width));
        let height = sizes.icon_size + label.as_ref().map_or(0.0, |l| sizes.label_gap + l.height);
        layout_nodes.push(LayoutNode {
            id: s.id.clone(),
            width,
            height,
            anchor_y: Some(sizes.anchor_y),
            shape: Some("service".into()),
            parent: s.parent.clone(),
            ..LayoutNode::default()
        });
        nodes.push(NodeView {
            id: s.id.clone(),
            junction: false,
            index,
            label,
        });
    }
    for (index, j) in model.junctions.iter().enumerate() {
        layout_nodes.push(LayoutNode {
            id: j.id.clone(),
            width: sizes.icon_size,
            height: sizes.icon_size,
            anchor_y: Some(sizes.anchor_y),
            shape: Some("junction".into()),
            parent: j.parent.clone(),
            ..LayoutNode::default()
        });
        nodes.push(NodeView {
            id: j.id.clone(),
            junction: true,
            index,
            label: None,
        });
    }
    let mut groups = Vec::new();
    let mut layout_groups = Vec::new();
    for (index, g) in model.groups.iter().enumerate() {
        let label = measure(&g.title, f64::INFINITY);
        let icon = g.icon.is_some();
        let title = (icon || label.is_some()).then(|| {
            let w = if icon { sizes.group_icon } else { 0.0 };
            Size {
                width: w + label
                    .as_ref()
                    .map_or(0.0, |l| sizes.group_label_gap + l.width),
                height: js_max(w, label.as_ref().map_or(0.0, |l| l.height)),
            }
        });
        layout_groups.push(LayoutGroup {
            id: g.id.clone(),
            parent: g.parent.clone(),
            padding: Sides4 {
                top: padding,
                right: padding,
                bottom: padding,
                left: padding,
            },
            title,
            ..LayoutGroup::default()
        });
        groups.push(GroupView {
            id: g.id.clone(),
            index,
            label,
            title,
        });
    }
    let mut edges = Vec::new();
    let mut layout_edges = Vec::new();
    for (index, e) in model.edges.iter().enumerate() {
        let label = measure(&e.title, f64::INFINITY);
        layout_edges.push(LayoutEdge {
            id: e.ast.clone(),
            source: e.lhs_id.clone(),
            target: e.rhs_id.clone(),
            min_len: 1.0,
            sides: Some(Ends {
                source: Some(lside(e.lhs_dir)),
                target: Some(lside(e.rhs_dir)),
            }),
            border: (e.lhs_group || e.rhs_group).then_some(Ends {
                source: Some(e.lhs_group),
                target: Some(e.rhs_group),
            }),
            label: label.as_ref().map(|l| Size {
                width: l.width,
                height: l.height,
            }),
            ..LayoutEdge::default()
        });
        edges.push(EdgeView {
            id: e.ast.clone(),
            index,
            label,
        });
    }
    let mut graph = LayoutGraph {
        nodes: layout_nodes,
        edges: layout_edges,
        groups: layout_groups,
        spacing: LayoutSpacing {
            node: PX_BUILDER.spacing.0,
            rank: PX_BUILDER.spacing.1,
            edge: PX_BUILDER.spacing.2,
        },
        diagram_padding: Some(padding),
        align: model
            .alignments
            .iter()
            .map(|a| Align {
                row: a.direction == super::AlignDirection::Row,
                members: a.members.clone(),
            })
            .collect(),
        ..LayoutGraph::default()
    };
    with_config_pins(&mut graph, ctx.config, |id| vec![id.to_string()]);
    let layout = ArchitectureLayout {
        model: LayoutModel::default(),
        sizes,
        font,
        nodes,
        groups,
        edges,
        always,
    };
    (layout, graph)
}
