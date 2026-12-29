//! The mindmap layout: `src/layout/{layout,prepare,metrics,outline}.ts`. Measures every label,
//! sizes each shape with v12's formulas, reserves the `::icon()` slot, joins each node to its
//! parent and lays the graph out with the engine `layout` names (`tree` by default).

use super::{MindmapModel, MindmapNode, Shape};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::types::{
    LayoutEdge, LayoutError, LayoutGraph, LayoutModel, LayoutNode, LayoutSpacing, LayoutWarning,
};
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::layout::{compass, layered, title_ladder, tree};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::text::{
    label::{layout_label, LabelOptions, MeasuredLabel},
    label_source, FontKey,
};
use crate::v13::diagrams::chart_kit::js_number_of as js_to_number;
use crate::v13::shared::layout::pin::{with_config_pins, with_placement_keys};
use crate::v13::shared::shapes::outline::{cloud_outline, from_corner, outline_box, Outline};

/// `MINDMAP_METRICS.padding` and `maxNodeWidth`.
const PADDING: f64 = 10.0;
const MAX_NODE_WIDTH: f64 = 200.0;
const ICON_SLOT: f64 = 50.0;
const ICON_MIN_HEIGHT: f64 = 60.0;
const ICON_GLYPH: f64 = 40.0;
pub(crate) const FONT_WEIGHT_NORMAL: f64 = 400.0;
const BOLD_FONT_WEIGHT: f64 = 700.0;

/// `ShapeMetrics`.
struct ShapeMetrics {
    pad: Option<f64>,
    pad_scale: f64,
    grow: (f64, f64),
    min_grow: Option<f64>,
    themed: Option<(&'static str, &'static str)>,
    slant: Option<f64>,
}

fn metrics(shape: Shape) -> ShapeMetrics {
    let base = ShapeMetrics {
        pad: None,
        pad_scale: 1.0,
        grow: (1.0, 1.0),
        min_grow: None,
        themed: None,
        slant: None,
    };
    match shape {
        Shape::Default => ShapeMetrics {
            grow: (4.0, 1.0),
            ..base
        },
        Shape::Rounded => ShapeMetrics {
            pad: Some(15.0),
            grow: (2.0, 2.0),
            ..base
        },
        Shape::Rect => ShapeMetrics {
            pad: Some(10.0),
            grow: (2.0, 2.0),
            themed: Some(("nodePaddingX", "nodePaddingY")),
            ..base
        },
        Shape::Circle => ShapeMetrics {
            grow: (0.0, 0.0),
            themed: Some(("circlePadding", "circlePadding")),
            ..base
        },
        Shape::Cloud => base,
        Shape::Bang => ShapeMetrics {
            grow: (5.0, 4.0),
            min_grow: Some(20.0),
            ..base
        },
        Shape::Hexagon => ShapeMetrics {
            pad_scale: 2.0,
            themed: Some(("hexagonPaddingX", "hexagonPaddingY")),
            slant: Some(4.0),
            ..base
        },
    }
}

/// `MindmapIconSlot`.
pub(crate) struct IconSlot {
    pub(crate) at: (f64, f64),
    pub(crate) text: MeasuredLabel,
    pub(crate) size: f64,
}

/// `MindmapNodeView`.
pub(crate) struct NodeView {
    pub(crate) id: String,
    pub(crate) index: usize,
    pub(crate) shape: Shape,
    pub(crate) label: MeasuredLabel,
    pub(crate) width: f64,
    pub(crate) height: f64,
    /// `frame`: `dx`, `dy`, `width`, `height`.
    pub(crate) frame: (f64, f64, f64, f64),
    pub(crate) label_at: (f64, f64),
    pub(crate) point: Option<f64>,
    pub(crate) outline: Option<Outline>,
    pub(crate) icon: Option<IconSlot>,
}

/// `MindmapEdgeView`.
pub(crate) struct EdgeView {
    pub(crate) id: String,
    pub(crate) child: usize,
}

/// `MindmapLayout`.
pub(crate) struct MindmapLayout {
    pub(crate) model: LayoutModel,
    pub(crate) nodes: Vec<NodeView>,
    pub(crate) edges: Vec<EdgeView>,
}

