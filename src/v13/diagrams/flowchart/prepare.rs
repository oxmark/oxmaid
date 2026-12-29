//! `FlowModel` → `LayoutGraph`: `render/prepare.ts`.
//!
//! Resolves group membership, collapsed subgraphs, class styles and edge defaults the way
//! v12's `FlowDB.getData` did, and measures every label before layout.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::assets::asset_size;
use super::document::{config_length, StyleCache};
use super::nesting::{dir_of, Nesting};
use super::parser::{FlowEdge, FlowModel, FlowVertex};
use super::shapes::{canonical_shape, shape_has_label, shape_size, shape_span};
use super::step::{measure_step_badge_half_width, STEP_BADGE_FONT_SIZE};
use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::embed::folded::{folded_cells, Fold, FOLDED_TYPE_SIZE};
use crate::v13::core::embed::framed::{embed_text_size, framed_size, title_strip};
use crate::v13::core::embed::{Drawn, DrawnText};
use crate::v13::core::layout::types::{
    Dir, EdgeCurve, EdgeRouting, Heads, LayoutEdge, LayoutGraph, LayoutGroup, Size,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::CheckedStyle;
use crate::v13::core::text::{
    label_source, layout_label, FontKey, LabelOptions, Markup, MeasuredLabel,
};
use crate::v13::shared::config::{title_group, GroupTitles};
use crate::v13::shared::layout::graph::{graph_spacing, group_padding, labelled_edge, sideways};
use crate::v13::shared::layout::pin::{copy_placement, layout_node, with_config_pins};
use crate::v13::shared::parser::flow::model::LabelType;
use crate::v13::shared::shapes::kit::Frame;
use crate::v13::shared::shapes::{theme_pads, Pads};
use crate::v13::shared::svg::arrowheads::point_trim;
use crate::v13::shared::svg::graph::text_style;
use crate::v13::shared::svg::route::{curve_routing, resolve_curve, LEAD};

/// `NodeView`: a subgraph or vertex, measured.
pub(crate) struct NodeView<'m> {
    pub id: &'m str,
    pub ast: &'m str,
    /// A subgraph drawn as a cluster.
    pub group: bool,
    pub shape: &'static str,
    pub label: MeasuredLabel,
    pub w: f64,
    pub h: f64,
    /// Label shift from the centre.
    pub dy: f64,
    /// Label shift sideways from the centre.
    pub dx: f64,
    /// The frame the shape's size gave, where its box does not fix it (the cloud's).
    pub frame: Option<Frame>,
    pub style: Rc<CheckedStyle>,
    pub classes: &'m [String],
    pub parent: Option<String>,
    pub vertex: Option<&'m FlowVertex>,
    /// Nesting depth of a cluster (0 at the top).
    pub depth: usize,
    /// A subgraph's place in source order, for its palette slot.
    pub order: Option<usize>,
    /// The block the node holds, when it holds one.
    pub block: Option<BlockView<'m>>,
}

/// An embedded diagram block (`view.block`): drawn in its frame, or folded.
pub(crate) enum BlockView<'m> {
    Open(&'m Drawn),
    /// Its diagram in text output.
    Text(&'m DrawnText),
    Folded(Fold),
}

/// `EdgeView`.
pub(crate) struct EdgeView<'m> {
    pub edge: &'m FlowEdge,
    /// Layout edge id (the model id, made unique).
    pub id: String,
    pub source: String,
    pub target: String,
    pub label: MeasuredLabel,
    pub style: Rc<CheckedStyle>,
    pub start: &'static str,
    pub end: &'static str,
    pub curve: EdgeCurve,
    /// Half-width of the step number badge when `stepNumbers` is on.
    pub step_badge_half_width: Option<f64>,
}

/// `Prepared`.
pub(crate) struct Prepared<'m> {
    pub graph: LayoutGraph,
    /// Every subgraph and vertex view, clusters included.
    pub views: Vec<NodeView<'m>>,
    /// Views by id.
    pub by_id: HashMap<&'m str, usize>,
    /// Clusters, outermost first.
    pub groups: Vec<usize>,
    pub nodes: Vec<usize>,
    pub edges: Vec<EdgeView<'m>>,
    pub pads: Pads,
    /// Half of `flowchart.subGraphTitleMargin.top`.
    pub title_top: f64,
}

