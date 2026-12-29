//! The requirement layout: `packages/diagram-requirement/src/layout/`
//! `{prepare,metrics,curve,layout}.ts`. Every box is measured as v12's `requirementBox` (in
//! cells, as a text box) and every relation label measured, then the graph goes to the layout
//! engine.

use std::collections::HashMap;

use super::{BoxDef, Fields, MarkdownField, Relation, RequirementModel};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::types::{
    EdgeCurve, EdgeRouting, EndMarker, Heads, LayoutGraph, LayoutModel, LayoutNode, LayoutSpacing,
    Size,
};
use crate::v13::core::layout::units::{LayoutMetrics, PX_ENGINE};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::{check_style, CheckedStyle};
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::measurer::style::BOLD;
use crate::v13::core::text::{layout_label, FontKey, LabelOptions, Markup, MeasuredLabel};
use crate::v13::diagrams::erreq_kit::{layout_graph, read_label};
use crate::v13::shared::layout::graph::{labelled_edge, sideways};
use crate::v13::shared::layout::pin::{with_config_pins, with_placement_keys};
use crate::v13::shared::svg::graph::text_style;
use crate::v13::shared::svg::route::{curve_routing, resolve_curve};

/// `REQUIREMENT_METRICS`.
pub(super) mod m {
    pub const PADDING: f64 = 20.0;
    pub const GAP: f64 = 20.0;
    pub const BODY_INSET: f64 = 10.0;
    pub const DIVIDER_LIFT: f64 = 0.01;
    pub const CHEVRON_LENGTH: f64 = 20.0;
    pub const CHEVRON_WIDTH: f64 = 20.0;
    pub const CIRCLE_CX: f64 = 10.0;
    pub const CIRCLE_R: f64 = 9.0;
    pub const MARKER_STROKE: f64 = 1.0;
    pub const MAX_MARKER_STROKE: f64 = 8.0;
    pub const MAX_ARROW_SCALE: f64 = 2.0;
    pub const SPACING: f64 = 50.0;
    pub const TITLE_MARGIN: f64 = 25.0;
    pub const VIEW_BOX_PADDING: f64 = 8.0;
}

/// `REQUIREMENT_CELL_METRICS`: the cells a body value may take before it is cut, the width of
/// the ASCII `contains` mark, the least rank gap.
const CELL_VALUE: i64 = 40;
const CELL_CONTAINS_WIDTH: f64 = 3.0;
const CELL_RANK: f64 = 6.0;

/// `MarkerGeometry`.
#[derive(Debug, Clone, Copy)]
pub(super) struct MarkerGeometry {
    pub stroke: f64,
    pub arrow_scale: f64,
}

fn within(v: f64, max: f64, fallback: f64) -> f64 {
    if v.is_finite() && v >= 0.0 {
        v.min(max)
    } else {
        fallback
    }
}

/// `markerGeometry(theme)`.
fn marker_geometry(ctx: &RenderContext<'_>) -> MarkerGeometry {
    let scale = ctx.theme.number("relationArrowScale");
    MarkerGeometry {
        stroke: within(
            ctx.theme.number("relationStrokeWidth"),
            m::MAX_MARKER_STROKE,
            m::MARKER_STROKE,
        ),
        arrow_scale: if scale > 0.0 {
            within(scale, m::MAX_ARROW_SCALE, 1.0)
        } else {
            1.0
        },
    }
}

/// `markerRoom(g)`: the larger extent of the two markers, rounded up.
fn marker_room(g: MarkerGeometry) -> EndMarker {
    let r = m::CIRCLE_R + g.stroke / 2.0;
    let (cl, cw) = (m::CIRCLE_CX + r, 2.0 * r);
    let k = g.arrow_scale;
    let length = m::CHEVRON_LENGTH * k;
    let width = m::CHEVRON_WIDTH * k;
    let stroke = g.stroke * k;
    let leg = crate::fdlibm::hypot(length, width / 2.0);
    let al = length + ((stroke / 2.0) * (width / 2.0)) / leg;
    let aw = width + (stroke * length) / leg;
    // `Math.round` (non-negative here) to 1e-9 first, so 20.000000000000004 stays 20.
    let up = |v: f64| (((v * 1e9) + 0.5).floor() / 1e9).ceil();
    EndMarker {
        length: up(al.max(cl)),
        width: up(aw.max(cw)),
    }
}

