//! Draws a laid-out block diagram.
//!
//! Ports `src/render/{render,paint,edges,metrics}.ts` and `src/styles.ts` of
//! `@mermaid-js/diagram-block`, with the `paletteSlots` and `styleCache` helpers of
//! `shared/src/svg/document.ts`.

use std::collections::HashMap;

use super::layout::{self, BlockEdgeLayout, BlockNodeLayout, PlacedLabel};
use super::shapes::{draw_shape, Drawn, Point};
use super::{Block, BlockModel};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::{check_style, join_style, CheckedStyle};
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::svg::writer::{set_attr, Attrs};
use crate::v13::core::svg::{translate, Attr, PathBuilder, SvgWriter};
use crate::v13::shared::svg::arrowheads::{
    arrowheads, marker, marker_trim, Arrowheads, LineEnd, MarkerPaint,
};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};
use crate::v13::shared::svg::graph::{edge_label, EdgeLabelPaint};

/// `BLOCK_RENDER`.
const THICK_EDGE: f64 = 3.5;
const DOTTED_EDGE: &str = "2";
const COMPOSITE_FILL_OPACITY: f64 = 0.5;
const COMPOSITE_STROKE_OPACITY: f64 = 0.2;

const DEFAULT_NODE_CLASS: &str = "node default flowchart-label";
const DEFAULT_EDGE_CLASS: &str = "edge-thickness-normal edge-pattern-solid flowchart-link";

/// A palette slot (`PaletteTint`).
struct Tint {
    id: String,
    stroke: String,
    fill: Option<String>,
}

struct NodePaint {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
    shadow: Option<String>,
    ring_gap: f64,
}

struct EdgePaint {
    line: String,
    width: String,
    head: String,
    heads: Arrowheads,
    label_fill: Option<String>,
    label_text: Option<String>,
}

struct CompositePaint {
    fill: String,
    stroke: String,
    stroke_opacity: Option<f64>,
}

struct Paints {
    font: String,
    font_size: String,
    node: NodePaint,
    edge: Option<EdgePaint>,
    border: Vec<String>,
    bkg: Vec<String>,
    composite: Option<CompositePaint>,
}

impl Paints {
    /// `paletteSlots(theme, 'slot')`.
    fn slot_of(&self, order: Option<usize>) -> Option<Tint> {
        let order = order?;
        if self.border.is_empty() {
            return None;
        }
        let slot = order % self.border.len();
        Some(Tint {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill: (!self.bkg.is_empty()).then(|| self.bkg[slot % self.bkg.len()].clone()),
        })
    }
}