impl<'m> Prepared<'m> {
    pub(crate) fn view(&self, id: &str) -> Option<&NodeView<'m>> {
        self.by_id.get(id).map(|&i| &self.views[i])
    }
}

/// The `flowchart` section of the config.
pub(crate) fn section(config: &Map) -> Option<&Map> {
    match config.get("flowchart") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    }
}

/// `titleMarginTop`: `flowchart.subGraphTitleMargin.top` in px. The `swimlane` layout places
/// its titles its own way.
fn title_margin_top(config: &Map) -> f64 {
    if super::lanes::is_swimlane_layout(config) {
        return 0.0;
    }
    let Some(margin) = section(config).and_then(|s| s.get("subGraphTitleMargin")) else {
        return 0.0;
    };
    let Value::Obj(m) = margin else { return 0.0 };
    let Some(top) = m.get("top") else { return 0.0 };
    let mut one = Map::new();
    one.insert("top", top.clone());
    let mut defaults = Map::new();
    defaults.insert("top", Value::Num(0.0));
    config_length(Some(&one), &defaults, "top").unwrap_or(0.0)
}

fn vertex_shape(v: &FlowVertex) -> &'static str {
    if v.img.is_some() {
        return "img";
    }
    if v.icon.as_deref().is_some_and(|i| !i.is_empty()) {
        return "icon";
    }
    canonical_shape(v.ty.as_deref())
}

fn arrows(ty: &str, stroke: &str) -> (&'static str, &'static str) {
    if stroke == "invisible" || ty == "arrow_open" {
        return ("none", "none");
    }
    if let Some(single) = ty.strip_prefix("double_") {
        let s = match single {
            "arrow_point" => "arrow_point",
            "arrow_circle" => "arrow_circle",
            "arrow_cross" => "arrow_cross",
            "arrow_open" => "arrow_open",
            _ => "none",
        };
        return (s, s);
    }
    (
        "none",
        match ty {
            "arrow_circle" => "arrow_circle",
            "arrow_cross" => "arrow_cross",
            _ => "arrow_point",
        },
    )
}

/// The classes every vertex's style starts from.
const NODE_CLASSES: [&str; 2] = ["default", "node"];

/// Everything the views and the graph are measured with (`Measure`).
struct Measure<'c, 'm> {
    ctx: &'c RenderContext<'c>,
    font: FontKey,
    pads: Pads,
    wrap: f64,
    min_width: f64,
    title_margin: f64,
    always: bool,
    auto_wrap: bool,
    styles: StyleCache<'m>,
    global_curve: Option<&'c str>,
}

impl Measure<'_, '_> {
    /// `m.label`.
    fn label(&self, text: &str, markdown: bool, f: &FontKey, max: f64, bits: u32) -> MeasuredLabel {
        let source = label_source(text, markdown, self.always);
        let unwrapped = source.markup == Markup::Markdown && !self.auto_wrap;
        layout_label(
            &source.text,
            f,
            if unwrapped { f64::INFINITY } else { max },
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                style: bits,
                keep_words: !self.ctx.units.cells,
                inline: Some(&self.ctx.inline),
            },
        )
    }

    /// `m.curveOf(...own)`.
    fn curve_of(&self, own: &[Option<&str>]) -> EdgeCurve {
        resolve_curve(own, self.global_curve, EdgeCurve::Rounded)
    }
}

/// `configCurve`: the curve the diagram's own config key sets.
fn config_curve<'c>(model: &FlowModel, config: &'c Map) -> Option<&'c str> {
    let swim = if model.swimlane {
        match config.get("swimlane") {
            Some(Value::Obj(m)) => m.get("curve").and_then(Value::as_str),
            _ => None,
        }
    } else {
        None
    };
    swim.or_else(|| {
        section(config)
            .and_then(|s| s.get("curve"))
            .and_then(Value::as_str)
    })
}