struct Build<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    font: FontKey,
    root_font: FontKey,
    wrap: f64,
    padding: f64,
    rounded: bool,
    always: bool,
}

/// `lengthOf`: a number (or a whole numeric string) of at least 0, or above 0 when `positive`.
fn length_of(ctx: &RenderContext<'_>, path: &str, fallback: f64, positive: bool) -> f64 {
    use crate::v13::core::config::Value;
    let n = match ctx.config.at(path) {
        Some(Value::Num(n)) => *n,
        Some(Value::Str(s)) if is_numeric(s) => js_to_number(s),
        _ => return fallback,
    };
    if n.is_finite() && if positive { n > 0.0 } else { n >= 0.0 } {
        n
    } else {
        fallback
    }
}

/// `NUMERIC` of `shared/config/readers`: `^-?\d+(\.\d+)?$`.
fn is_numeric(s: &str) -> bool {
    let b = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match b.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (b, None),
    };
    !int.is_empty()
        && int.bytes().all(|c| c.is_ascii_digit())
        && frac.is_none_or(|f| !f.is_empty() && f.bytes().all(|c| c.is_ascii_digit()))
}

/// `rootFontWeight`.
pub(crate) fn root_font_weight(ctx: &RenderContext<'_>) -> f64 {
    let value = ctx.theme.value("mindmapRootFontWeight");
    if value == "bold" {
        return BOLD_FONT_WEIGHT;
    }
    let n = js_to_number(&value);
    if n.is_finite() && n > 0.0 {
        n
    } else {
        FONT_WEIGHT_NORMAL
    }
}

impl Build<'_, '_> {
    fn pad(&self, m: &ShapeMetrics, x: bool) -> f64 {
        let base = m.pad.unwrap_or(self.padding * m.pad_scale);
        match m.themed {
            Some((nx, ny)) => self.ctx.theme.padding(if x { nx } else { ny }, base),
            None => base,
        }
    }

    fn slant(&self, m: &ShapeMetrics) -> Option<f64> {
        let s = m.slant?;
        let f = self.ctx.theme.number("hexagonSlant");
        Some(if f.is_finite() && f > 0.0 { f } else { s })
    }

    fn icon_text(&self, raw: &str) -> (MeasuredLabel, f64) {
        let side = ICON_GLYPH;
        let text = crate::v13::core::svg::style::js_trim(raw);
        let tags = self.ctx.inline.tags_only();
        let at = |size: f64| {
            layout_label(
                text,
                &FontKey {
                    size,
                    ..self.font.clone()
                },
                9_007_199_254_740_991.0,
                &self.ctx.measurer,
                LabelOptions {
                    inline: Some(&tags),
                    ..LabelOptions::default()
                },
            )
        };
        let full = at(self.font.size);
        let fit = js_min(
            js_min(1.0, side / js_max(full.width, 1.0)),
            side / js_max(full.height, 1.0),
        );
        if fit >= 1.0 {
            return (full, self.font.size);
        }
        let size = self.font.size * fit;
        (at(size), size)
    }
}

struct Frame {
    width: f64,
    height: f64,
    arc_width: f64,
    label_at: (f64, f64),
    icon: Option<IconSlot>,
}

