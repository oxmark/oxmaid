//! Draws a laid-out JSON diagram: `packages/diagram-json/src/render/render.ts` . The
//! edges first, under the boxes, then one `g.json-box` per box with its outline, header and
//! rows.

use std::collections::HashMap;

use super::layout::{alias_edge_id, edge_id, lay_out, m, BoxView, Laid, RowKind};
use super::model::JsonModel;
use crate::v13::core::config::value::Value;
use crate::v13::core::layout::types::{EdgeCurve, Side};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{set_attr, translate, Attr, Attrs, PathBuilder, SvgWriter};
use crate::v13::core::text::MeasuredLabel;
use crate::v13::plugins::jsnum::parse_float;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};
use crate::v13::shared::svg::route::route_path;

/// `DEPTH_SLOTS`.
const DEPTH_SLOTS: usize = 12;

/// `VALUE_COLOR`.
fn value_color(kind: RowKind) -> &'static str {
    match kind {
        RowKind::String => "jsonStringColor",
        RowKind::Number => "jsonNumberColor",
        RowKind::Boolean => "jsonBooleanColor",
        RowKind::Null => "jsonNullColor",
        RowKind::Summary | RowKind::Empty | RowKind::Alias => "jsonSummaryColor",
    }
}

/// The colour of each depth from a family (`byDepth`).
struct ByDepth {
    slots: usize,
    colors: HashMap<usize, String>,
}

impl ByDepth {
    fn new(ctx: &RenderContext<'_>, name: &str, palette: &str, depths: &[usize]) -> Self {
        let slots = ctx.theme.palette(palette).len().clamp(1, DEPTH_SLOTS);
        let mut colors = HashMap::new();
        for &d in depths {
            let slot = d % slots;
            colors
                .entry(slot)
                .or_insert_with(|| ctx.theme.color(&format!("{name}{slot}")));
        }
        ByDepth { slots, colors }
    }

    fn of(&self, depth: usize) -> &str {
        self.colors
            .get(&(depth % self.slots))
            .map_or("", String::as_str)
    }
}

/// `Paints`.
struct Paints {
    font: String,
    font_size: String,
    fill: String,
    border: ByDepth,
    border_width: String,
    inset: f64,
    radius: f64,
    shadow: Option<String>,
    header_fill: ByDepth,
    header_text: String,
    edge: Option<String>,
    collapsed: Option<String>,
    separator: String,
    swatch_border: Option<String>,
    key: String,
    values: Vec<(RowKind, String)>,
}

impl Paints {
    fn value(&self, kind: RowKind) -> &str {
        self.values
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or("", |(_, c)| c.as_str())
    }
}

fn push_unique(list: &mut Vec<usize>, d: usize) {
    if !list.contains(&d) {
        list.push(d);
    }
}

fn paints(ctx: &RenderContext<'_>, boxes: &[BoxView<'_>]) -> Paints {
    let theme = &ctx.theme;
    let mut values: Vec<(RowKind, String)> = Vec::new();
    let mut depths = Vec::new();
    let mut headed = Vec::new();
    let mut joined = false;
    let mut indexed = false;
    let mut folded = false;
    for b in boxes {
        push_unique(&mut depths, b.bx.depth);
        if b.bx.header.is_some() {
            push_unique(&mut headed, b.bx.depth);
        }
        folded |= b.bx.stub;
        for r in &b.rows {
            let kind = r.row.kind;
            if !values.iter().any(|(k, _)| *k == kind) {
                values.push((kind, theme.color(value_color(kind))));
            }
            joined |= !r.row.children.is_empty() || !r.row.aliases.is_empty();
            folded |= r.row.folded;
            indexed |= r.row.index;
        }
    }
    if indexed && !values.iter().any(|(k, _)| *k == RowKind::Summary) {
        values.push((RowKind::Summary, theme.color("jsonSummaryColor")));
    }
    let font = theme.font("fontFamily");
    let font_size = theme.length("fontSize");
    let fill = theme.color("jsonBoxBkg");
    let border = ByDepth::new(ctx, "jsonBorder", "borderColorArray", &depths);
    let border_width = theme.length("strokeWidth");
    let inset = theme.number("strokeWidth") / 2.0;
    let radius = theme.number("radius");
    let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    let header_fill = ByDepth::new(ctx, "jsonHeaderBkg", "bkgColorArray", &headed);
    let header_text = theme.color("jsonHeaderTextColor");
    let edge = joined.then(|| theme.color("jsonEdgeColor"));
    let collapsed = folded.then(|| theme.color("jsonCollapsedColor"));
    let separator = theme.color("jsonRowSeparator");
    let swatch_border = boxes
        .iter()
        .any(|b| b.rows.iter().any(|r| r.swatch.is_some()))
        .then(|| theme.color("jsonSwatchBorder"));
    let key = theme.color("jsonKeyColor");
    Paints {
        font,
        font_size,
        fill,
        border,
        border_width,
        inset,
        radius,
        shadow,
        header_fill,
        header_text,
        edge,
        collapsed,
        separator,
        swatch_border,
        key,
        values,
    }
}

