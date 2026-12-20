//! Draws a laid-out class diagram: `src/render/render.ts`, `src/render/markers.ts` and
//! `src/styles.ts`.

use std::collections::{HashMap, HashSet};

use super::layout::{
    layout_class, BoxView, ClassLayout, ClassRow, EdgeKind, EdgeView, MARKER_ACROSS,
};
use super::{ClassModel, ClassNode, RelationType};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::layout::types::EdgeCurve;
use crate::v13::core::layout::types::{LayoutModelNode, Size};
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::{check_style, join_style, CheckedStyle};
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::svg::path::{translate, PathBuilder};
use crate::v13::core::svg::url::{check_link_target, check_url, SecurityLevel};
use crate::v13::core::svg::writer::{set_attr, OutlineRole, OutlineTag};
use crate::v13::core::svg::{Attr, Attrs, SvgWriter};
use crate::v13::diagrams::graph_common::{
    click_cursor, cls, place_title, section_num, titled_view_box, PaletteSlots, PlacedTitle,
};
use crate::v13::shared::layout::graph::grown_box;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};
use crate::v13::shared::svg::graph::{edge_label, EdgeLabelPaint};
use crate::v13::shared::svg::route::route_path;

/// Tip to far end of the diamonds, of the dependency arrow, its notch.
const DIAMOND: f64 = 17.0;
const ARROW: f64 = 9.0;
const NOTCH: f64 = 4.0;
/// The lollipop's diameter and gap.
const LOLLIPOP: f64 = 12.0;
const LOLLIPOP_GAP: f64 = 1.5;
const DIAMOND_GAP: f64 = 0.25;

/// `Markers`: one render's marker geometry and paint.
struct Markers {
    line: String,
    hollow: String,
    hollow_width: f64,
    filled_width: f64,
    extension_length: f64,
    composition_gap: f64,
    extension_gap: f64,
    dependency_gap: f64,
}

impl Markers {
    fn new(ctx: &RenderContext<'_>, line: &str, hollow: &str) -> Self {
        let n = |name: &str| js_max(0.0, ctx.theme.number(name));
        let min = crate::v13::core::svg::escape::js_min;
        Markers {
            line: line.to_string(),
            hollow: hollow.to_string(),
            hollow_width: min(4.0, n("classMarkerStrokeWidth")),
            filled_width: min(4.0, n("classFilledMarkerStrokeWidth")),
            extension_length: min(24.0, n("extensionMarkerLength")),
            composition_gap: n("compositionMarkerGap"),
            extension_gap: n("extensionMarkerGap"),
            dependency_gap: n("dependencyMarkerGap"),
        }
    }

    fn length(&self, t: RelationType) -> f64 {
        match t {
            RelationType::None => 0.0,
            RelationType::Aggregation | RelationType::Composition => DIAMOND,
            RelationType::Extension => self.extension_length,
            RelationType::Dependency => ARROW,
            RelationType::Lollipop => LOLLIPOP,
        }
    }

    fn gap(&self, t: RelationType) -> f64 {
        match t {
            RelationType::None => 0.0,
            RelationType::Aggregation => DIAMOND_GAP,
            RelationType::Composition => self.composition_gap,
            RelationType::Extension => self.extension_gap,
            RelationType::Dependency => self.dependency_gap,
            RelationType::Lollipop => LOLLIPOP_GAP,
        }
    }

    /// `markerTrim`.
    fn trim(&self, t: RelationType) -> f64 {
        if t == RelationType::None {
            return 0.0;
        }
        self.gap(t)
            + if t == RelationType::Dependency {
                NOTCH
            } else {
                self.length(t)
            }
    }