/// What a box's line shows (`LinePart`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LinePart {
    Kind,
    Name,
    Id,
    Text,
    Risk,
    Verification,
    Type,
    DocRef,
}

impl LinePart {
    pub fn as_str(self) -> &'static str {
        match self {
            LinePart::Kind => "kind",
            LinePart::Name => "name",
            LinePart::Id => "id",
            LinePart::Text => "text",
            LinePart::Risk => "risk",
            LinePart::Verification => "verification",
            LinePart::Type => "type",
            LinePart::DocRef => "docRef",
        }
    }
}

/// `LineView`.
pub(super) struct LineView {
    pub part: LinePart,
    pub label: MeasuredLabel,
    pub x: f64,
    pub y: f64,
    pub start: bool,
    /// Text output: the most cells of the label's first line, and of any other.
    pub cuts: [i64; 2],
}

/// `BoxView`.
pub(super) struct BoxView<'m> {
    pub def: &'m BoxDef,
    pub style: CheckedStyle,
    pub width: f64,
    pub height: f64,
    pub lines: Vec<LineView>,
    pub divider: Option<f64>,
}

/// `RelationView`.
pub(super) struct RelationView<'m> {
    pub data_id: String,
    pub relation: &'m Relation,
    pub source: String,
    pub target: String,
    pub label: MeasuredLabel,
    pub contains: bool,
}

/// `RequirementPrepared` with the engine's model.
pub(super) struct RequirementLayout<'m> {
    pub model: LayoutModel,
    pub boxes: Vec<BoxView<'m>>,
    pub relations: Vec<RelationView<'m>>,
    pub curve: EdgeCurve,
    pub markers: MarkerGeometry,
    pub title: Option<MeasuredLabel>,
    /// The graph the engine laid out.
    pub graph: LayoutGraph,
}

struct Measure<'c, 'a> {
    ctx: &'c RenderContext<'a>,
}

impl Measure<'_, '_> {
    /// `measure(text, f, bits, written)`: `written` `None` is a keyword the layout wrote.
    fn label(&self, text: &str, f: &FontKey, bits: u32, written: Option<bool>) -> MeasuredLabel {
        let (text, markup) = match written {
            None => (text.to_string(), Markup::Plain),
            Some(md) => {
                let s = read_label(text, md, self.ctx);
                (s.text, s.markup)
            }
        };
        layout_label(
            &text,
            f,
            f64::INFINITY,
            &self.ctx.measurer,
            LabelOptions {
                markup,
                style: bits,
                keep_words: false,
                inline: Some(&self.ctx.inline),
            },
        )
    }
}

/// `angled(text)`.
fn angled(text: &str) -> String {
    format!("&lt;&lt;{text}&gt;&gt;")
}

/// A field as drawn: its text, without the backticks of a markdown string, and the mark.
fn written(def: &BoxDef, text: &str, field: Option<MarkdownField>) -> (String, bool) {
    match field {
        // A markdown string is one pair of backticks around the text.
        Some(f) if def.markdown.contains(&f) && text.len() >= 2 => {
            (text[1..text.len() - 1].to_string(), true)
        }
        _ => (text.to_string(), false),
    }
}

/// A body line: its part, key, value and the markdown field it may be.
type BodyField<'a> = (LinePart, &'static str, &'a str, Option<MarkdownField>);