/// `renderJson`.
pub(crate) fn render(model: &JsonModel, ctx: &RenderContext<'_>) -> String {
    let laid = lay_out(model, ctx);
    let mut w = ctx.writer("json");
    let paint = paints(ctx, &laid.boxes);
    let max_width = !matches!(
        ctx.config.get("json").and_then(|j| j.get("useMaxWidth")),
        Some(Value::Bool(false))
    );
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "json",
            role_description: None,
            view_box: bounds_view_box(0.0, 0.0, laid.layout.width, laid.layout.height),
            max_width,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", Attr::Str(&paint.font)),
                ("font-size", Attr::Str(&paint.font_size)),
            ],
        },
    );
    if let Some(stroke) = &paint.edge {
        w.open("g", &[("class", Attr::Str("json-edges"))]);
        for b in &laid.boxes {
            draw_edge(&mut w, &laid, &edge_id(b.id()), stroke, false);
        }
        for row in laid.boxes.iter().flat_map(|b| &b.rows) {
            for target in &row.row.aliases {
                let id = alias_edge_id(row.row.ast, target);
                draw_edge(&mut w, &laid, &id, stroke, true);
            }
        }
        w.close();
    }
    if !laid.boxes.is_empty() {
        w.open("g", &[("class", Attr::Str("json-boxes"))]);
        for b in &laid.boxes {
            draw_box(&mut w, &laid, b, &paint);
        }
        w.close();
    }
    w.close();
    w.finish()
}

/// `drawEdge`: the edge into a box, or a YAML alias's, dashed.
fn draw_edge(w: &mut SvgWriter, laid: &Laid<'_>, id: &str, stroke: &str, alias: bool) {
    let Some(route) = laid.layout.edges.get(id) else {
        return;
    };
    if route.points.len() < 2 {
        return;
    }
    let d = route_path(
        &route.points,
        route.curve.unwrap_or(EdgeCurve::Step),
        0.0,
        0.0,
        route.radius,
    )
    .d;
    w.outline(
        OutlineRole::Edge,
        OutlineTag::Path,
        &[
            (
                "class",
                Attr::Str(if alias {
                    "json-edge json-alias"
                } else {
                    "json-edge"
                }),
            ),
            ("d", Attr::Owned(d)),
            ("fill", Attr::Str("none")),
            ("stroke", Attr::Str(stroke)),
            ("stroke-width", Attr::Num(m::EDGE)),
            (
                "stroke-dasharray",
                if alias { Attr::Str("6 4") } else { Attr::None },
            ),
            ("stroke-linejoin", Attr::Str("round")),
        ],
    );
}

fn spread<'a>(attrs: &mut Attrs<'a>, decls: &'a [(&'static str, String)]) {
    for (n, v) in decls {
        set_attr(attrs, n, Attr::Str(v));
    }
}