    /// `marker`: the marker for a line that meets the outline at (x, y) along (dx, dy).
    fn draw(&self, w: &mut SvgWriter, t: RelationType, x: f64, y: f64, dx: f64, dy: f64) {
        if t == RelationType::None {
            return;
        }
        let filled = matches!(t, RelationType::Composition | RelationType::Dependency);
        let sw = if filled {
            self.filled_width
        } else {
            self.hollow_width
        };
        let half = MARKER_ACROSS / 2.0 - sw / 2.0;
        let ax = -dy * half;
        let ay = dx * half;
        let gap = self.gap(t);
        let back = |n: f64| (x - dx * (gap + n), y - dy * (gap + n));
        if t == RelationType::Lollipop {
            let (cx, cy) = back(LOLLIPOP / 2.0);
            w.leaf(
                "circle",
                &[
                    ("class", "marker lollipop".into()),
                    ("cx", cx.into()),
                    ("cy", cy.into()),
                    ("r", half.into()),
                    ("fill", Attr::Str(&self.hollow)),
                    ("stroke", Attr::Str(&self.line)),
                    ("stroke-width", sw.into()),
                ],
            );
            return;
        }
        let len = self.length(t);
        let (tx, ty) = back(sw / 2.0);
        let mut b = PathBuilder::new();
        b.move_to(tx, ty);
        if t == RelationType::Dependency {
            let (bx, by) = back(ARROW);
            let (nx, ny) = back(NOTCH);
            b.line_to(bx + ax, by + ay)
                .line_to(nx, ny)
                .line_to(bx - ax, by - ay);
        } else if t == RelationType::Extension {
            let (bx, by) = back(len);
            b.line_to(bx + ax, by + ay).line_to(bx - ax, by - ay);
        } else {
            let (mx, my) = back((len + sw / 2.0) / 2.0);
            let (fx, fy) = back(len);
            b.line_to(mx + ax, my + ay)
                .line_to(fx, fy)
                .line_to(mx - ax, my - ay);
        }
        let d = b.close().done();
        let class = format!("marker {}", t.name());
        w.leaf(
            "path",
            &[
                ("class", Attr::Owned(class)),
                ("d", Attr::Owned(d)),
                (
                    "fill",
                    if filled {
                        Attr::Str(&self.line)
                    } else {
                        "none".into()
                    },
                ),
                (
                    "stroke",
                    if sw > 0.0 {
                        Attr::Str(&self.line)
                    } else {
                        "none".into()
                    },
                ),
                (
                    "stroke-width",
                    if sw > 0.0 { sw.into() } else { Attr::None },
                ),
                ("stroke-linejoin", "miter".into()),
            ],
        );
    }
}

/// `Paints`.
struct Paints {
    font: String,
    font_size: String,
    box_fill: String,
    box_stroke: String,
    box_text: String,
    lift: f64,
    stroke_width: String,
    shadow: Option<String>,
    line: String,
    markers: Markers,
    note: Option<(String, String, String)>,
    cluster: Option<(String, String, String, String)>,
    text: Option<String>,
    edge_label: Option<(String, String)>,
    terminal_size: Option<String>,
    slots: PaletteSlots,
}

fn paints(ctx: &RenderContext<'_>, p: &ClassLayout) -> Paints {
    let theme = &ctx.theme;
    let stroke_width = theme.length("strokeWidth");
    let line = theme.color("lineColor");
    let box_fill = theme.color("mainBkg");
    let box_stroke = theme.outline("nodeBorder");
    let box_text = theme.color("classText");
    let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    let note = (!p.notes.is_empty()).then(|| {
        (
            theme.color("noteBkgColor"),
            theme.color("noteBorderColor"),
            theme.color("noteTextColor"),
        )
    });
    let cluster = (!p.groups.is_empty()).then(|| {
        (
            theme.color("clusterBkg"),
            theme.outline("clusterBorder"),
            theme.length("clusterStrokeWidth"),
            theme.color("titleColor"),
        )
    });
    let labelled = p.edges.iter().any(|e| e.label.is_some());
    let ends = p
        .edges
        .iter()
        .any(|e| e.start_label.is_some() || e.end_label.is_some());
    let text = (labelled || !p.interfaces.is_empty() || ends).then(|| box_text.clone());
    let terminal_size = ends.then(|| theme.length("classTerminalFontSize"));
    let edge_label = labelled.then(|| {
        (
            theme.color("classEdgeLabelBackground"),
            theme.color("classEdgeLabelColor"),
        )
    });
    let font = theme.font("fontFamily");
    let font_size = theme.length("fontSize");
    let lift = if theme.gradient().is_some() {
        0.01
    } else {
        0.0
    };
    let markers = Markers::new(ctx, &line, &box_fill);
    Paints {
        font,
        font_size,
        box_fill,
        box_stroke,
        box_text,
        lift,
        stroke_width,
        shadow,
        line,
        markers,
        note,
        cluster,
        text,
        edge_label,
        terminal_size,
        slots: PaletteSlots::new(theme, false),
    }
}