fn frame_of(
    b: &Build<'_, '_>,
    shape: Shape,
    label: &MeasuredLabel,
    icon: Option<(MeasuredLabel, f64)>,
) -> Frame {
    let m = metrics(shape);
    if shape == Shape::Circle {
        let d = crate::fdlibm::hypot(label.width, label.height) + 2.0 * b.pad(&m, true);
        let Some((text, size)) = icon else {
            return Frame {
                width: d,
                height: d,
                arc_width: d,
                label_at: (0.0, 0.0),
                icon: None,
            };
        };
        return Frame {
            width: d + ICON_SLOT,
            arc_width: d + ICON_SLOT,
            height: d + ICON_SLOT,
            label_at: (0.0, ICON_SLOT / 2.0),
            icon: Some(IconSlot {
                at: (0.0, -label.height / 2.0),
                text,
                size,
            }),
        };
    }
    let mut width = label.width + m.grow.0 * b.pad(&m, true);
    let mut height = label.height + m.grow.1 * b.pad(&m, false);
    let unclamped = width;
    if let Some(g) = m.min_grow {
        width = js_max(width, label.width + g);
        height = js_max(height, label.height + g);
    }
    if let Some(slant) = b.slant(&m) {
        width += (2.0 * height) / slant;
    }
    let Some((text, size)) = icon else {
        return Frame {
            width,
            height,
            arc_width: unclamped,
            label_at: (0.0, 0.0),
            icon: None,
        };
    };
    Frame {
        width: width + ICON_SLOT,
        arc_width: unclamped + ICON_SLOT,
        height: js_max(height, ICON_MIN_HEIGHT),
        label_at: (ICON_SLOT / 2.0, 0.0),
        icon: Some(IconSlot {
            at: (-label.width / 2.0, 0.0),
            text,
            size,
        }),
    }
}

/// `bangOutline`.
fn bang_outline(w: f64, h: f64, arc_width: f64) -> Outline {
    let r = 0.15 * arc_width;
    let s = r * 0.8;
    from_corner(
        w,
        h,
        false,
        &[
            [r, r, 1.0, w * 0.25, -h * 0.1],
            [r, r, 1.0, w * 0.25, 0.0],
            [r, r, 1.0, w * 0.25, 0.0],
            [r, r, 1.0, w * 0.25, h * 0.1],
            [r, r, 1.0, w * 0.15, h * 0.33],
            [s, s, 1.0, 0.0, h * 0.34],
            [r, r, 1.0, -w * 0.15, h * 0.33],
            [r, r, 1.0, -w * 0.25, h * 0.15],
            [r, r, 1.0, -w * 0.25, 0.0],
            [r, r, 1.0, -w * 0.25, 0.0],
            [r, r, 1.0, -w * 0.25, -h * 0.15],
            [r, r, 1.0, -w * 0.1, -h * 0.33],
            [s, s, 1.0, 0.0, -h * 0.34],
            [r, r, 1.0, w * 0.1, -h * 0.33],
        ],
    )
}

fn label_of(b: &Build<'_, '_>, node: &MindmapNode) -> MeasuredLabel {
    let source = label_source(&node.label, node.markdown, b.always);
    let font = if node.section.is_none() {
        &b.root_font
    } else {
        &b.font
    };
    layout_label(
        &source.text,
        font,
        b.wrap,
        &b.ctx.measurer,
        LabelOptions {
            markup: source.markup,
            keep_words: !b.ctx.units.cells,
            inline: Some(&b.ctx.inline),
            ..LabelOptions::default()
        },
    )
}

fn node_view(b: &Build<'_, '_>, model: &MindmapModel, index: usize) -> NodeView {
    let node = &model.nodes[index];
    let label = label_of(b, node);
    let shape = if node.shape == Shape::Default && b.rounded {
        Shape::Rounded
    } else {
        node.shape
    };
    let icon = node.icon.as_deref().map(|t| b.icon_text(t));
    let f = frame_of(b, shape, &label, icon);
    if matches!(shape, Shape::Cloud | Shape::Bang) {
        let outline = if shape == Shape::Cloud {
            cloud_outline(f.width, f.height)
        } else {
            bang_outline(f.width, f.height, f.arc_width)
        };
        let bx = outline_box(&outline);
        return NodeView {
            id: node.ast.clone(),
            index,
            shape,
            label,
            width: bx.x1 - bx.x0,
            height: bx.y1 - bx.y0,
            frame: (
                -(bx.x0 + bx.x1) / 2.0,
                -(bx.y0 + bx.y1) / 2.0,
                f.width,
                f.height,
            ),
            label_at: f.label_at,
            point: None,
            outline: Some(outline),
            icon: f.icon,
        };
    }
    let slant = b.slant(&metrics(shape));
    NodeView {
        id: node.ast.clone(),
        index,
        shape,
        label,
        width: f.width,
        height: f.height,
        frame: (0.0, 0.0, f.width, f.height),
        label_at: f.label_at,
        point: slant.map(|s| f.height / s),
        outline: None,
        icon: f.icon,
    }
}