/// `paints`: every theme variable the render uses, read before the root.
fn paints(ctx: &RenderContext<'_>, l: &layout::BlockLayout) -> Paints {
    let theme = &ctx.theme;
    let has_composite = l.blocks.iter().any(|b| b.shape == Some(Drawn::Composite));
    let has_double = l
        .blocks
        .iter()
        .any(|b| b.shape == Some(Drawn::Leaf(super::shapes::Leaf::DblCirc)));
    let has_edge_label = l.edges.iter().any(|e| e.label.is_some());
    let font = theme.font("fontFamily");
    let font_size = theme.length("fontSize");
    let node = NodePaint {
        fill: theme.color("mainBkg"),
        stroke: theme.outline("nodeBorder"),
        stroke_width: theme.length("strokeWidth"),
        text: theme.color("nodeTextColor"),
        shadow: (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow")),
        ring_gap: if has_double {
            theme.number("doubleCircleGap")
        } else {
            0.0
        },
    };
    let edge = (!l.edges.is_empty()).then(|| EdgePaint {
        line: theme.color("lineColor"),
        width: node.stroke_width.clone(),
        head: theme.color("arrowheadColor"),
        heads: arrowheads(theme),
        label_fill: has_edge_label.then(|| theme.color("blockEdgeLabelBackground")),
        label_text: has_edge_label.then(|| theme.color("blockEdgeLabelColor")),
    });
    let (border, bkg) = if has_composite {
        (
            theme.palette("borderColorArray"),
            theme.palette("bkgColorArray"),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let composite =
        (has_composite && border.is_empty() && theme.value("blockCompositeClusterPaint") == "true")
            .then(|| CompositePaint {
                fill: theme.color("clusterBkg"),
                stroke: theme.outline("clusterBorder"),
                stroke_opacity: if theme.gradient().is_some() {
                    None
                } else {
                    Some(COMPOSITE_STROKE_OPACITY)
                },
            });
    Paints {
        font,
        font_size,
        node,
        edge,
        border,
        bkg,
        composite,
    }
}

/// `blockStyles` over `styleCache`: a block's checked `classDef` and `style` declarations.
struct Styles<'m> {
    defs: HashMap<&'m str, &'m [String]>,
    list: Vec<CheckedStyle>,
    index: HashMap<String, usize>,
}

impl<'m> Styles<'m> {
    fn new(model: &'m BlockModel) -> Self {
        Styles {
            defs: model
                .class_defs
                .iter()
                .map(|c| (c.id.as_str(), c.styles.as_slice()))
                .collect(),
            list: Vec::new(),
            index: HashMap::new(),
        }
    }

    fn of(&mut self, b: &Block) -> Option<usize> {
        if b.styles.is_empty() && (self.defs.is_empty() || b.classes.is_empty()) {
            return None;
        }
        let mut decls: Vec<String> = Vec::new();
        if !self.defs.is_empty() {
            for name in &b.classes {
                if let Some(def) = self.defs.get(name.as_str()) {
                    for s in join_style(def) {
                        decls.push(js_trim(&s).to_string());
                    }
                }
            }
        }
        for s in join_style(&b.styles) {
            decls.push(js_trim(&s).to_string());
        }
        if decls.is_empty() {
            return None;
        }
        let key = decls.join(";");
        if let Some(&i) = self.index.get(&key) {
            return Some(i);
        }
        let i = self.list.len();
        self.list.push(check_style(&decls, true));
        self.index.insert(key, i);
        Some(i)
    }
}

/// `nodeClass`.
fn node_class(b: &Block) -> String {
    if b.classes.is_empty() {
        return DEFAULT_NODE_CLASS.to_string();
    }
    let mut out = String::from("node");
    let mut any = false;
    for entry in &b.classes {
        for name in entry.split(|c: char| c.is_whitespace()) {
            let c: String = name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if !c.is_empty() {
                out.push(' ');
                out.push_str(&c);
                any = true;
            }
        }
    }
    if !any {
        out.push_str(" default");
    }
    out.push_str(" flowchart-label");
    out
}

/// Writes the whole `<svg>` document.
pub(crate) fn render(model: &BlockModel, ctx: &RenderContext<'_>) -> String {
    let l = layout::layout(model, ctx);
    let paint = paints(ctx, &l);
    let mut styles = Styles::new(model);
    let mut w = ctx.writer("block");
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "block",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: ctx.config.flag("block.useMaxWidth") != Some(false),
            title: "",
            desc: "",
            attrs: &[
                ("font-family", paint.font.as_str().into()),
                ("font-size", paint.font_size.as_str().into()),
            ],
        },
    );
    w.open("g", &[("class", "block".into())]);
    for n in &l.blocks {
        draw_node(&mut w, ctx, &paint, &mut styles, model, n);
    }
    if let Some(edge) = &paint.edge {
        for e in &l.edges {
            draw_edge(&mut w, edge, model, e);
        }
        for e in &l.edges {
            if let Some(label) = &e.label {
                draw_edge_label(&mut w, edge, model, e, label);
            }
        }
    }
    w.close();
    w.close();
    w.finish()
}

