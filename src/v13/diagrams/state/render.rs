//! Draws a laid-out state diagram: `src/render/render.ts` and `src/render/shapes.ts`.

use std::collections::HashMap;

use super::layout::{layout_state, EdgeView, GroupView, NodeView, Shape, StateLayout};
use super::layout::{DESC_GAP, STATE_PAD};
use super::{StateKind, StateLink, StateModel, StateNode};
use crate::v13::core::config::Value;
use crate::v13::core::embed::folded::{draw_folded, FoldedPaint};
use crate::v13::core::embed::framed::draw_framed;
use crate::v13::core::layout::types::{EdgeCurve, LayoutModelNode, Size};
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::CheckedStyle;
use crate::v13::core::svg::escape::js_min;
use crate::v13::core::svg::path::translate;
use crate::v13::core::svg::url::{check_link_target, check_url, SecurityLevel};
use crate::v13::core::svg::writer::{set_attr, OutlineRole, OutlineTag};
use crate::v13::core::svg::{Attr, Attrs, SvgWriter};
use crate::v13::diagrams::graph_common::{
    cls, place_title, section_num, titled_view_box, PaletteSlots, PaletteTint,
};
use crate::v13::shared::layout::graph::grown_box;
use crate::v13::shared::shapes::kit::draw_poly;
use crate::v13::shared::svg::arrowheads::MarkerPaint;
use crate::v13::shared::svg::arrowheads::{arrowheads, marker, marker_trim, Arrowheads, LineEnd};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};
use crate::v13::shared::svg::graph::{edge_label, EdgeLabelPaint};
use crate::v13::shared::svg::route::route_path;

/// v12 `.note-edge { stroke-dasharray: 5 }` and `rect.divider { stroke-dasharray: 10,10 }`.
const NOTE_DASH: &str = "5";
const DIVIDER_DASH: &str = "10 10";
/// v12's state corner radius.
const STATE_RADIUS: f64 = 5.0;
/// v12 `stateEnd`: the ring and the dot are 2 wide; the dot is 5/14 of the ring.
const END_STROKE: f64 = 2.0;
const END_DOT: f64 = 5.0 / 14.0;

struct CompositePaint {
    title: String,
    body: String,
    alt: String,
    text: String,
    radius: f64,
}

/// `Paints`: every theme variable the body uses, read before the root is written.
struct Paints {
    head: Arrowheads,
    font: String,
    font_size: String,
    stroke_width: String,
    fill: String,
    border: String,
    plain_border: String,
    text: String,
    transition: String,
    line: String,
    line_outline: String,
    arrow: String,
    shadow: Option<String>,
    choice_radius: f64,
    composite: Option<CompositePaint>,
    note: Option<(String, String, String)>,
    edge_label: Option<(String, String)>,
    /// Folded blocks: the icon's filled nodes and the type's muted grey.
    folded: Option<(String, String)>,
    embed: Option<EmbedPaint>,
    slots: HashMap<String, PaletteTint>,
}

/// Open embedded blocks: the opaque panel's fill and the host's radius.
struct EmbedPaint {
    panel: String,
    radius: f64,
    /// The frame's fill where the theme sets one; else the state's.
    frame: Option<String>,
}

/// `isStyled`: a state with a class or a style, other than one whose every declaration the
/// style check dropped.
fn is_styled(st: &StateNode, declares: &[&str], style: Option<&CheckedStyle>) -> bool {
    if st.classes.is_empty() && st.styles.is_empty() {
        return false;
    }
    let given = !st.styles.is_empty() || st.classes.iter().any(|c| declares.contains(&c.as_str()));
    let Some(kept) = style.filter(|_| given) else {
        return true;
    };
    !kept.shape.is_empty() || !kept.text.is_empty()
}