/// The engine `layout` names, through the plugin's aliases (`layoutName`, `Registry.layout`).
/// The plugin engines (`crate::v13::layout`) come first; any other name draws with the
/// diagram's default.
fn engine_of(name: &str) -> fn(&LayoutGraph) -> Result<LayoutModel, LayoutError> {
    match name {
        "layered" | "dagre" => layered::layered,
        "compass" => compass::compass,
        _ => tree::tree,
    }
}

/// The fonts and lengths the nodes are measured with.
fn build<'a, 'c>(ctx: &'a RenderContext<'c>) -> Build<'a, 'c> {
    let padding = length_of(ctx, "mindmap.padding", PADDING, false);
    let max_width = js_min(
        js_max(
            length_of(ctx, "mindmap.maxNodeWidth", MAX_NODE_WIDTH, true),
            120.0,
        ),
        1200.0,
    );
    let font = FontKey {
        family: ctx.theme.value("fontFamily"),
        size: ctx.theme.number("fontSize"),
        weight: FONT_WEIGHT_NORMAL,
    };
    Build {
        ctx,
        root_font: FontKey {
            weight: root_font_weight(ctx),
            ..font.clone()
        },
        font,
        wrap: js_max(ctx.units.x_from_px(max_width, 0.0), 1.0),
        padding,
        rounded: ctx.theme.value("mindmapRoundedNodes") == "true",
        always: ctx.config.flag("markdownAlwaysOn") == Some(true),
    }
}

/// Each node's label, all the text output needs of a layout.
pub(crate) fn labels(model: &MindmapModel, ctx: &RenderContext<'_>) -> Vec<MeasuredLabel> {
    let b = build(ctx);
    model.nodes.iter().map(|n| label_of(&b, n)).collect()
}

/// `layoutMindmap`: measures the model and lays it out.
pub(crate) fn layout(model: &MindmapModel, ctx: &RenderContext<'_>) -> MindmapLayout {
    let b = build(ctx);
    let padding = b.padding;
    let nodes: Vec<NodeView> = (0..model.nodes.len())
        .map(|i| node_view(&b, model, i))
        .collect();
    let mut edges = Vec::new();
    let mut layout_edges = Vec::new();
    for (i, n) in model.nodes.iter().enumerate() {
        let Some(p) = n.parent else { continue };
        let id = format!("edge:{}", nodes[i].id);
        layout_edges.push(LayoutEdge {
            id: id.clone(),
            source: nodes[p].id.clone(),
            target: nodes[i].id.clone(),
            min_len: 1.0,
            ..LayoutEdge::default()
        });
        edges.push(EdgeView { id, child: i });
    }
    let mut graph = LayoutGraph {
        two_sided: true,
        nodes: nodes
            .iter()
            .map(|v| LayoutNode {
                id: v.id.clone(),
                width: v.width,
                height: v.height,
                shape: Some(v.shape.name().to_string()),
                ..LayoutNode::default()
            })
            .collect(),
        edges: layout_edges,
        spacing: LayoutSpacing {
            node: 20.0,
            rank: 40.0,
            edge: PX_BUILDER.spacing.2,
        },
        diagram_padding: Some(padding),
        ..LayoutGraph::default()
    };
    with_config_pins(&mut graph, ctx.config, |id| vec![format!("n:{id}")]);
    with_placement_keys(&mut graph, ctx.config, |id| {
        model
            .nodes
            .iter()
            .find(|n| n.ast == id)
            .map(|n| n.id.clone())
    });
    let name = match ctx.config.str("layout").unwrap_or("layered") {
        "cose-bilkent" => "tree",
        n => n,
    };
    let model = crate::v13::layout::plugin_layout(ctx, &graph).unwrap_or_else(|| {
        let engine = engine_of(name);
        let call = |g: &LayoutGraph, _w: &mut Vec<LayoutWarning>| engine(g);
        title_ladder::layout_titles(&call, &graph, &mut Vec::new()).unwrap_or_default()
    });
    MindmapLayout {
        model,
        nodes,
        edges,
    }
}