/// `styleCache` of `styles.ts`.
struct Styles {
    defs: HashMap<String, Vec<String>>,
    seen: HashMap<String, CheckedStyle>,
}

impl Styles {
    fn new(model: &ClassModel) -> Self {
        let mut defs = HashMap::new();
        for sc in &model.style_classes {
            let pieces: Vec<&str> = sc.styles.iter().flat_map(|s| s.split(',')).collect();
            defs.insert(sc.id.clone(), join_style(&pieces));
        }
        Styles {
            defs,
            seen: HashMap::new(),
        }
    }

    fn of(&mut self, node: &ClassNode) -> CheckedStyle {
        let own = join_style(&node.styles);
        let inline: HashSet<&str> = own
            .iter()
            .map(|d| crate::v13::core::svg::style::js_trim(d))
            .collect();
        let mut decls: Vec<String> = Vec::new();
        let mut taken: HashSet<String> = HashSet::new();
        for c in &node.classes {
            for d in self.defs.get(c).map(Vec::as_slice).unwrap_or(&[]) {
                let k = crate::v13::core::svg::style::js_trim(d);
                if inline.contains(k) || taken.contains(k) {
                    continue;
                }
                taken.insert(k.to_string());
                decls.push(d.clone());
            }
        }
        decls.extend(own.iter().cloned());
        let key = decls.join(";");
        self.seen
            .entry(key)
            .or_insert_with(|| check_style(&decls, true))
            .clone()
    }
}

/// `boxBounds` of a `titledViewBox` result: left, top, right, bottom.
fn box_bounds(width: f64, height: f64, titled: Option<[f64; 4]>) -> [f64; 4] {
    match titled {
        Some([x, y, w, h]) => [x, y, x + w, y + h],
        None => [0.0, 0.0, width.ceil().max(1.0), height.ceil().max(1.0)],
    }
}

/// `classViewBox`.
fn class_view_box(p: &ClassLayout, title: Option<&PlacedTitle>) -> [f64; 4] {
    let (w, h) = (p.model.width, p.model.height);
    let titled = titled_view_box(w, h, title, 8.0);
    let base = || titled.unwrap_or_else(|| bounds_view_box(0.0, 0.0, w, h));
    let bx = box_bounds(w, h, titled);
    let mut full = bx;
    for e in &p.edges {
        let Some(at) = p.model.edges.get(&e.layout_id) else {
            continue;
        };
        for (label, pos) in [
            (&e.start_label, at.start_label),
            (&e.end_label, at.end_label),
        ] {
            if let (Some(l), Some(pos)) = (label, pos) {
                full[0] = crate::v13::core::svg::escape::js_min(full[0], pos.x - l.width / 2.0);
                full[1] = crate::v13::core::svg::escape::js_min(full[1], pos.y - l.height / 2.0);
                full[2] = js_max(full[2], pos.x + l.width / 2.0);
                full[3] = js_max(full[3], pos.y + l.height / 2.0);
            }
        }
    }
    if full == bx {
        return base();
    }
    let pad = p.diagram_padding;
    let left = if full[0] < bx[0] {
        (full[0] - pad).floor()
    } else {
        bx[0]
    };
    let top = if full[1] < bx[1] {
        (full[1] - pad).floor()
    } else {
        bx[1]
    };
    let right = if full[2] > bx[2] {
        (full[2] + pad).ceil()
    } else {
        bx[2]
    };
    let bottom = if full[3] > bx[3] {
        (full[3] + pad).ceil()
    } else {
        bx[3]
    };
    [left, top, right - left, bottom - top]
}