/// `compositeSlots`: the palette slot of each composite and its regions.
fn composite_slots(
    ctx: &RenderContext<'_>,
    model: &StateModel,
    s: &StateLayout,
) -> HashMap<String, PaletteTint> {
    let mut slots = HashMap::new();
    if ctx.theme.value("stateCompositePalette") == "false" {
        return slots;
    }
    let palette = PaletteSlots::new(&ctx.theme, false);
    let declares: Vec<&str> = model
        .classes
        .iter()
        .filter(|c| !c.styles.is_empty())
        .map(|c| c.id.as_str())
        .collect();
    let mut next = 0;
    for st in &model.states {
        if st.kind != StateKind::Composite {
            continue;
        }
        let Some(tint) = palette.of(next) else {
            return slots;
        };
        next += 1;
        let view = s.groups.iter().find(|g| !g.region && g.id == st.id);
        if is_styled(st, &declares, view.map(|v| &v.style)) {
            continue;
        }
        for r in s.regions_of(&st.id) {
            slots.insert(
                r.clone(),
                PaletteTint {
                    id: tint.id.clone(),
                    stroke: tint.stroke.clone(),
                    fill: tint.fill.clone(),
                },
            );
        }
        slots.insert(st.id.clone(), tint);
    }
    slots
}

fn paints(ctx: &RenderContext<'_>, model: &StateModel, s: &StateLayout) -> Paints {
    let theme = &ctx.theme;
    let head = arrowheads(theme);
    let font = theme.font("fontFamily");
    let font_size = theme.length("fontSize");
    let stroke_width = theme.length("strokeWidth");
    let fill = theme.color("stateBkg");
    let border = theme.outline("nodeBorder");
    let plain_border = theme.color("nodeBorder");
    let text = theme.color("stateLabelColor");
    let transition = theme.color("transitionColor");
    let line = theme.color("lineColor");
    let line_outline = theme.outline("lineColor");
    let arrow = theme.color("arrowheadColor");
    let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    let choice_radius = theme.number("stateChoiceRadius");
    let composite = (!s.groups.is_empty()).then(|| CompositePaint {
        title: theme.color("compositeTitleBackground"),
        body: theme.color("compositeBackground"),
        alt: theme.color("altBackground"),
        text: theme.color("compositeTitleColor"),
        radius: theme.number("radius"),
    });
    let note = s.nodes.iter().any(|v| v.shape == Shape::Note).then(|| {
        (
            theme.color("noteBkgColor"),
            theme.outline("noteBorderColor"),
            theme.color("noteTextColor"),
        )
    });
    let edge_label = s.edges.iter().any(|e| e.label.width > 0.0).then(|| {
        (
            theme.color("stateEdgeLabelBackground"),
            theme.color("transitionLabelColor"),
        )
    });
    let blocks = || s.nodes.iter().filter(|v| v.shape == Shape::Embed);
    let folded = blocks()
        .any(|v| v.fold.is_some())
        .then(|| (theme.color("nodeBorder"), theme.color("mutedBorder")));
    let embed = blocks().any(|v| v.fold.is_none()).then(|| EmbedPaint {
        panel: theme.color("embedBkg"),
        radius: theme.number("radius"),
        frame: (theme.value("stateEmbedFrameBkg") != "currentColor")
            .then(|| theme.color("stateEmbedFrameBkg")),
    });
    let slots = composite_slots(ctx, model, s);
    Paints {
        head,
        font,
        font_size,
        stroke_width,
        fill,
        border,
        plain_border,
        text,
        transition,
        line,
        line_outline,
        arrow,
        shadow,
        choice_radius,
        composite,
        note,
        edge_label,
        folded,
        embed,
        slots,
    }
}

/// `{ ...head, ...style }`: the style's declarations over the attributes.
fn spread<'a>(mut head: Attrs<'a>, style: &'a [(&'static str, String)]) -> Attrs<'a> {
    for (n, v) in style {
        set_attr(&mut head, n, Attr::Str(v));
    }
    head
}

fn get<'a>(attrs: &[(&str, Attr<'a>)], name: &str) -> Attr<'a> {
    attrs
        .iter()
        .find(|(n, _)| *n == name)
        .map_or(Attr::None, |(_, v)| v.clone())
}