/// `outlinePaint`.
fn outline_paint<'a>(
    paint: &'a Paints,
    style: Option<&'a CheckedStyle>,
    slot: Option<&'a Tint>,
    composite: bool,
) -> Attrs<'a> {
    let node = &paint.node;
    let shadow = node.shadow.as_deref().map_or(Attr::None, Attr::Str);
    let composite_paint = if composite {
        paint.composite.as_ref()
    } else {
        None
    };
    if style.is_none() && slot.is_none() {
        if let Some(c) = composite_paint {
            return vec![
                ("fill", Attr::Str(&c.fill)),
                ("fill-opacity", Attr::Num(COMPOSITE_FILL_OPACITY)),
                ("stroke", Attr::Str(&c.stroke)),
                (
                    "stroke-opacity",
                    c.stroke_opacity.map_or(Attr::None, Attr::Num),
                ),
                ("stroke-width", Attr::Str(&node.stroke_width)),
                ("filter", shadow),
            ];
        }
        return vec![
            ("fill", Attr::Str(&node.fill)),
            ("stroke", Attr::Str(&node.stroke)),
            ("stroke-width", Attr::Str(&node.stroke_width)),
            ("filter", shadow),
        ];
    }
    let mut attrs: Attrs<'a> = if let Some(slot) = slot {
        vec![
            (
                "fill",
                Attr::Str(slot.fill.as_deref().unwrap_or(&node.fill)),
            ),
            ("stroke", Attr::Str(&slot.stroke)),
        ]
    } else if let Some(c) = composite_paint {
        let has = |n: &str| style.is_some_and(|s| s.shape_get(n).is_some());
        vec![
            ("fill", Attr::Str(&c.fill)),
            (
                "fill-opacity",
                if has("fill") {
                    Attr::None
                } else {
                    Attr::Num(COMPOSITE_FILL_OPACITY)
                },
            ),
            ("stroke", Attr::Str(&c.stroke)),
            (
                "stroke-opacity",
                if has("stroke") {
                    Attr::None
                } else {
                    c.stroke_opacity.map_or(Attr::None, Attr::Num)
                },
            ),
        ]
    } else {
        vec![
            ("fill", Attr::Str(&node.fill)),
            ("stroke", Attr::Str(&node.stroke)),
        ]
    };
    attrs.push(("stroke-width", Attr::Str(&node.stroke_width)));
    attrs.push(("filter", shadow));
    if let Some(s) = style {
        for (n, v) in &s.shape {
            set_attr(&mut attrs, n, Attr::Str(v));
        }
    }
    attrs
}

/// One block: its `g.node`, its shape, then its label.
fn draw_node(
    w: &mut SvgWriter,
    ctx: &RenderContext<'_>,
    paint: &Paints,
    styles: &mut Styles<'_>,
    model: &BlockModel,
    n: &BlockNodeLayout,
) {
    let (Some(shape), Some(outline)) = (n.shape, &n.outline) else {
        return;
    };
    let block = &model.blocks[n.block];
    let style = styles.of(block).map(|i| &styles.list[i]);
    let composite = shape == Drawn::Composite;
    let slot = if composite {
        paint.slot_of(n.color_index)
    } else {
        None
    };
    w.open(
        "g",
        &[
            ("class", Attr::Owned(node_class(block))),
            ("data-id", Attr::Str(&n.id)),
            ("data-ast", Attr::Str(&block.ast)),
            (
                "data-color-id",
                slot.as_ref().map_or(Attr::None, |s| Attr::Str(&s.id)),
            ),
            ("transform", Attr::Owned(translate(n.centre.x, n.centre.y))),
        ],
    );
    let attrs = outline_paint(paint, style, slot.as_ref(), composite);
    draw_shape(w, shape, outline, &attrs, paint.node.ring_gap);
    if let Some(label) = &n.label {
        let fill = style.and_then(|s| s.shape_get("fill"));
        let label_attrs: Attrs<'_> = match style {
            Some(s) if !(fill.is_none() && s.text.is_empty()) => {
                let f = fill
                    .filter(|f| !f.is_empty())
                    .and_then(|f| ctx.theme.ink(f))
                    .unwrap_or(&paint.node.text);
                let mut a = vec![("fill", Attr::Str(f))];
                for (k, v) in &s.text {
                    set_attr(&mut a, k, Attr::Str(v));
                }
                a
            }
            _ => vec![("fill", Attr::Str(&paint.node.text))],
        };
        w.open(
            "g",
            &[("class", Attr::Str("label")), ("data-id", Attr::Str(&n.id))],
        );
        w.label(
            &label.text,
            label.rect.x + label.rect.width / 2.0 - n.centre.x,
            label.rect.y + label.rect.height / 2.0 - n.centre.y,
            &label_attrs,
        );
        w.close();
    }
    w.close();
}

fn unit(a: Point, b: Point) -> Point {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = dx.hypot(dy);
    if len > 0.0 {
        Point {
            x: dx / len,
            y: dy / len,
        }
    } else {
        Point { x: 0.0, y: 1.0 }
    }
}

fn has_marker(kind: &str) -> bool {
    matches!(kind, "arrow_point" | "arrow_circle" | "arrow_cross")
}