/// `prepare`: measures the model and builds the graph the layout engine gets.
pub(crate) fn prepare<'m>(model: &'m FlowModel, ctx: &'m RenderContext<'m>) -> Prepared<'m> {
    let theme = &ctx.theme;
    let config = ctx.config;
    let flow = section(config);
    static DEFAULTS: std::sync::OnceLock<Map> = std::sync::OnceLock::new();
    let defaults = DEFAULTS.get_or_init(|| match super::generated::flowchart_config_defaults() {
        Some(Value::Obj(m)) => m,
        _ => Map::new(),
    });
    let length = |key: &str| config_length(flow, defaults, key);
    let font = FontKey {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: 400.0,
    };
    let pad = length("padding").unwrap_or(15.0);
    let wrap = ctx
        .units
        .x_from_px(length("wrappingWidth").unwrap_or(0.0), 0.0);
    let m = Measure {
        ctx,
        font,
        pads: theme_pads(theme, pad),
        wrap: if wrap == 0.0 || wrap.is_nan() {
            ctx.units.builder.wrap_width
        } else {
            wrap
        },
        min_width: length("minNodeWidth").unwrap_or(0.0),
        title_margin: if ctx.units.cells {
            0.0
        } else {
            title_margin_top(config)
        },
        always: config.flag("markdownAlwaysOn") == Some(true),
        auto_wrap: config.flag("markdownAutoWrap") != Some(false),
        styles: StyleCache::new(
            model
                .classes
                .iter()
                .map(|c| (c.id.as_str(), c.styles.as_slice())),
        ),
        global_curve: config.str("curve"),
    };
    let root_dir = dir_of(Some(&model.direction)).unwrap_or(Dir::TB);
    let nest = Nesting::new(model, root_dir);
    let (views, by_id, groups, nodes) = node_views(model, &nest, &m);
    let edges = edge_views(model, &nest, &by_id, &m);
    let mut graph = layout_graph(
        model, root_dir, &nest, &views, &groups, &nodes, &edges, &m, &length,
    );
    with_config_pins(&mut graph, config, |id| vec![id.to_string()]);
    Prepared {
        graph,
        views,
        by_id,
        groups,
        nodes,
        edges,
        pads: m.pads,
        title_top: m.title_margin / 2.0,
    }
}

type Views<'m> = (
    Vec<NodeView<'m>>,
    HashMap<&'m str, usize>,
    Vec<usize>,
    Vec<usize>,
);