/// Renders a state diagram (`layoutState`, then `renderState`).
pub(crate) fn render(model: &StateModel, ctx: &RenderContext<'_>) -> String {
    let s = layout_state(model, ctx);
    let mut w = ctx.writer("state");
    let paint = paints(ctx, model, &s);
    let top_margin = section_num(ctx, "state", "titleTopMargin").unwrap_or(25.0);
    let title = place_title(model.title.as_deref(), s.model.width, top_margin, ctx, 18.0);
    let ink = title.as_ref().map(|_| ctx.theme.color("textColor"));
    let (width, height) = (s.model.width, s.model.height);
    let view_box = titled_view_box(width, height, title.as_ref(), 8.0)
        .unwrap_or_else(|| bounds_view_box(0.0, 0.0, width, height));
    let max_width = !matches!(ctx.config.at("state.useMaxWidth"), Some(Value::Bool(false)));
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "state statediagram",
            role_description: Some("stateDiagram"),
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
    w.open("g", &[("class", "clusters".into())]);
    for g in &s.groups {
        if g.region {
            draw_region(&mut w, &s, &paint, g);
        } else {
            draw_composite(&mut w, ctx, &s, &paint, model, g);
        }
    }
    w.close();
    w.open(
        "g",
        &[
            ("class", "edgePaths".into()),
            ("fill", "none".into()),
            ("stroke", Attr::Str(&paint.transition)),
            ("stroke-width", Attr::Str(&paint.stroke_width)),
            ("stroke-linecap", "round".into()),
        ],
    );
    for e in &s.edges {
        draw_edge(&mut w, &s, &paint, e);
    }
    w.close();
    w.open("g", &[("class", "edgeLabels".into())]);
    if let Some((fill, text)) = &paint.edge_label {
        for e in &s.edges {
            let Some(at) = s.model.edges.get(&e.id).and_then(|r| r.label) else {
                continue;
            };
            if e.label.width == 0.0 {
                continue;
            }
            edge_label(
                &mut w,
                &e.label,
                at.x,
                at.y,
                &e.id,
                &EdgeLabelPaint {
                    fill: Attr::Str(fill),
                    stroke: Attr::Str(&paint.transition),
                    text: &[("fill", Attr::Str(text))],
                    patch_x: PX_BUILDER.label_patch.0,
                    patch_y: PX_BUILDER.label_patch.1,
                },
            );
        }
    }
    w.close();
    let mut links: HashMap<&str, &StateLink> = HashMap::new();
    for l in &model.links {
        links.insert(&l.id, l);
    }
    w.open(
        "g",
        &[("class", "nodes".into()), ("fill", Attr::Str(&paint.text))],
    );
    let level = SecurityLevel::resolve(ctx.config.str("securityLevel"));
    for view in &s.nodes {
        let state = view.state.map(|k| &model.states[k]);
        let link = state.and_then(|st| links.get(st.id.as_str()).copied());
        draw_node(&mut w, ctx, &s, &paint, view, state, link, level);
    }
    w.close();
    if let (Some(t), Some(ink)) = (&title, &ink) {
        w.label(
            &t.label,
            t.x,
            t.y,
            &[
                ("class", "statediagramTitleText".into()),
                ("fill", Attr::Str(ink)),
                ("font-size", 18.0.into()),
            ],
        );
    }
    w.close();
    w.finish()
}

use crate::v13::core::config::ConfigExt;