fn placed(b: &LayoutModelNode) -> (f64, f64) {
    (b.x - b.width / 2.0, b.y - b.height / 2.0)
}

/// Renders a class diagram (`layoutClass`, then `renderClass`).
pub(crate) fn render(model: &ClassModel, ctx: &RenderContext<'_>) -> String {
    let p = layout_class(model, ctx);
    let mut w = ctx.writer("class");
    let paint = paints(ctx, &p);
    let top_margin = section_num(ctx, "class", "titleTopMargin").unwrap_or(25.0);
    let title = place_title(
        model.title.as_deref(),
        p.model.width,
        top_margin,
        ctx,
        ctx.theme.number("fontSize"),
    );
    let ink = title.as_ref().map(|_| ctx.theme.color("textColor"));
    let view_box = class_view_box(&p, title.as_ref());
    let max_width = !matches!(ctx.config.at("class.useMaxWidth"), Some(Value::Bool(false)));
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "class",
            role_description: Some("classDiagram"),
            view_box,
            max_width,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", Attr::Str(&paint.font)),
                ("font-size", Attr::Str(&paint.font_size)),
            ],
        },
    );
    if paint.cluster.is_some() {
        draw_namespaces(&mut w, &p, &paint);
    }
    let ids: Vec<String> = p.edges.iter().map(|e| edge_id(model, e)).collect();
    draw_edges(&mut w, &p, &paint, model, &ids);
    w.open("g", &[("class", "edgeLabels".into())]);
    for (e, id) in p.edges.iter().zip(&ids) {
        draw_edge_labels(&mut w, &p, &paint, e, id);
    }
    w.close();
    w.open(
        "g",
        &[
            ("class", "nodes".into()),
            ("fill", Attr::Str(&paint.box_text)),
        ],
    );
    let mut styles = Styles::new(model);
    for (order, view) in p.boxes.iter().enumerate() {
        let node = &model.classes[view.node];
        let style = styles.of(node);
        draw_class(&mut w, ctx, &p, &paint, view, node, order, &style);
    }
    for view in &p.notes {
        let Some(b) = p.model.nodes.get(&view.layout_id) else {
            continue;
        };
        let note = &model.notes[view.note];
        let (fill, stroke, text) = paint.note.as_ref().expect("note paints");
        let frame = grown_box(
            Size {
                width: view.width,
                height: view.height,
            },
            Some(Size {
                width: b.width,
                height: b.height,
            }),
        );
        let (x, y) = placed(b);
        w.open(
            "g",
            &[
                ("class", "node note".into()),
                ("data-id", Attr::Str(&note.id)),
                ("data-ast", Attr::Str(&note.ast)),
                ("transform", translate(x + frame.dx, y + frame.dy).into()),
            ],
        );
        w.outline(
            OutlineRole::Node,
            OutlineTag::Rect,
            &[
                ("class", "outer-path".into()),
                ("x", (-frame.dx).into()),
                ("y", (-frame.dy).into()),
                ("width", frame.width.into()),
                ("height", frame.height.into()),
                ("fill", Attr::Str(fill)),
                ("stroke", Attr::Str(stroke)),
                ("stroke-width", Attr::Str(&paint.stroke_width)),
                ("filter", paint.shadow.as_deref().into()),
            ],
        );
        let left = if view.label.lines.len() > 1 {
            true
        } else {
            view.label.left
        };
        w.label_with(
            &view.label,
            left,
            view.width / 2.0,
            view.height / 2.0,
            &[("fill", Attr::Str(text))],
        );
        w.close();
    }
    for view in &p.interfaces {
        let Some(b) = p.model.nodes.get(&view.layout_id) else {
            continue;
        };
        let iface = &model.interfaces[view.iface];
        w.open(
            "g",
            &[
                ("class", "node interface".into()),
                ("data-id", Attr::Str(&iface.id)),
                ("data-ast", Attr::Str(&iface.ast)),
                ("transform", translate(b.x, b.y).into()),
            ],
        );
        w.label(
            &view.label,
            0.0,
            0.0,
            &[("fill", paint.text.as_deref().into())],
        );
        w.close();
    }
    w.close();
    if let (Some(t), Some(ink)) = (&title, &ink) {
        w.label(
            &t.label,
            t.x,
            t.y,
            &[
                ("class", "classDiagramTitleText".into()),
                ("fill", Attr::Str(ink)),
            ],
        );
    }
    w.close();
    w.finish()
}