fn draw_box(w: &mut SvgWriter, laid: &Laid<'_>, view: &BoxView<'_>, paint: &Paints) {
    let Some(placed) = laid.layout.nodes.get(view.id()) else {
        return;
    };
    let bx = &view.bx;
    let shape = view.style.as_ref().map(|s| s.shape.as_slice());
    let border: &str = shape
        .and_then(|s| s.iter().find(|(n, _)| *n == "stroke"))
        .map_or_else(|| paint.border.of(bx.depth), |(_, v)| v.as_str());
    w.open(
        "g",
        &[
            ("class", Attr::Str("json-box")),
            ("data-id", Attr::Str(bx.path)),
            ("data-ast", Attr::Str(bx.ast)),
            (
                "transform",
                Attr::Owned(translate(
                    placed.x - view.width / 2.0,
                    placed.y - view.height / 2.0,
                )),
            ),
        ],
    );
    let mut a: Attrs<'_> = vec![
        ("class", Attr::Str("json-box-outline")),
        ("x", Attr::Num(0.0)),
        ("y", Attr::Num(0.0)),
        ("width", Attr::Num(view.width)),
        ("height", Attr::Num(view.height)),
        ("rx", Attr::Num(paint.radius)),
        ("ry", Attr::Num(paint.radius)),
        ("fill", Attr::Str(&paint.fill)),
        ("stroke", Attr::Str(border)),
        ("stroke-width", Attr::Str(&paint.border_width)),
        (
            "filter",
            paint.shadow.as_deref().map_or(Attr::None, Attr::Str),
        ),
    ];
    if let Some(shape) = shape {
        spread(&mut a, shape);
    }
    w.outline(OutlineRole::Node, OutlineTag::Rect, &a);
    if view.header.is_some() {
        draw_header(w, view, border, paint);
    }
    if bx.stub {
        draw_collapsed(
            w,
            view.width,
            view.header_height / 2.0,
            paint.collapsed.as_deref().unwrap_or(""),
        );
    }
    for (i, row) in view.rows.iter().enumerate() {
        w.open(
            "g",
            &[
                ("class", Attr::Str("json-row")),
                ("data-id", Attr::Str(row.row.path)),
                ("data-ast", Attr::Str(row.row.ast)),
            ],
        );
        draw_row(w, view, i, paint);
        draw_port(w, laid, view, i, border, paint);
        w.close();
    }
    w.close();
}

fn draw_port(
    w: &mut SvgWriter,
    laid: &Laid<'_>,
    view: &BoxView<'_>,
    i: usize,
    border: &str,
    paint: &Paints,
) {
    let row = &view.rows[i];
    let cy = row.y + row.height / 2.0;
    if row.row.folded {
        return draw_collapsed(w, view.width, cy, paint.collapsed.as_deref().unwrap_or(""));
    }
    // `portEdgeId`.
    let drawn = |ids: &[&str]| -> Option<String> {
        let id = ids.iter().find(|id| laid.layout.nodes.get(id).is_some())?;
        Some(id.to_string())
    };
    let Some(edge) = drawn(&row.row.children)
        .map(|id| edge_id(&id))
        .or_else(|| drawn(&row.row.aliases).map(|id| alias_edge_id(row.row.ast, &id)))
    else {
        return;
    };
    let left = laid
        .layout
        .edges
        .get(&edge)
        .is_some_and(|e| e.ports.0 == Side::Left);
    w.outline(
        OutlineRole::Mark,
        OutlineTag::Circle,
        &[
            ("class", Attr::Str("json-port")),
            ("cx", Attr::Num(if left { 0.0 } else { view.width })),
            ("cy", Attr::Num(cy)),
            ("r", Attr::Num(m::PORT_RADIUS)),
            ("fill", Attr::Str(&paint.fill)),
            ("stroke", Attr::Str(border)),
            ("stroke-width", Attr::Num(m::PORT_RING)),
        ],
    );
}

/// `drawCollapsed`: three dots ending the box's padding from its right.
fn draw_collapsed(w: &mut SvgWriter, width: f64, cy: f64, fill: &str) {
    let r = m::DOT / 2.0;
    let last = width - m::PAD_X - r;
    w.open("g", &[("class", Attr::Str("json-collapsed"))]);
    for k in (0..3).rev() {
        w.outline(
            OutlineRole::Mark,
            OutlineTag::Circle,
            &[
                ("class", Attr::Str("json-collapsed-dot")),
                ("cx", Attr::Num(last - f64::from(k) * (m::DOT + m::DOT_GAP))),
                ("cy", Attr::Num(cy)),
                ("r", Attr::Num(r)),
                ("fill", Attr::Str(fill)),
            ],
        );
    }
    w.close();
}