/// A composite as v12 `roundedWithTitle` drew it: the title band and the body.
fn draw_composite(
    w: &mut SvgWriter,
    ctx: &RenderContext<'_>,
    s: &StateLayout,
    paint: &Paints,
    model: &StateModel,
    g: &GroupView,
) {
    let Some(b) = s.model.groups.get(&g.id) else {
        return;
    };
    let Some(c) = &paint.composite else { return };
    let slot = paint.slots.get(&g.id);
    let alt = g.depth % 2 == 1;
    let left = b.x - b.width / 2.0;
    let top = b.y - b.height / 2.0;
    let bottom = top + b.height;
    let band = js_min(
        bottom,
        b.title.y + g.label.height / 2.0 + PX_BUILDER.title_pad / 4.0,
    );
    let classes = g
        .state
        .map_or(&[][..], |k| model.states[k].classes.as_slice());
    let class = format!(
        "statediagram-state statediagram-cluster{}{}",
        if alt { " statediagram-cluster-alt" } else { "" },
        cls(classes)
    );
    w.open(
        "g",
        &[
            ("class", Attr::Owned(class)),
            ("data-id", Attr::Str(&g.id)),
            ("data-ast", Attr::Str(&g.ast)),
            ("data-color-id", slot.map(|t| t.id.as_str()).into()),
        ],
    );
    let stroke = slot.map_or(paint.border.as_str(), |t| t.stroke.as_str());
    let outer = spread(
        vec![
            ("class", "outer".into()),
            ("x", left.into()),
            ("y", top.into()),
            ("width", b.width.into()),
            ("height", b.height.into()),
            ("rx", c.radius.into()),
            (
                "fill",
                Attr::Str(slot.and_then(|t| t.fill.as_deref()).unwrap_or(&c.title)),
            ),
            ("stroke", Attr::Str(stroke)),
            ("stroke-width", Attr::Str(&paint.stroke_width)),
            ("filter", paint.shadow.as_deref().into()),
        ],
        &g.style.shape,
    );
    w.outline(OutlineRole::Part, OutlineTag::Rect, &outer);
    let inner = spread(
        vec![
            ("class", "inner".into()),
            ("x", left.into()),
            ("y", band.into()),
            ("width", b.width.into()),
            ("height", (bottom - band).into()),
            ("fill", Attr::Str(if alt { &c.alt } else { &c.body })),
            ("stroke", Attr::Str(stroke)),
            ("stroke-width", Attr::Str(&paint.stroke_width)),
        ],
        &g.style.shape,
    );
    w.outline(OutlineRole::Part, OutlineTag::Rect, &inner);
    let fill = g
        .style
        .shape_get("fill")
        .filter(|f| !f.is_empty())
        .and_then(|f| ctx.theme.ink(f))
        .unwrap_or(&c.text);
    let text = spread(
        vec![("class", "cluster-label".into()), ("fill", Attr::Str(fill))],
        &g.style.text,
    );
    w.label(&g.label, b.title.x, b.title.y, &text);
    let divider = slot.map_or(paint.plain_border.as_str(), |t| t.stroke.as_str());
    for d in s.dividers.iter().filter(|d| d.composite == g.id) {
        w.outline(
            OutlineRole::Divider,
            OutlineTag::Line,
            &[
                ("class", "divider".into()),
                ("x1", d.x1.into()),
                ("y1", d.y1.into()),
                ("x2", d.x2.into()),
                ("y2", d.y2.into()),
                ("stroke", Attr::Str(divider)),
                ("stroke-width", Attr::Str(&paint.stroke_width)),
                ("stroke-dasharray", DIVIDER_DASH.into()),
            ],
        );
    }
    w.close();
}

/// A concurrency region: its frame, with no border and no fill.
fn draw_region(w: &mut SvgWriter, s: &StateLayout, paint: &Paints, g: &GroupView) {
    let Some(b) = s.model.groups.get(&g.id) else {
        return;
    };
    let slot = paint.slots.get(&g.id);
    w.open(
        "g",
        &[
            (
                "class",
                "statediagram-state statediagram-cluster statediagram-region".into(),
            ),
            ("data-id", Attr::Str(&g.id)),
            ("data-ast", Attr::Str(&g.ast)),
            ("data-color-id", slot.map(|t| t.id.as_str()).into()),
        ],
    );
    w.outline(
        OutlineRole::Group,
        OutlineTag::Rect,
        &[
            ("class", "region".into()),
            ("x", (b.x - b.width / 2.0).into()),
            ("y", (b.y - b.height / 2.0).into()),
            ("width", b.width.into()),
            ("height", b.height.into()),
            ("fill", "none".into()),
            ("stroke", "none".into()),
        ],
    );
    w.close();
}