/// `drawEdge`: the path, then its arrowheads.
fn draw_edge(w: &mut SvgWriter, edge: &EdgePaint, model: &BlockModel, e: &BlockEdgeLayout) {
    let me = &model.edges[e.edge];
    let heads = &edge.heads;
    let need_start = has_marker(me.arrow_start);
    let need_end = has_marker(me.arrow_end);
    let trim_start = if need_start {
        marker_trim(me.arrow_start, heads)
    } else {
        0.0
    };
    let trim_end = if need_end {
        marker_trim(me.arrow_end, heads)
    } else {
        0.0
    };
    let p = &e.points;
    let s = p[0];
    let t = p[p.len() - 1];
    let (d, start, end) = if e.is_loop && p.len() == 4 {
        let (p1, p2) = (p[1], p[2]);
        let u1 = unit(s, p1);
        let u2 = unit(p2, t);
        let d = PathBuilder::new()
            .move_to(s.x + u1.x * trim_start, s.y + u1.y * trim_start)
            .curve_to(
                p1.x + u1.x * trim_start,
                p1.y + u1.y * trim_start,
                p2.x + u2.x * -trim_end,
                p2.y + u2.y * -trim_end,
                t.x + u2.x * -trim_end,
                t.y + u2.y * -trim_end,
            )
            .done();
        (
            d,
            LineEnd {
                x: s.x,
                y: s.y,
                dx: -u1.x,
                dy: -u1.y,
            },
            LineEnd {
                x: t.x,
                y: t.y,
                dx: u2.x,
                dy: u2.y,
            },
        )
    } else {
        let dx = t.x - s.x;
        let dy = t.y - s.y;
        let len = dx.hypot(dy);
        let ux = if len > 0.0 { dx / len } else { 0.0 };
        let uy = if len > 0.0 { dy / len } else { 1.0 };
        let total = trim_start + trim_end;
        let k = if total > len { len / total } else { 1.0 };
        let d = PathBuilder::new()
            .move_to(s.x + ux * (trim_start * k), s.y + uy * (trim_start * k))
            .line_to(t.x + ux * (-trim_end * k), t.y + uy * (-trim_end * k))
            .done();
        (
            d,
            LineEnd {
                x: s.x,
                y: s.y,
                dx: -ux,
                dy: -uy,
            },
            LineEnd {
                x: t.x,
                y: t.y,
                dx: ux,
                dy: uy,
            },
        )
    };
    let class = if !me.thick && !me.dotted {
        Attr::Str(DEFAULT_EDGE_CLASS)
    } else {
        Attr::Owned(format!(
            "edge-thickness-{} edge-pattern-{} flowchart-link",
            if me.thick { "thick" } else { "normal" },
            if me.dotted { "dotted" } else { "solid" }
        ))
    };
    w.plain_edge(&[
        ("class", class),
        ("data-id", Attr::Str(&me.id)),
        ("data-ast", Attr::Str(&me.ast)),
        ("d", Attr::Owned(d)),
        ("fill", Attr::Str("none")),
        ("stroke", Attr::Str(&edge.line)),
        (
            "stroke-width",
            if me.thick {
                Attr::Num(THICK_EDGE)
            } else {
                Attr::Str(&edge.width)
            },
        ),
        (
            "stroke-dasharray",
            if me.dotted {
                Attr::Str(DOTTED_EDGE)
            } else {
                Attr::None
            },
        ),
        (
            "stroke-linecap",
            Attr::Str(if me.dotted { "butt" } else { "round" }),
        ),
    ]);
    let head = MarkerPaint::fill(Attr::Str(&edge.head));
    if need_start {
        marker(w, me.arrow_start, start, &head, heads, false);
    }
    if need_end {
        marker(w, me.arrow_end, end, &head, heads, false);
    }
}

/// `drawEdgeLabel`.
fn draw_edge_label(
    w: &mut SvgWriter,
    edge: &EdgePaint,
    model: &BlockModel,
    e: &BlockEdgeLayout,
    label: &PlacedLabel,
) {
    let me = &model.edges[e.edge];
    let text = [(
        "fill",
        edge.label_text.as_deref().map_or(Attr::None, Attr::Str),
    )];
    edge_label(
        w,
        &label.text,
        label.rect.x + label.rect.width / 2.0,
        label.rect.y + label.rect.height / 2.0,
        &me.id,
        &EdgeLabelPaint {
            fill: edge.label_fill.as_deref().map_or(Attr::None, Attr::Str),
            stroke: Attr::Str(&edge.line),
            text: &text,
            patch_x: PX_BUILDER.label_patch.0,
            patch_y: PX_BUILDER.label_patch.1,
        },
    );
}