/// `band`.
fn band(left: f64, right: f64, top: f64, bottom: f64, r_top: f64, r_bottom: f64) -> String {
    let mut p = PathBuilder::new();
    p.move_to(left, bottom - r_bottom)
        .line_to(left, top + r_top);
    if r_top > 0.0 {
        p.arc_to(r_top, r_top, 0.0, false, true, left + r_top, top);
    }
    p.line_to(right - r_top, top);
    if r_top > 0.0 {
        p.arc_to(r_top, r_top, 0.0, false, true, right, top + r_top);
    }
    p.line_to(right, bottom - r_bottom);
    if r_bottom > 0.0 {
        p.arc_to(
            r_bottom,
            r_bottom,
            0.0,
            false,
            true,
            right - r_bottom,
            bottom,
        );
        p.line_to(left + r_bottom, bottom);
        p.arc_to(
            r_bottom,
            r_bottom,
            0.0,
            false,
            true,
            left,
            bottom - r_bottom,
        );
    }
    p.close().done()
}

/// `bandRadius`.
fn band_radius(view: &BoxView<'_>, paint: &Paints, height: f64) -> f64 {
    let r = (paint.radius - paint.inset)
        .min(height)
        .min(view.width / 2.0 - paint.inset);
    r.max(0.0)
}

fn draw_header(w: &mut SvgWriter, view: &BoxView<'_>, border: &str, paint: &Paints) {
    let bottom = view.header_height;
    let inset = paint.inset;
    let right = view.width - inset;
    let r = band_radius(view, paint, bottom - inset);
    let stub = view.bx.stub;
    w.outline(
        OutlineRole::Part,
        OutlineTag::Path,
        &[
            ("class", Attr::Str("json-header-bkg")),
            (
                "d",
                Attr::Owned(band(
                    inset,
                    right,
                    inset,
                    bottom,
                    r,
                    if stub { r } else { 0.0 },
                )),
            ),
            ("fill", Attr::Str(paint.header_fill.of(view.bx.depth))),
        ],
    );
    if !stub {
        rule(w, "json-header-rule", inset, right, bottom, border);
    }
    let mut a: Attrs<'_> = vec![
        ("class", Attr::Str("json-header")),
        ("fill", Attr::Str(&paint.header_text)),
        ("font-weight", Attr::Str("bold")),
    ];
    if let Some(s) = &view.style {
        spread(&mut a, &s.text);
    }
    if let Some(h) = &view.header {
        text(w, h, view.key_x, bottom / 2.0, a);
    }
}

fn draw_band(w: &mut SvgWriter, view: &BoxView<'_>, i: usize, paint: &Paints) {
    let row = &view.rows[i];
    let Some(style) = &row.style else {
        return;
    };
    let shape = &style.shape;
    let inset = paint.inset;
    let sw = shape
        .iter()
        .find(|(n, _)| *n == "stroke-width")
        .map_or(m::RULE, |(_, v)| parse_float(v));
    let half = (if sw.is_nan() || sw == 0.0 {
        m::RULE
    } else {
        sw
    }) / 2.0;
    let first = i == 0 && view.header.is_none();
    let last = i == view.rows.len() - 1;
    let top = row.y + if first { inset } else { m::RULE / 2.0 } + half;
    let bottom = row.y + row.height - if last { inset } else { m::RULE / 2.0 } - half;
    let r = (band_radius(view, paint, row.height / 2.0) - half).max(0.0);
    let mut a: Attrs<'_> = vec![
        ("class", Attr::Str("json-row-bkg")),
        (
            "d",
            Attr::Owned(band(
                inset + half,
                view.width - inset - half,
                top,
                bottom,
                if first { r } else { 0.0 },
                if last { r } else { 0.0 },
            )),
        ),
        ("fill", Attr::Str("none")),
        ("stroke", Attr::Str("none")),
        ("stroke-width", Attr::Num(m::RULE)),
    ];
    spread(&mut a, shape);
    w.outline(OutlineRole::Part, OutlineTag::Path, &a);
}