fn draw_namespaces(w: &mut SvgWriter, p: &ClassLayout, paint: &Paints) {
    let (fill, stroke, width, text) = paint.cluster.as_ref().expect("cluster paints");
    w.open("g", &[("class", "clusters".into())]);
    for g in &p.groups {
        let Some(b) = p.model.groups.get(&g.layout_id) else {
            continue;
        };
        w.open(
            "g",
            &[
                ("class", "cluster namespace".into()),
                ("data-id", Attr::Str(&g.id)),
                ("data-ast", g.ast.as_deref().into()),
            ],
        );
        w.outline(
            OutlineRole::Group,
            OutlineTag::Rect,
            &[
                ("x", (b.x - b.width / 2.0).into()),
                ("y", (b.y - b.height / 2.0).into()),
                ("width", b.width.into()),
                ("height", b.height.into()),
                ("fill", Attr::Str(fill)),
                ("stroke", Attr::Str(stroke)),
                ("stroke-width", Attr::Str(width)),
                ("filter", paint.shadow.as_deref().into()),
            ],
        );
        w.label(
            &g.label,
            b.title.x,
            b.title.y,
            &[("class", "cluster-label".into()), ("fill", Attr::Str(text))],
        );
        w.close();
    }
    w.close();
}

/// v12's edge ids: `id_<from>_<to>_<n>` for the n-th relationship, `edgeNote<k>` for notes.
fn edge_id(model: &ClassModel, e: &EdgeView) -> String {
    if e.kind == EdgeKind::Note {
        let id = &model.notes[e.index].id;
        return format!("edgeNote{}", id.strip_prefix("note").unwrap_or(id));
    }
    let r = &model.relations[e.index];
    format!("id_{}_{}_{}", r.start.id, r.end.id, e.index + 1)
}

fn draw_edges(
    w: &mut SvgWriter,
    p: &ClassLayout,
    paint: &Paints,
    model: &ClassModel,
    ids: &[String],
) {
    w.open(
        "g",
        &[
            ("class", "edgePaths".into()),
            ("fill", "none".into()),
            ("stroke", Attr::Str(&paint.line)),
            ("stroke-width", Attr::Str(&paint.stroke_width)),
            ("stroke-linecap", "round".into()),
        ],
    );
    for (e, id) in p.edges.iter().zip(ids) {
        let route = p.model.edges.get(&e.layout_id);
        let pattern = if e.kind == EdgeKind::Note {
            "dotted"
        } else if e.dashed {
            "dashed"
        } else {
            "solid"
        };
        let class = format!(
            "edge relation edge-thickness-normal edge-pattern-{pattern}{}",
            if e.kind == EdgeKind::Lollipop {
                " lollipop"
            } else {
                ""
            }
        );
        let ast = (e.kind != EdgeKind::Note).then(|| model.relations[e.index].ast.as_str());
        w.open(
            "g",
            &[
                ("class", Attr::Owned(class)),
                ("data-id", Attr::Str(id)),
                ("data-ast", ast.into()),
            ],
        );
        if let Some(route) = route.filter(|r| r.points.len() > 1) {
            let curve = route.curve.unwrap_or(if e.source == e.target {
                EdgeCurve::Rounded
            } else {
                p.curve
            });
            let path = route_path(
                &route.points,
                curve,
                paint.markers.trim(e.start_marker),
                paint.markers.trim(e.end_marker),
                route.radius,
            );
            w.outline(
                OutlineRole::Edge,
                OutlineTag::Path,
                &[
                    ("d", Attr::Str(&path.d)),
                    (
                        "stroke-dasharray",
                        match pattern {
                            "dashed" => "3".into(),
                            "dotted" => "2".into(),
                            _ => Attr::None,
                        },
                    ),
                    (
                        "stroke-linecap",
                        if pattern == "solid" {
                            Attr::None
                        } else {
                            "butt".into()
                        },
                    ),
                ],
            );
            paint
                .markers
                .draw(w, e.start_marker, path.sx, path.sy, path.sdx, path.sdy);
            paint
                .markers
                .draw(w, e.end_marker, path.ex, path.ey, path.edx, path.edy);
        }
        w.close();
    }
    w.close();
}