/// `nodeViews`: one view per drawn subgraph and vertex, measured; clusters outermost first.
fn node_views<'m>(model: &'m FlowModel, nest: &Nesting<'m>, m: &Measure<'m, 'm>) -> Views<'m> {
    let mut views: Vec<NodeView<'m>> =
        Vec::with_capacity(model.vertices.len() + model.subgraphs.len());
    let mut by_id: HashMap<&'m str, usize> = HashMap::with_capacity(views.capacity());
    let mut groups: Vec<usize> = Vec::new();
    let mut nodes: Vec<usize> = Vec::new();
    let empty_classes: &'m [String] = &[];
    let blank =
        |id: &'m str, ast: &'m str, group: bool, shape: &'static str, style: Rc<CheckedStyle>| {
            NodeView {
                id,
                ast,
                group,
                shape,
                label: MeasuredLabel::default(),
                w: 0.0,
                h: 0.0,
                dy: 0.0,
                dx: 0.0,
                frame: None,
                style,
                classes: empty_classes,
                parent: nest.parent_of.get(id).cloned(),
                vertex: None,
                depth: nest.depth_of(id),
                order: None,
                block: None,
            }
        };
    for sg in &model.subgraphs {
        if nest.collapsed_into.contains_key(&sg.id) {
            continue;
        }
        let collapsed = nest.is_collapsed(&sg.id);
        let style = m.styles.style_of(&[], &sg.classes, None);
        let mut view = blank(
            &sg.id,
            &sg.ast,
            !collapsed,
            if collapsed { "collapsedGroup" } else { "rect" },
            style,
        );
        view.classes = &sg.classes;
        view.order = nest.order.get(&sg.id).copied();
        let k = match by_id.get(sg.id.as_str()) {
            // A repeated id: the later view replaces the earlier in the map.
            Some(&k) => {
                views[k] = view;
                groups.retain(|&g| g != k);
                nodes.retain(|&n| n != k);
                k
            }
            None => {
                views.push(view);
                by_id.insert(&sg.id, views.len() - 1);
                views.len() - 1
            }
        };
        if collapsed {
            nodes.push(k);
        } else {
            groups.push(k);
        }
    }
    for v in &model.vertices {
        if nest.collapsed_into.contains_key(&v.id) {
            continue;
        }
        if let Some(&k) = by_id.get(v.id.as_str()) {
            // A vertex named like a subgraph styles the subgraph (v12).
            views[k].classes = &v.classes;
            views[k].style = m.styles.style_of(&[], &v.classes, Some(&v.styles));
            continue;
        }
        let style = m
            .styles
            .style_of(&NODE_CLASSES, &v.classes, Some(&v.styles));
        let mut view = blank(&v.id, &v.ast, false, vertex_shape(v), style);
        view.vertex = Some(v);
        view.classes = &v.classes;
        views.push(view);
        by_id.insert(&v.id, views.len() - 1);
        nodes.push(views.len() - 1);
    }
    for &k in &nodes {
        let view = &mut views[k];
        if let Some(sg) = nest.subgraphs.get(view.id) {
            measure_node(
                view,
                &sg.title,
                sg.label_type == LabelType::Markdown,
                m,
                None,
            );
        } else if let Some(v) = view.vertex {
            measure_node(
                view,
                &v.text,
                v.label_type == LabelType::Markdown,
                m,
                Some(v),
            );
            if view.shape == "fork" && !m.ctx.units.cells && sideways(nest.flow_dir(view.id)) {
                std::mem::swap(&mut view.w, &mut view.h);
            }
        }
    }
    for &k in &groups {
        let view = &mut views[k];
        let sg = nest.subgraphs[view.id];
        let (f, bits) = text_style(&view.style, &m.font);
        view.label = m.label(
            &sg.title,
            sg.label_type == LabelType::Markdown,
            &f,
            f64::INFINITY,
            bits,
        );
    }
    groups.sort_by_key(|&g| views[g].depth);
    (views, by_id, groups, nodes)
}

/// `keepsWidth`: round shapes and collapsed subgraphs keep their label's width.
fn keeps_width(shape: &str) -> bool {
    matches!(shape, "circle" | "dbl-circ" | "collapsedGroup")
}

/// Whether `v` is drawn as the open block of its id: metadata may have given it another shape.
fn is_block(v: &FlowVertex) -> bool {
    v.ty.as_deref() == Some("embed")
}

fn measure_node<'m>(
    view: &mut NodeView<'m>,
    text: &str,
    markdown: bool,
    m: &Measure<'m, '_>,
    v: Option<&FlowVertex>,
) {
    let (f, bits) = text_style(&view.style, &m.font);
    if let Some(v) = v {
        // A block's title stays on one line: the strip is as wide as the inner diagram allows.
        if v.folded {
            // Without a title it shows its id, as a collapsed subgraph does.
            let title = if text.is_empty() { view.id } else { text };
            view.label = m.label(title, markdown, &f, f64::INFINITY, bits);
            let name = m.ctx.folded_type(view.id).unwrap_or("");
            let f = FontKey {
                size: FOLDED_TYPE_SIZE,
                ..f
            };
            let units = m.ctx.units;
            let fold = Fold::new(name, |t| {
                // Text output writes the type as it is.
                let t = if units.cells { name } else { t };
                m.label(t, false, &f, f64::INFINITY, 0)
            });
            let size = if units.cells {
                folded_cells(&view.label, &fold, units.builder.node_pad)
            } else {
                fold.size(&view.label)
            };
            (view.w, view.h) = (size.width, size.height);
            view.block = Some(BlockView::Folded(fold));
            return;
        }
        if let Some(inner) = m.ctx.embed(view.id).filter(|_| is_block(v)) {
            view.label = m.label(text, markdown, &f, f64::INFINITY, bits);
            let (width, height) = (view.label.width, view.label.height);
            let size = framed_size(inner, Size { width, height });
            (view.w, view.h) = (size.width, size.height);
            // The title is centred in its strip.
            if height > 0.0 {
                view.dy = -view.h / 2.0 + title_strip(height) / 2.0;
            }
            view.block = Some(BlockView::Open(inner));
            return;
        }
        if let Some(inner) = m.ctx.embed_text(view.id).filter(|_| is_block(v)) {
            view.label = m.label(text, markdown, &f, f64::INFINITY, bits);
            let pad = m.ctx.units.builder.node_pad;
            let size = embed_text_size((inner.columns, inner.rows), &view.label, pad);
            (view.w, view.h) = (size.width, size.height);
            view.block = Some(BlockView::Text(inner));
            return;
        }
    }
    let has = shape_has_label(view.shape);
    let asset =
        v.is_some_and(|v| v.img.is_some() || v.icon.as_deref().is_some_and(|i| !i.is_empty()));
    view.label = m.label(
        if has || asset { text } else { "" },
        markdown,
        &f,
        m.wrap,
        bits,
    );
    let lw = view.label.width;
    if m.ctx.units.cells {
        // A text-form box: the label, its padding and a border cell on each side.
        let pad = m.ctx.units.builder.node_pad;
        view.w = lw + 2.0 * (pad.0 + 1.0);
        view.h = view.label.lines.len() as f64 + 2.0 * (pad.1 + 1.0);
        view.dy = 0.0;
        return;
    }
    let lh = view.label.height;
    let s = match v {
        Some(v) if asset => asset_size(v, lw, lh, m.pads.pad),
        _ => shape_size(
            view.shape,
            if lw > 0.0 && has && !keeps_width(view.shape) {
                lw.max(m.min_width)
            } else {
                lw
            },
            lh,
            &m.pads,
        ),
    };
    view.w = s.w;
    view.h = s.h;
    view.dy = s.dy;
    view.dx = s.dx.unwrap_or(0.0);
    view.frame = s.frame;
}