fn box_view<'m>(
    def: &'m BoxDef,
    font: &FontKey,
    m: &Measure<'_, '_>,
    styles: &mut HashMap<String, CheckedStyle>,
) -> BoxView<'m> {
    let style = styles
        .entry(def.styles.join(";"))
        .or_insert_with(|| check_style(&def.styles, false))
        .clone();
    let cells = m.ctx.units.cells;
    let (f, bits) = if cells {
        (font.clone(), 0)
    } else {
        text_style(&style, font)
    };
    let (kind, fields): (&str, Vec<BodyField<'_>>) = match &def.fields {
        Fields::Requirement {
            kind,
            requirement_id,
            text,
            risk,
            verify_method,
        } => (
            kind,
            vec![
                (
                    LinePart::Id,
                    "ID",
                    requirement_id,
                    Some(MarkdownField::RequirementId),
                ),
                (LinePart::Text, "Text", text, Some(MarkdownField::Text)),
                (LinePart::Risk, "Risk", risk, None),
                (LinePart::Verification, "Verification", verify_method, None),
            ],
        ),
        Fields::Element { ty, doc_ref } => (
            "Element",
            vec![
                (LinePart::Type, "Type", ty, Some(MarkdownField::Type)),
                (
                    LinePart::DocRef,
                    "Doc Ref",
                    doc_ref,
                    Some(MarkdownField::DocRef),
                ),
            ],
        ),
    };
    let (name, name_md) = written(def, &def.name, Some(MarkdownField::Name));
    let head = [
        (LinePart::Kind, m.label(&angled(kind), &f, bits, None)),
        (
            LinePart::Name,
            m.label(
                &name,
                &f,
                if cells { 0 } else { bits | BOLD },
                Some(name_md),
            ),
        ),
    ];
    let mut keys = Vec::new();
    let body: Vec<(LinePart, MeasuredLabel)> = fields
        .into_iter()
        .filter(|(_, _, v, _)| !v.is_empty())
        .map(|(part, key, v, field)| {
            let (text, md) = written(def, v, field);
            keys.push(key.len() as i64 + 2);
            (part, m.label(&format!("{key}: {text}"), &f, bits, Some(md)))
        })
        .collect();
    if cells {
        return cell_box_view(def, style, head, body, &keys, m.ctx);
    }
    let mut widest: f64 = 0.0;
    for (_, l) in head.iter().chain(body.iter()) {
        widest = widest.max(l.width);
    }
    let width = widest + m::PADDING;
    let top = (m::PADDING - head[0].1.height / 2.0).max(0.0);
    let has_body = !body.is_empty();
    let mut lines = Vec::with_capacity(2 + body.len());
    let mut y = top;
    for (part, label) in head {
        let h = label.height;
        lines.push(LineView {
            part,
            x: (width - label.width) / 2.0,
            y,
            label,
            start: false,
            cuts: [i64::MAX; 2],
        });
        y += h;
    }
    let name_bottom = y;
    if has_body {
        y += m::GAP;
    }
    for (part, label) in body {
        let h = label.height;
        lines.push(LineView {
            part,
            label,
            x: m::BODY_INSET,
            y,
            start: true,
            cuts: [i64::MAX; 2],
        });
        y += h;
    }
    BoxView {
        def,
        style,
        width,
        height: y - top + m::PADDING,
        lines,
        divider: has_body.then_some(name_bottom + m::GAP - top),
    }
}

/// `cellBoxView`: a text box, the keyword and the name centred over the body lines, each value
/// cut at 40 cells.
fn cell_box_view<'m>(
    def: &'m BoxDef,
    style: CheckedStyle,
    head: [(LinePart, MeasuredLabel); 2],
    body: Vec<(LinePart, MeasuredLabel)>,
    keys: &[i64],
    ctx: &RenderContext<'_>,
) -> BoxView<'m> {
    const BORDER: f64 = 1.0;
    let pad = ctx.units.builder.node_pad;
    let mut widest = head[0].1.width.max(head[1].1.width);
    for ((_, l), key) in body.iter().zip(keys) {
        for (i, w) in l.widths.iter().enumerate() {
            let most = if i == 0 { key + CELL_VALUE } else { CELL_VALUE };
            widest = widest.max(w.min(most as f64));
        }
    }
    let has_body = !body.is_empty();
    let mut lines = Vec::with_capacity(2 + body.len());
    let mut y = BORDER + pad.1;
    for (part, label) in head {
        let rows = label.lines.len() as f64;
        lines.push(LineView {
            part,
            x: BORDER + pad.0 + ((widest - label.width) / 2.0).floor(),
            y,
            label,
            start: false,
            cuts: [i64::MAX; 2],
        });
        y += rows;
    }
    y += pad.1;
    let divider = y;
    if has_body {
        y += BORDER + pad.1;
    }
    for ((part, label), key) in body.into_iter().zip(keys) {
        let rows = label.lines.len() as f64;
        lines.push(LineView {
            part,
            label,
            x: BORDER + pad.0,
            y,
            start: true,
            cuts: [key + CELL_VALUE, CELL_VALUE],
        });
        y += rows;
    }
    if has_body {
        y += pad.1;
    }
    BoxView {
        def,
        style,
        width: widest + 2.0 * (pad.0 + BORDER),
        height: y + BORDER,
        lines,
        divider: has_body.then_some(divider),
    }
}

/// `requirementMetrics(room)`.
fn requirement_metrics(room: EndMarker) -> LayoutMetrics {
    let e = PX_ENGINE;
    LayoutMetrics {
        r#loop: e.r#loop.max(room.length + e.loop_gap),
        port_pitch: e.port_pitch.max(room.width + e.min_pitch),
        ..e
    }
}