fn draw_edge_labels(w: &mut SvgWriter, p: &ClassLayout, paint: &Paints, e: &EdgeView, id: &str) {
    let Some(at) = p.model.edges.get(&e.layout_id) else {
        return;
    };
    if let (Some(label), Some(pos), Some((fill, text))) = (&e.label, at.label, &paint.edge_label) {
        edge_label(
            w,
            label,
            pos.x,
            pos.y,
            id,
            &EdgeLabelPaint {
                fill: Attr::Str(fill),
                stroke: Attr::Str(&paint.line),
                text: &[("fill", Attr::Str(text))],
                patch_x: PX_BUILDER.label_patch.0,
                patch_y: PX_BUILDER.label_patch.1,
            },
        );
    }
    let ends = [
        (&e.start_label, at.start_label),
        (&e.end_label, at.end_label),
    ];
    if !ends.iter().any(|(l, p)| l.is_some() && p.is_some()) {
        return;
    }
    w.open(
        "g",
        &[
            ("class", "edgeTerminals".into()),
            ("data-id", Attr::Str(id)),
            ("fill", paint.text.as_deref().into()),
            ("font-size", paint.terminal_size.as_deref().into()),
        ],
    );
    for (label, pos) in ends {
        if let (Some(l), Some(pos)) = (label, pos) {
            w.label(l, pos.x, pos.y, &[]);
        }
    }
    w.close();
}

fn with_text<'a>(mut head: Attrs<'a>, text: &'a Attrs<'a>) -> Attrs<'a> {
    for (n, v) in text {
        set_attr(&mut head, n, v.clone());
    }
    head
}