/// A transition: its path and a point arrowhead; a note's connector is dashed.
fn draw_edge(w: &mut SvgWriter, s: &StateLayout, paint: &Paints, e: &EdgeView) {
    let route = s.model.edges.get(&e.id);
    w.open(
        "g",
        &[
            (
                "class",
                if e.note {
                    "transition note-edge edge-thickness-normal edge-pattern-dashed".into()
                } else {
                    "transition edge-thickness-normal edge-pattern-solid".into()
                },
            ),
            ("data-id", Attr::Str(&e.id)),
            (
                "data-ast",
                if e.note {
                    Attr::None
                } else {
                    Attr::Str(&e.ast)
                },
            ),
        ],
    );
    if let Some(route) = route.filter(|r| r.points.len() > 1) {
        let curve = route.curve.unwrap_or(if e.source == e.target {
            EdgeCurve::Rounded
        } else {
            s.curve
        });
        let trim = if e.note {
            0.0
        } else {
            marker_trim("arrow_point", &paint.head)
        };
        let path = route_path(&route.points, curve, 0.0, trim, route.radius);
        w.outline(
            OutlineRole::Edge,
            OutlineTag::Path,
            &[
                ("d", Attr::Str(&path.d)),
                (
                    "stroke-dasharray",
                    if e.note { NOTE_DASH.into() } else { Attr::None },
                ),
                (
                    "stroke-linecap",
                    if e.note { "butt".into() } else { Attr::None },
                ),
            ],
        );
        if !e.note {
            let end = LineEnd {
                x: path.ex,
                y: path.ey,
                dx: path.edx,
                dy: path.edy,
            };
            marker(
                w,
                "arrow_point",
                end,
                &MarkerPaint::fill(Attr::Str(&paint.arrow)),
                &paint.head,
                false,
            );
        }
    }
    w.close();
}