/// `edgeViews`: one view per drawn edge.
fn edge_views<'m>(
    model: &'m FlowModel,
    nest: &Nesting<'m>,
    by_id: &HashMap<&'m str, usize>,
    m: &Measure<'_, 'm>,
) -> Vec<EdgeView<'m>> {
    let badge_font = (section(m.ctx.config)
        .and_then(|s| s.get("stepNumbers"))
        .is_some_and(Value::truthy))
    .then(|| FontKey {
        family: m.font.family.clone(),
        size: STEP_BADGE_FONT_SIZE,
        weight: 400.0,
    });
    let mut edges = Vec::with_capacity(model.edges.len());
    let mut ids: HashSet<String> = HashSet::with_capacity(model.edges.len());
    let cc = config_curve(model, m.ctx.config);
    for e in &model.edges {
        let source = nest.collapsed_into.get(&e.start).unwrap_or(&e.start);
        let target = nest.collapsed_into.get(&e.end).unwrap_or(&e.end);
        if !by_id.contains_key(source.as_str()) || !by_id.contains_key(target.as_str()) {
            continue;
        }
        if source == target
            && (nest.collapsed_into.contains_key(&e.start)
                || nest.collapsed_into.contains_key(&e.end))
        {
            continue;
        }
        let mut id = e.id.clone();
        let mut n = 2;
        while ids.contains(&id) {
            id = format!("{}#{n}", e.id);
            n += 1;
        }
        ids.insert(id.clone());
        let (start, end) = arrows(&e.ty, &e.stroke);
        let own: Option<Vec<String>> = if model.default_style.is_some() || e.style.is_some() {
            let mut o = model.default_style.clone().unwrap_or_default();
            o.extend(e.style.iter().flatten().cloned());
            Some(o)
        } else {
            None
        };
        let style = m.styles.style_of(&[], &e.classes, own.as_deref());
        let (f, bits) = text_style(&style, &m.font);
        let label = m.label(
            &e.text,
            e.label_type == LabelType::Markdown,
            &f,
            m.ctx.units.builder.edge_wrap,
            bits,
        );
        let curve = m.curve_of(&[
            e.interpolate.as_deref(),
            model.default_interpolate.as_deref(),
            cc,
        ]);
        edges.push(EdgeView {
            edge: e,
            id,
            source: source.clone(),
            target: target.clone(),
            label,
            style,
            start,
            end,
            curve,
            step_badge_half_width: measure_step_badge_half_width(
                e.ext.step,
                badge_font.as_ref(),
                &m.ctx.measurer,
            ),
        });
    }
    edges
}