/// `drawRow`.
fn draw_row(w: &mut SvgWriter, row: &ClassRow, attrs: &[(&str, Attr<'_>)]) {
    let label = &row.label;
    let cy = row.y + label.height / 2.0;
    if row.middle {
        w.label(label, row.x, cy, attrs);
        return;
    }
    if label.lines.is_empty() {
        w.leaf("text", attrs);
        return;
    }
    w.label_with(label, true, row.x + label.width / 2.0, cy, attrs);
}

#[allow(clippy::too_many_arguments)]
fn draw_class(
    w: &mut SvgWriter,
    ctx: &RenderContext<'_>,
    p: &ClassLayout,
    paint: &Paints,
    view: &BoxView,
    node: &ClassNode,
    order: usize,
    style: &CheckedStyle,
) {
    let Some(b) = p.model.nodes.get(&view.layout_id) else {
        return;
    };
    let slot = paint.slots.of(order);
    let frame = grown_box(
        Size {
            width: view.width,
            height: view.height,
        },
        Some(Size {
            width: b.width,
            height: b.height,
        }),
    );
    let (x, y) = placed(b);
    let class = format!("node{}", cls(&node.classes));
    w.open(
        "g",
        &[
            ("class", Attr::Owned(class)),
            ("data-id", Attr::Str(&node.id)),
            ("data-ast", Attr::Str(&node.ast)),
            ("data-color-id", slot.as_ref().map(|s| s.id.as_str()).into()),
            ("transform", translate(x + frame.dx, y + frame.dy).into()),
            ("cursor", click_cursor(&node.classes).into()),
        ],
    );
    if let Some(t) = node.tooltip.as_deref().filter(|t| !t.is_empty()) {
        w.text_element("title", None, t);
    }
    let level = SecurityLevel::resolve(ctx.config.str("securityLevel"));
    let href = node.link.as_deref().and_then(|l| check_url(l, level, None));
    if let Some(href) = &href {
        w.open(
            "a",
            &[
                ("href", Attr::Str(href)),
                (
                    "target",
                    check_link_target(node.link_target.as_deref()).into(),
                ),
            ],
        );
    }
    let mut shape: Attrs<'_> = vec![
        (
            "fill",
            match &slot {
                Some(s) if s.fill.is_some() => Attr::Owned(s.fill.clone().unwrap_or_default()),
                _ => Attr::Str(&paint.box_fill),
            },
        ),
        (
            "stroke",
            match &slot {
                Some(s) => Attr::Owned(s.stroke.clone()),
                None => Attr::Str(&paint.box_stroke),
            },
        ),
        ("stroke-width", Attr::Str(&paint.stroke_width)),
    ];
    for (n, v) in &style.shape {
        set_attr(&mut shape, n, Attr::Str(v));
    }
    let mut outer: Attrs<'_> = vec![
        ("class", "outer-path".into()),
        ("x", (-frame.dx).into()),
        ("y", (-frame.dy).into()),
        ("width", frame.width.into()),
        ("height", frame.height.into()),
        ("filter", paint.shadow.as_deref().into()),
    ];
    for (n, v) in &shape {
        set_attr(&mut outer, n, v.clone());
    }
    w.outline(OutlineRole::Node, OutlineTag::Rect, &outer);
    let get = |name: &str| {
        shape
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or(Attr::None)
    };
    let stroke = get("stroke");
    let lift = if stroke.as_str() == Some(paint.box_stroke.as_str()) {
        paint.lift
    } else {
        0.0
    };
    for &dy in &view.dividers {
        let d = PathBuilder::new()
            .move_to(-frame.dx, dy)
            .line_to(frame.width - frame.dx, dy + lift)
            .done();
        w.outline(
            OutlineRole::Divider,
            OutlineTag::Path,
            &[
                ("class", "divider".into()),
                ("d", Attr::Owned(d)),
                ("fill", "none".into()),
                ("stroke", stroke.clone()),
                ("stroke-width", get("stroke-width")),
                ("stroke-dasharray", get("stroke-dasharray")),
                ("opacity", get("opacity")),
                ("stroke-opacity", get("stroke-opacity")),
            ],
        );
    }
    let mut text: Attrs<'_> = vec![(
        "fill",
        style
            .shape_get("fill")
            .filter(|f| !f.is_empty())
            .and_then(|f| ctx.theme.ink(f))
            .into(),
    )];
    for (n, v) in &style.text {
        set_attr(&mut text, n, Attr::Str(v));
    }
    if let Some(row) = &view.annotation {
        draw_row(
            w,
            row,
            &with_text(vec![("class", "annotation".into())], &text),
        );
    }
    draw_row(
        w,
        &view.name,
        &with_text(vec![("class", "title".into())], &text),
    );
    for c in &view.compartments {
        for row in &c.rows {
            let ast = row.ast.as_deref().unwrap_or("");
            let id = format!("{}{}", node.id, &ast[ast.rfind('#').unwrap_or(ast.len())..]);
            let head: Attrs<'_> = vec![
                (
                    "class",
                    if c.methods {
                        "member method".into()
                    } else {
                        "member attribute".into()
                    },
                ),
                ("data-id", Attr::Owned(id)),
                ("data-ast", Attr::Owned(ast.to_string())),
            ];
            draw_row(w, row, &with_text(head, &text));
        }
    }
    if href.is_some() {
        w.close();
    }
    w.close();
}