/// `prepareRequirement` and `layoutRequirement`.
pub(super) fn layout<'m>(
    model: &'m RequirementModel,
    ctx: &RenderContext<'_>,
) -> RequirementLayout<'m> {
    let font = FontKey {
        family: ctx.theme.value("fontFamily"),
        size: ctx.theme.number("fontSize"),
        weight: 400.0,
    };
    let meas = Measure { ctx };
    let mut styles = HashMap::new();
    let boxes: Vec<BoxView<'m>> = model
        .requirements
        .iter()
        .chain(model.elements.iter())
        .map(|b| box_view(b, &font, &meas, &mut styles))
        .collect();
    let mut relations = Vec::new();
    for (n, r) in model.relations.iter().enumerate() {
        let (Some(source), Some(target)) = (&r.from, &r.to) else {
            continue;
        };
        relations.push(RelationView {
            data_id: format!("{}-{}-{n}", r.src, r.dst),
            relation: r,
            source: source.clone(),
            target: target.clone(),
            label: meas.label(&angled(r.kind), &font, 0, None),
            contains: r.kind == "contains",
        });
    }
    let curve = resolve_curve(
        &[ctx.config.str("requirement.curve")],
        ctx.config.str("curve"),
        EdgeCurve::Rounded,
    );
    let markers = marker_geometry(ctx);
    let room = marker_room(markers);
    let units = ctx.units;
    let b = &units.builder;
    let marker_of = (!units.cells).then_some(room);
    let mut graph = LayoutGraph {
        direction: model.direction,
        nodes: boxes
            .iter()
            .map(|v| LayoutNode {
                id: v.def.ast.clone(),
                width: v.width,
                height: v.height,
                shape: Some("requirementBox".into()),
                ..Default::default()
            })
            .collect(),
        edges: relations
            .iter()
            .map(|e| {
                let mut edge = labelled_edge(
                    b,
                    &e.relation.ast,
                    &e.source,
                    &e.target,
                    Some(Size {
                        width: e.label.width,
                        height: e.label.height,
                    }),
                    1.0,
                );
                if e.contains {
                    edge.start_marker = marker_of;
                    edge.heads = Some(Heads {
                        source: true,
                        target: false,
                    });
                } else {
                    edge.end_marker = marker_of;
                }
                edge
            })
            .collect(),
        spacing: LayoutSpacing {
            node: m::SPACING,
            rank: m::SPACING,
            edge: b.spacing.2,
        },
        diagram_padding: Some(m::VIEW_BOX_PADDING),
        routing: Some(curve_routing(curve)),
        head_room: Some(room.length),
        metrics: Some(requirement_metrics(room)),
        ..Default::default()
    };
    if units.cells {
        let e = &units.engine;
        graph.spacing = LayoutSpacing {
            node: b.spacing.0,
            rank: b.spacing.1.max(CELL_RANK),
            edge: b.spacing.2,
        };
        graph.diagram_padding = Some(b.diagram_padding);
        graph.routing = Some(EdgeRouting::Stepped);
        graph.head_room = Some(b.head_room);
        graph.metrics = Some(LayoutMetrics {
            r#loop: e.r#loop.max(CELL_CONTAINS_WIDTH + e.loop_gap),
            port_pitch: if sideways(model.direction) {
                e.port_pitch
            } else {
                e.port_pitch.max(CELL_CONTAINS_WIDTH + e.min_pitch)
            },
            ..*e
        });
        graph.grid = units.grid;
    }
    with_config_pins(&mut graph, ctx.config, |id| {
        vec![format!("requirement:{id}"), format!("element:{id}")]
    });
    with_placement_keys(&mut graph, ctx.config, |id| {
        Some(id.find(':').map_or(id, |i| &id[i + 1..]).to_string())
    });
    let laid =
        crate::v13::layout::plugin_layout(ctx, &graph).unwrap_or_else(|| layout_graph(&graph));
    let title = model
        .title
        .as_deref()
        .map(js_trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            let tags = ctx.inline.tags_only();
            layout_label(
                t,
                &font,
                f64::INFINITY,
                &ctx.measurer,
                LabelOptions {
                    inline: Some(&tags),
                    ..Default::default()
                },
            )
        });
    RequirementLayout {
        model: laid,
        boxes,
        relations,
        curve,
        markers,
        title,
        graph,
    }
}