/// `layoutGraph`.
#[allow(clippy::too_many_arguments)]
fn layout_graph(
    model: &FlowModel,
    root_dir: Dir,
    nest: &Nesting<'_>,
    views: &[NodeView<'_>],
    groups: &[usize],
    nodes: &[usize],
    edges: &[EdgeView<'_>],
    m: &Measure<'_, '_>,
    length: &dyn Fn(&str) -> Option<f64>,
) -> LayoutGraph {
    let units = m.ctx.units;
    let cells = units.cells;
    let b = &units.builder;
    let theme = &m.ctx.theme;
    let head = point_trim(
        theme.number("arrowheadGap"),
        theme.number("arrowheadLength"),
    ) + LEAD;
    let min_rank = if sideways(root_dir) {
        units.x_from_px(head, 0.0)
    } else {
        units.y_from_px(head, 0.0)
    };
    let (spacing, turned_spacing) = graph_spacing(units, root_dir, length, min_rank);
    let curve = m.curve_of(&[
        model.default_interpolate.as_deref(),
        config_curve(model, m.ctx.config),
    ]);
    let titles = GroupTitles::new(m.ctx.config, "flowchart", true, true);
    let layout_nodes = nodes
        .iter()
        .map(|&k| {
            let n = &views[k];
            // A text-form box leaves the span to the engine's `corner` metric.
            let span = (!cells && n.shape != "img" && n.shape != "icon")
                .then(|| shape_span(n.shape, n.w, n.h, sideways(nest.flow_dir(n.id))));
            layout_node(
                n.id,
                n.w,
                n.h,
                n.shape,
                n.parent.as_deref(),
                span,
                n.vertex.and_then(|v| v.pin).filter(|_| !cells),
                n.vertex.and_then(|v| v.metadata.as_ref()),
            )
        })
        .collect();
    let layout_groups = groups
        .iter()
        .map(|&k| {
            let g = &views[k];
            let sg = nest.subgraphs.get(g.id).copied();
            let titled = g.label.height > 0.0;
            let meta = sg.and_then(|s| s.metadata.as_ref());
            // Text output keeps the title on the top border.
            let at = if titled && !cells {
                titles.read(meta.and_then(|md| md.get("titlePosition")))
            } else {
                None
            };
            let mut group = LayoutGroup {
                id: g.id.to_string(),
                padding: group_padding(b, titled, 0.0),
                ..Default::default()
            };
            title_group(
                &mut group,
                Size {
                    width: g.label.width,
                    height: g.label.height,
                },
                at,
            );
            if titled && m.title_margin > 0.0 {
                group.title_room = Some(m.title_margin);
            }
            group.parent = g.parent.clone();
            copy_placement(&mut group.placement, meta);
            group.direction = dir_of(sg.and_then(|s| s.dir.as_deref()));
            if let Some(Value::Str(a)) = meta.and_then(|md| md.get("algorithm")) {
                group.algorithm = Some(a.clone());
            }
            group
        })
        .collect();
    let layout_edges = edges
        .iter()
        .map(|e| {
            let mut edge: LayoutEdge = labelled_edge(
                b,
                &e.id,
                &e.source,
                &e.target,
                Some(Size {
                    width: e.label.width,
                    height: e.label.height,
                }),
                e.edge.length.map_or(1.0, |l| l as f64),
            );
            let source = e.start != "none";
            let target = e.end != "none";
            if source || !target {
                edge.heads = Some(Heads { source, target });
            }
            edge
        })
        .collect();
    LayoutGraph {
        direction: root_dir,
        nodes: layout_nodes,
        groups: layout_groups,
        edges: layout_edges,
        spacing,
        turned_spacing,
        diagram_padding: Some(if cells {
            b.diagram_padding
        } else {
            length("diagramPadding")
                .unwrap_or(b.diagram_padding)
                .max(0.0)
        }),
        routing: Some(if cells {
            EdgeRouting::Stepped
        } else {
            curve_routing(curve)
        }),
        metrics: Some(units.engine),
        grid: units.grid,
        head_room: Some(b.head_room),
        ..Default::default()
    }
}