fn node_class(view: &NodeView, state: Option<&StateNode>) -> String {
    match view.shape {
        Shape::Note => "node statediagram-note".into(),
        Shape::Start | Shape::End => "node default".into(),
        Shape::Embed => format!(
            "node embed{}{}",
            if view.fold.is_some() { " folded" } else { "" },
            cls(state.map_or(&[][..], |s| s.classes.as_slice()))
        ),
        _ => format!(
            "node statediagram-state{}",
            cls(state.map_or(&[][..], |s| s.classes.as_slice()))
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_node(
    w: &mut SvgWriter,
    ctx: &RenderContext<'_>,
    s: &StateLayout,
    paint: &Paints,
    view: &NodeView,
    state: Option<&StateNode>,
    link: Option<&StateLink>,
    level: SecurityLevel,
) {
    let Some(b) = s.model.nodes.get(&view.id) else {
        return;
    };
    // A block is one image to assistive technology, named by its title.
    let block_name = (view.shape == Shape::Embed).then_some(match state {
        Some(s) if !s.title.is_empty() => s.title.as_str(),
        _ => view.id.as_str(),
    });
    w.open(
        "g",
        &[
            ("class", Attr::Owned(node_class(view, state))),
            ("data-id", Attr::Str(&view.id)),
            ("data-ast", Attr::Str(&view.ast)),
            ("transform", translate(b.x, b.y).into()),
            ("role", block_name.map(|_| "img").into()),
            ("aria-label", block_name.into()),
        ],
    );
    if let Some(t) = link.map(|l| l.tooltip.as_str()).filter(|t| !t.is_empty()) {
        w.text_element("title", None, t);
    }
    let href = link.and_then(|l| check_url(&l.url, level, None));
    if let Some(href) = &href {
        w.open(
            "a",
            &[
                ("href", Attr::Str(href)),
                ("target", check_link_target(Some("_blank")).into()),
            ],
        );
    }
    if view.shape == Shape::Embed {
        draw_block(w, ctx, paint, view);
    } else {
        let (vw, vh) = grown(view, b);
        draw_state(w, ctx, paint, view, vw, vh);
    }
    if href.is_some() {
        w.close();
    }
    w.close();
}

/// An embedded diagram block, open in its frame or folded.
fn draw_block(w: &mut SvgWriter, ctx: &RenderContext<'_>, paint: &Paints, view: &NodeView) {
    let size = Size {
        width: view.w,
        height: view.h,
    };
    let style = &view.style;
    if let Some(fold) = &view.fold {
        // A border and a transparent background, which set a folded block apart from a composite.
        let frame = spread(
            vec![
                ("fill", "none".into()),
                ("stroke", Attr::Str(&paint.border)),
                ("stroke-width", Attr::Str(&paint.stroke_width)),
            ],
            &style.shape,
        );
        let (ink, muted) = paint
            .folded
            .as_ref()
            .map_or(("", ""), |(a, b)| (a.as_str(), b.as_str()));
        let paint = FoldedPaint {
            mark: get(&frame, "stroke"),
            frame,
            ink,
            title: spread(Vec::new(), &style.text),
            muted,
        };
        draw_folded(w, size, &view.label, fold, &paint);
        return;
    }
    let (Some(embed), Some(inner)) = (&paint.embed, ctx.embed(&view.id)) else {
        return;
    };
    let radius = (embed.radius > 0.0).then_some(embed.radius);
    let frame = spread(
        vec![
            ("rx", radius.into()),
            (
                "fill",
                Attr::Str(embed.frame.as_ref().unwrap_or(&paint.fill)),
            ),
            ("stroke", Attr::Str(&paint.border)),
            ("stroke-width", Attr::Str(&paint.stroke_width)),
            ("filter", paint.shadow.as_deref().into()),
        ],
        &style.shape,
    );
    let y = draw_framed(w, size, view.label.height, inner, &frame, &embed.panel);
    if view.label.height > 0.0 {
        let head = match style.shape_get("fill") {
            Some(fill) if !fill.is_empty() => vec![("fill", ctx.theme.ink(fill).into())],
            _ => Vec::new(),
        };
        w.label(&view.label, 0.0, y, &spread(head, &style.text));
    }
}

/// `grown`: a state or a note the layout grew is drawn at the box's size.
fn grown(view: &NodeView, b: &LayoutModelNode) -> (f64, f64) {
    if !matches!(view.shape, Shape::State | Shape::Described | Shape::Note) {
        return (view.w, view.h);
    }
    let frame = grown_box(
        Size {
            width: view.w,
            height: view.h,
        },
        Some(Size {
            width: b.width,
            height: b.height,
        }),
    );
    (frame.width, frame.height)
}

/// A state's, pseudo-state's or note's shape and label.
fn draw_state(
    w: &mut SvgWriter,
    ctx: &RenderContext<'_>,
    paint: &Paints,
    view: &NodeView,
    vw: f64,
    vh: f64,
) {
    let note = if view.shape == Shape::Note {
        paint.note.as_ref()
    } else {
        None
    };
    let style = &view.style;
    let shape = spread(
        vec![
            ("fill", Attr::Str(note.map_or(&paint.fill, |n| &n.0))),
            ("stroke", Attr::Str(note.map_or(&paint.border, |n| &n.1))),
            ("stroke-width", Attr::Str(&paint.stroke_width)),
            (
                "filter",
                if matches!(view.shape, Shape::Fork | Shape::Join) {
                    Attr::None
                } else {
                    paint.shadow.as_deref().into()
                },
            ),
        ],
        &style.shape,
    );
    let solid = spread(
        vec![
            ("fill", Attr::Str(&paint.line)),
            ("stroke", Attr::Str(&paint.line_outline)),
        ],
        &style.shape,
    );
    let solid_fill = get(&solid, "fill");
    let ring = if solid_fill.as_str() == Some(paint.line.as_str()) {
        Attr::Str(&paint.line_outline)
    } else {
        solid_fill
    };
    let shape_stroke = get(&shape, "stroke");
    let line_stroke = if shape_stroke.as_str() == Some(paint.border.as_str()) {
        Attr::Str(&paint.plain_border)
    } else {
        shape_stroke.clone()
    };
    let line_width = get(&shape, "stroke-width");
    let x = -vw / 2.0;
    let y = -vh / 2.0;
    match view.shape {
        // Drawn by `draw_block`.
        Shape::Embed => {}
        Shape::Start => {
            let mut a: Attrs<'_> = vec![
                ("class", "state-start".into()),
                ("cx", 0.0.into()),
                ("cy", 0.0.into()),
                ("r", (vw / 2.0).into()),
            ];
            a.extend(solid.iter().cloned());
            set_attr(&mut a, "filter", get(&shape, "filter"));
            w.outline(OutlineRole::Mark, OutlineTag::Circle, &a);
        }
        Shape::End => {
            let mut a: Attrs<'_> = vec![
                ("class", "state-end".into()),
                ("cx", 0.0.into()),
                ("cy", 0.0.into()),
                ("r", (vw / 2.0).into()),
            ];
            a.extend(shape.iter().cloned());
            set_attr(&mut a, "stroke", ring);
            set_attr(&mut a, "stroke-width", END_STROKE.into());
            w.outline(OutlineRole::Mark, OutlineTag::Circle, &a);
            w.outline(
                OutlineRole::Mark,
                OutlineTag::Circle,
                &[
                    ("class", "end-state-inner".into()),
                    ("cx", 0.0.into()),
                    ("cy", 0.0.into()),
                    ("r", (vw * END_DOT / 2.0).into()),
                    ("fill", line_stroke.clone()),
                    ("stroke", shape_stroke.clone()),
                    ("stroke-width", END_STROKE.into()),
                ],
            );
        }
        Shape::Choice => {
            let s = vw / 2.0;
            draw_poly(
                w,
                OutlineRole::Mark,
                vec![0.0, -s, s, 0.0, 0.0, s, -s, 0.0],
                Some(paint.choice_radius),
                &shape,
            );
        }
        Shape::Fork | Shape::Join => {
            let mut a: Attrs<'_> = vec![
                ("class", "fork-join".into()),
                ("x", x.into()),
                ("y", y.into()),
                ("width", vw.into()),
                ("height", vh.into()),
            ];
            a.extend(solid.iter().cloned());
            w.outline(OutlineRole::Mark, OutlineTag::Rect, &a);
        }
        Shape::Note => {
            let mut a: Attrs<'_> = vec![
                ("x", x.into()),
                ("y", y.into()),
                ("width", vw.into()),
                ("height", vh.into()),
            ];
            a.extend(shape.iter().cloned());
            w.outline(OutlineRole::Node, OutlineTag::Rect, &a);
        }
        Shape::State | Shape::Described => {
            let mut a: Attrs<'_> = vec![
                ("x", x.into()),
                ("y", y.into()),
                ("width", vw.into()),
                ("height", vh.into()),
                ("rx", STATE_RADIUS.into()),
            ];
            a.extend(shape.iter().cloned());
            w.outline(OutlineRole::Node, OutlineTag::Rect, &a);
        }
    }
    let fill: Attr<'_> = match style.shape_get("fill").filter(|f| !f.is_empty()) {
        Some(f) => ctx.theme.ink(f).into(),
        None => note.map(|n| n.2.as_str()).into(),
    };
    let text = spread(vec![("fill", fill)], &style.text);
    if view.shape == Shape::Described {
        // A described state's title, a divider, and the other description lines.
        let top = -vh / 2.0 + STATE_PAD.1;
        let rule = top + view.label.height + DESC_GAP / 2.0;
        let mut head: Attrs<'_> = vec![("class", "state-title".into())];
        head.extend(text.iter().cloned());
        w.label(&view.label, 0.0, top + view.label.height / 2.0, &head);
        w.outline(
            OutlineRole::Divider,
            OutlineTag::Line,
            &[
                ("class", "divider".into()),
                ("x1", (-vw / 2.0).into()),
                ("y1", rule.into()),
                ("x2", (vw / 2.0).into()),
                ("y2", rule.into()),
                ("stroke", line_stroke),
                ("stroke-width", line_width),
            ],
        );
        if let Some(rows) = &view.rows {
            let mut head: Attrs<'_> = vec![("class", "state-description".into())];
            head.extend(text.iter().cloned());
            w.label(rows, 0.0, rule + DESC_GAP / 2.0 + rows.height / 2.0, &head);
        }
    } else {
        w.label(&view.label, 0.0, 0.0, &text);
    }
}