/// `rule`: a horizontal rule across the box at `y`.
fn rule(w: &mut SvgWriter, cls: &str, x1: f64, x2: f64, y: f64, stroke: &str) {
    let d = PathBuilder::new().move_to(x1, y).line_to(x2, y).done();
    w.outline(
        OutlineRole::Divider,
        OutlineTag::Path,
        &[
            ("class", Attr::Str(cls)),
            ("d", Attr::Owned(d)),
            ("fill", Attr::Str("none")),
            ("stroke-width", Attr::Num(m::RULE)),
            ("stroke", Attr::Str(stroke)),
        ],
    );
}

fn draw_row(w: &mut SvgWriter, view: &BoxView<'_>, i: usize, paint: &Paints) {
    let row = &view.rows[i];
    let kind = row.row.kind;
    if i > 0 {
        rule(
            w,
            "json-row-separator",
            paint.inset,
            view.width - paint.inset,
            row.y,
            &paint.separator,
        );
    }
    if row.style.as_ref().is_some_and(|s| !s.shape.is_empty()) {
        draw_band(w, view, i, paint);
    }
    let y = row.y + row.height / 2.0;
    let styled = row.style.as_ref().or(view.style.as_ref()).map(|s| &s.text);
    if let Some(key) = &row.key {
        let index = row.row.index;
        let mut a: Attrs<'_> = vec![
            (
                "class",
                Attr::Str(if index {
                    "json-key json-index"
                } else {
                    "json-key"
                }),
            ),
            (
                "fill",
                Attr::Str(if index {
                    paint.value(RowKind::Summary)
                } else {
                    &paint.key
                }),
            ),
        ];
        if let Some(s) = styled {
            spread(&mut a, s);
        }
        text(w, key, view.key_x, y, a);
    }
    if let Some(swatch) = &row.swatch {
        w.outline(
            OutlineRole::Mark,
            OutlineTag::Rect,
            &[
                ("class", Attr::Str("json-swatch")),
                ("x", Attr::Num(view.value_x)),
                ("y", Attr::Num(y - m::SWATCH / 2.0)),
                ("width", Attr::Num(m::SWATCH)),
                ("height", Attr::Num(m::SWATCH)),
                ("rx", Attr::Num(m::SWATCH_RADIUS)),
                ("ry", Attr::Num(m::SWATCH_RADIUS)),
                ("fill", Attr::Str(swatch)),
                (
                    "stroke",
                    paint.swatch_border.as_deref().map_or(Attr::None, Attr::Str),
                ),
                ("stroke-width", Attr::Num(m::RULE)),
            ],
        );
    }
    let marked = if row.row.alias && kind != RowKind::Alias {
        " json-alias"
    } else {
        ""
    };
    let class = format!("json-value json-{}{marked}", kind.name());
    let mut a: Attrs<'_> = vec![
        ("class", Attr::Owned(class)),
        ("fill", Attr::Str(paint.value(kind))),
        (
            "font-style",
            if kind == RowKind::Null {
                Attr::Str("italic")
            } else {
                Attr::None
            },
        ),
    ];
    if let Some(s) = styled {
        spread(&mut a, s);
    }
    text(w, &row.value, view.value_x + row.offset, y, a);
}

/// `KEPT_BLANKS`: `/^ | $| {2}/`.
fn kept_blanks(s: &str) -> bool {
    s.starts_with(' ') || s.ends_with(' ') || s.contains("  ")
}

fn first(l: &[crate::v13::core::text::label::Run]) -> &str {
    l.first().map_or("", |r| r.text.as_str())
}

/// `text`: one label starting at `x`, centred on `y`; an empty one draws nothing.
fn text<'a>(w: &mut SvgWriter, label: &MeasuredLabel, x: f64, y: f64, mut attrs: Attrs<'a>) {
    if label.lines.iter().all(|l| first(l).is_empty()) {
        return;
    }
    let keep = label.lines.iter().any(|l| kept_blanks(first(l)));
    set_attr(
        &mut attrs,
        "xml:space",
        if keep {
            Attr::Str("preserve")
        } else {
            Attr::None
        },
    );
    w.label(label, x + label.width / 2.0, y, &attrs);
}
