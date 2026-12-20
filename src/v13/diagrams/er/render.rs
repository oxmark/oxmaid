//! Draws a laid-out ER diagram: `packages/diagram-er/src/render/{render,edges}.ts`.

use std::collections::HashMap;

use super::layout::{end, layout, EdgeView, EntityView, ErLayout, GroupView};
use super::{Cardinality, ErModel};
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::types::{LayoutModelGroup, RoutePoint, Size};
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::spread_style;
use crate::v13::core::svg::writer::{get_attr, OutlineRole, OutlineTag};
use crate::v13::core::svg::{set_attr, translate, Attr, Attrs, PathBuilder, SvgWriter};
use crate::v13::core::text::MeasuredLabel;
use crate::v13::diagrams::erreq_kit::{cls, place_title, titled_view_box, Palette, PaletteTint};
use crate::v13::shared::layout::graph::grown_box;
use crate::v13::shared::svg::document::{open_svg_root, RootOptions};
use crate::v13::shared::svg::graph::{edge_label, EdgeLabelPaint};
use crate::v13::shared::svg::route::route_path;

/// The dash of a non-identifying line.
const DASH: &str = "8,8";
const CELL_CLASSES: [&str; 4] = [
    "attribute-type",
    "attribute-name",
    "attribute-keys",
    "attribute-comment",
];
/// The most a corner of a stepped route is rounded by.
const RADIUS: f64 = 5.0;
/// Room between two ends on one side at full size.
const END_GAP: f64 = 4.0;

struct TablePaint {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
    row_odd: Option<String>,
    row_even: Option<String>,
    row_odd_text: Option<String>,
    row_even_text: Option<String>,
    shadow: Option<String>,
}

struct EndPaint {
    stroke: String,
    stroke_width: String,
    circle_fill: Option<String>,
    many_circle: f64,
}

struct Cluster {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
}

struct Paints {
    font: String,
    font_size: String,
    table: TablePaint,
    ends: Option<EndPaint>,
    cluster: Option<Cluster>,
    edge_label: Option<(String, String)>,
    palette: Palette,
}

fn paints(ctx: &RenderContext<'_>, er: &ErLayout<'_>) -> Paints {
    let theme = &ctx.theme;
    let fill = theme.color("mainBkg");
    let stroke = theme.outline("nodeBorder");
    let stroke_width = theme.length("strokeWidth");
    let text = theme.color("nodeTextColor");
    let rows = er.entities.iter().any(|e| !e.rows.is_empty());
    let evens = er.entities.iter().any(|e| e.rows.len() > 1);
    let own_fill = |row: &str| theme.value(row) != theme.value("mainBkg");
    let row_odd = rows.then(|| theme.color("rowOdd"));
    let row_even = evens.then(|| theme.color("rowEven"));
    let row_odd_text = (rows && own_fill("rowOdd")).then(|| theme.color("erRowOddTextColor"));
    let row_even_text = (evens && own_fill("rowEven")).then(|| theme.color("erRowEvenTextColor"));
    let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    let table = TablePaint {
        fill,
        stroke,
        stroke_width,
        text,
        row_odd,
        row_even,
        row_odd_text,
        row_even_text,
        shadow,
    };
    let ends = (!er.edges.is_empty()).then(|| {
        let stroke = theme.color("lineColor");
        let stroke_width = theme.length("strokeWidth");
        let zero = er.edges.iter().any(|e| {
            e.relationship.from.cardinality.is_zero() || e.relationship.to.cardinality.is_zero()
        });
        EndPaint {
            stroke,
            stroke_width,
            circle_fill: zero.then(|| theme.color("erMarkerFill")),
            many_circle: if zero {
                theme.number("erZeroOrMoreCircleOffset")
            } else {
                0.0
            },
        }
    });
    let cluster = (!er.groups.is_empty()).then(|| Cluster {
        fill: theme.color("clusterBkg"),
        stroke: theme.outline("clusterBorder"),
        stroke_width: theme.length("clusterStrokeWidth"),
        text: theme.color("titleColor"),
    });
    let edge_label = er.edges.iter().any(|e| e.label.width > 0.0).then(|| {
        (
            theme.color("erEdgeLabelBackground"),
            theme.color("erEdgeLabelColor"),
        )
    });
    Paints {
        font: theme.font("fontFamily"),
        font_size: theme.length("fontSize"),
        table,
        ends,
        cluster,
        edge_label,
        palette: Palette::new(theme),
    }
}

/// `LineEnd`: where a line meets an outline, and the unit direction out along the line.
#[derive(Debug, Clone, Copy)]
struct LineEnd {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
    scale: f64,
}

fn near(a: &RoutePoint, b: &RoutePoint) -> bool {
    (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01
}

fn unit(a: &RoutePoint, b: &RoutePoint) -> (f64, f64) {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = crate::fdlibm::hypot(dx, dy);
    if len < 1e-9 {
        (0.0, 0.0)
    } else {
        (dx / len, dy / len)
    }
}

/// `corners`: the route without repeated points and points along a straight run.
fn corners(route: &[RoutePoint]) -> Vec<RoutePoint> {
    let mut out: Vec<RoutePoint> = Vec::with_capacity(route.len());
    for p in route {
        if out.last().is_some_and(|l| near(l, p)) {
            continue;
        }
        if out.len() >= 2 {
            let a = &out[out.len() - 2];
            let b = &out[out.len() - 1];
            let u = unit(a, b);
            let v = unit(b, p);
            if (u.0 * v.1 - u.1 * v.0).abs() < 1e-6 && u.0 * v.0 + u.1 * v.1 > 0.0 {
                out.pop();
            }
        }
        out.push(*p);
    }
    out
}

/// `routePath`: straight legs, each corner rounded by up to [`RADIUS`].
fn er_route_path(route: &[RoutePoint]) -> String {
    let pts = corners(route);
    let mut b = PathBuilder::new();
    let Some(first) = pts.first() else {
        return b.done();
    };
    b.move_to(first.x, first.y);
    for i in 1..pts.len().saturating_sub(1) {
        let prev = &pts[i - 1];
        let p = &pts[i];
        let next = &pts[i + 1];
        let before = crate::fdlibm::hypot(p.x - prev.x, p.y - prev.y);
        let after = crate::fdlibm::hypot(next.x - p.x, next.y - p.y);
        let r = js_min3(RADIUS, before / 2.0, after / 2.0);
        let u = unit(prev, p);
        let v = unit(p, next);
        b.line_to(p.x - u.0 * r, p.y - u.1 * r)
            .quad_to(p.x, p.y, p.x + v.0 * r, p.y + v.1 * r);
    }
    let last = pts[pts.len() - 1];
    b.line_to(last.x, last.y);
    b.done()
}

fn js_min3(a: f64, b: f64, c: f64) -> f64 {
    use crate::v13::core::svg::escape::js_min;
    js_min(js_min(a, b), c)
}

/// `lineEnd`.
fn line_end(route: &[RoutePoint], start: bool) -> Option<LineEnd> {
    let pts = corners(route);
    if pts.len() < 2 {
        return None;
    }
    let (at, next) = if start {
        (&pts[0], &pts[1])
    } else {
        (&pts[pts.len() - 1], &pts[pts.len() - 2])
    };
    let u = unit(at, next);
    Some(LineEnd {
        x: at.x,
        y: at.y,
        dx: u.0,
        dy: u.1,
        scale: 1.0,
    })
}

/// `edgeEnds` and `fitEnds`.
fn edge_ends(er: &ErLayout<'_>) -> HashMap<String, [Option<LineEnd>; 2]> {
    struct BoxEnd<'a> {
        b: &'a str,
        end: LineEnd,
        edge: &'a str,
        start: bool,
    }
    let mut all: Vec<BoxEnd<'_>> = Vec::new();
    for e in &er.edges {
        let Some(route) = er.model.edges.get(&e.relationship.id) else {
            continue;
        };
        if route.points.len() < 2 {
            continue;
        }
        if let Some(s) = line_end(&route.points, true) {
            all.push(BoxEnd {
                b: &e.source,
                end: s,
                edge: &e.relationship.id,
                start: true,
            });
        }
        if let Some(t) = line_end(&route.points, false) {
            all.push(BoxEnd {
                b: &e.target,
                end: t,
                edge: &e.relationship.id,
                start: false,
            });
        }
    }
    let side = |e: &BoxEnd<'_>| {
        (
            e.b.to_string(),
            crate::v13::core::layout::js_round(e.end.dx) as i64,
            crate::v13::core::layout::js_round(e.end.dy) as i64,
        )
    };
    let mut groups: HashMap<(String, i64, i64), Vec<usize>> = HashMap::new();
    for (i, e) in all.iter().enumerate() {
        groups.entry(side(e)).or_default().push(i);
    }
    let mut out: HashMap<String, [Option<LineEnd>; 2]> = HashMap::new();
    for (i, e) in all.iter().enumerate() {
        let mut nearest = f64::INFINITY;
        for &o in &groups[&side(e)] {
            if o == i {
                continue;
            }
            let oe = &all[o].end;
            let d = ((oe.x - e.end.x) * -e.end.dy + (oe.y - e.end.y) * e.end.dx).abs();
            if d > 0.01 {
                nearest = nearest.min(d);
            }
        }
        let fit = nearest / (2.0 * end::HALF + END_GAP);
        let fitted = if fit >= 1.0 {
            e.end
        } else {
            LineEnd {
                scale: fit,
                ..e.end
            }
        };
        let pair = out.entry(e.edge.to_string()).or_insert([None, None]);
        pair[if e.start { 0 } else { 1 }] = Some(fitted);
    }
    out
}

/// `drawEnd`.
fn draw_end(w: &mut SvgWriter, card: Cardinality, e: LineEnd, paint: &EndPaint) {
    if card == Cardinality::MdParent {
        return;
    }
    let LineEnd {
        x,
        y,
        dx,
        dy,
        scale: k,
    } = e;
    let px = |d: f64, s: f64| x + dx * d - dy * s * k;
    let py = |d: f64, s: f64| y + dy * d + dx * s * k;
    let mut b = PathBuilder::new();
    let bar = |b: &mut PathBuilder, d: f64| {
        b.move_to(px(d, -end::HALF), py(d, -end::HALF))
            .line_to(px(d, end::HALF), py(d, end::HALF));
    };
    let foot = |b: &mut PathBuilder| {
        for s in [-end::HALF, end::HALF] {
            b.move_to(px(0.0, s), py(0.0, s)).quad_to(
                px(end::TOE / 2.0, s),
                py(end::TOE / 2.0, s),
                px(end::TOE, 0.0),
                py(end::TOE, 0.0),
            );
        }
    };
    let (class, circle) = match card {
        Cardinality::OnlyOne => {
            bar(&mut b, end::BAR);
            bar(&mut b, end::BAR2);
            ("marker onlyOne", None)
        }
        Cardinality::ZeroOrOne => {
            bar(&mut b, end::BAR);
            ("marker zeroOrOne", Some(end::CIRCLE_ONE))
        }
        Cardinality::OneOrMore => {
            foot(&mut b);
            bar(&mut b, end::BAR_MANY);
            ("marker oneOrMore", None)
        }
        _ => {
            foot(&mut b);
            ("marker zeroOrMore", Some(paint.many_circle))
        }
    };
    w.open("g", &[("class", Attr::Str(class))]);
    let d = b.done();
    w.leaf(
        "path",
        &[
            ("d", Attr::Str(&d)),
            ("fill", Attr::Str("none")),
            ("stroke", Attr::Str(&paint.stroke)),
            ("stroke-width", Attr::Str(&paint.stroke_width)),
        ],
    );
    if let Some(c) = circle {
        w.leaf(
            "circle",
            &[
                ("cx", Attr::Num(px(c, 0.0))),
                ("cy", Attr::Num(py(c, 0.0))),
                ("r", Attr::Num(end::CIRCLE_R * k)),
                ("fill", paint.circle_fill.as_deref().into()),
                ("stroke", Attr::Str(&paint.stroke)),
                ("stroke-width", Attr::Str(&paint.stroke_width)),
            ],
        );
    }
    w.close();
}

/// Writes the whole `<svg>` document for an ER diagram.
pub(crate) fn render(model: &ErModel, ctx: &RenderContext<'_>) -> String {
    let er = layout(model, ctx);
    let mut w = ctx.writer("er");
    let paint = paints(ctx, &er);
    let ends = edge_ends(&er);
    let top_margin = ctx.config.num("er.titleTopMargin").unwrap_or(25.0);
    let title = place_title(
        model.title.as_deref(),
        er.model.width,
        top_margin,
        ctx,
        ctx.theme.number("fontSize"),
    );
    let ink = title.as_ref().map(|_| ctx.theme.color("textColor"));
    let view_box = titled_view_box(er.model.width, er.model.height, title.as_ref(), 8.0);
    let max_width = !matches!(ctx.config.at("er.useMaxWidth"), Some(Value::Bool(false)));
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "er erDiagram",
            role_description: None,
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
    if let Some(cluster) = &paint.cluster {
        w.open("g", &[("class", Attr::Str("clusters"))]);
        for g in &er.groups {
            if let Some(b) = er.model.groups.get(&g.subgraph.id) {
                draw_cluster(&mut w, g, b, ctx, &paint, cluster);
            }
        }
        w.close();
    }
    w.open(
        "g",
        &[
            ("class", Attr::Str("edgePaths")),
            ("fill", Attr::Str("none")),
        ],
    );
    for e in &er.edges {
        draw_edge(&mut w, &er, e, &paint, &ends);
    }
    w.close();
    w.open("g", &[("class", Attr::Str("edgeLabels"))]);
    if let Some((fill, text)) = &paint.edge_label {
        for e in &er.edges {
            let Some(at) = er.model.edges.get(&e.relationship.id).and_then(|r| r.label) else {
                continue;
            };
            let Some(line) = &paint.ends else { continue };
            if e.label.width == 0.0 {
                continue;
            }
            let id = edge_data_id(e);
            let text_attrs = [("fill", Attr::Str(text))];
            edge_label(
                &mut w,
                &e.label,
                at.x,
                at.y,
                &id,
                &EdgeLabelPaint {
                    fill: Attr::Str(fill),
                    stroke: Attr::Str(&line.stroke),
                    text: &text_attrs,
                    patch_x: PX_BUILDER.label_patch.0,
                    patch_y: PX_BUILDER.label_patch.1,
                },
            );
        }
    }
    w.close();
    w.open(
        "g",
        &[
            ("class", Attr::Str("nodes")),
            ("fill", Attr::Str(&paint.table.text)),
        ],
    );
    for view in &er.entities {
        draw_entity(&mut w, &er, view, ctx, &paint);
    }
    w.close();
    if let (Some(t), Some(ink)) = (&title, &ink) {
        w.label(
            &t.label,
            t.x,
            t.y,
            &[
                ("class", Attr::Str("erDiagramTitleText")),
                ("fill", Attr::Str(ink)),
            ],
        );
    }
    w.close();
    w.finish()
}

fn draw_cluster(
    w: &mut SvgWriter,
    g: &GroupView<'_>,
    b: &LayoutModelGroup,
    ctx: &RenderContext<'_>,
    paint: &Paints,
    cluster: &Cluster,
) {
    let sg = g.subgraph;
    let class = format!("cluster{}", cls(&sg.classes));
    w.open(
        "g",
        &[
            ("class", Attr::Str(&class)),
            ("data-id", Attr::Str(&sg.name)),
            ("data-ast", Attr::Str(&sg.id)),
        ],
    );
    let mut attrs: Attrs<'_> = vec![
        ("x", Attr::Num(b.x - b.width / 2.0)),
        ("y", Attr::Num(b.y - b.height / 2.0)),
        ("width", Attr::Num(b.width)),
        ("height", Attr::Num(b.height)),
        ("fill", Attr::Str(&cluster.fill)),
        ("stroke", Attr::Str(&cluster.stroke)),
        ("stroke-width", Attr::Str(&cluster.stroke_width)),
        ("filter", paint.table.shadow.as_deref().into()),
    ];
    spread_style(&mut attrs, &g.style.shape);
    w.outline(OutlineRole::Group, OutlineTag::Rect, &attrs);
    let fill = g.style.shape_get("fill");
    let ink = fill.and_then(|f| ctx.theme.ink(f));
    let mut text: Attrs<'_> = vec![
        ("class", Attr::Str("cluster-label")),
        ("fill", Attr::Str(ink.unwrap_or(&cluster.text))),
    ];
    spread_style(&mut text, &g.style.text);
    w.label(&g.label, b.title.x, b.title.y, &text);
    w.close();
}

/// The edge's `data-id`: `id_<from>_<to>_<index>`.
fn edge_data_id(e: &EdgeView<'_>) -> String {
    format!(
        "id_{}_{}_{}",
        e.relationship.from.name, e.relationship.to.name, e.index
    )
}

fn draw_edge(
    w: &mut SvgWriter,
    er: &ErLayout<'_>,
    e: &EdgeView<'_>,
    paint: &Paints,
    ends: &HashMap<String, [Option<LineEnd>; 2]>,
) {
    let r = e.relationship;
    let class = format!(
        "edge relationshipLine edge-thickness-normal edge-pattern-{}",
        if r.identifying { "solid" } else { "dashed" }
    );
    let id = edge_data_id(e);
    w.open(
        "g",
        &[
            ("class", Attr::Str(&class)),
            ("data-id", Attr::Str(&id)),
            ("data-ast", Attr::Str(&r.id)),
        ],
    );
    let route = er.model.edges.get(&r.id);
    if let (Some(route), Some(line)) = (route, &paint.ends) {
        if route.points.len() > 1 {
            let d = match route.curve {
                Some(c) => route_path(&route.points, c, 0.0, 0.0, route.radius).d,
                None => er_route_path(&route.points),
            };
            w.outline(
                OutlineRole::Edge,
                OutlineTag::Path,
                &[
                    ("d", Attr::Str(&d)),
                    ("stroke", Attr::Str(&line.stroke)),
                    ("stroke-width", Attr::Str(&line.stroke_width)),
                    (
                        "stroke-dasharray",
                        if r.identifying {
                            Attr::None
                        } else {
                            Attr::Str(DASH)
                        },
                    ),
                ],
            );
            if let Some([start, end]) = ends.get(&r.id) {
                if let Some(s) = start {
                    draw_end(w, r.from.cardinality, *s, line);
                }
                if let Some(t) = end {
                    draw_end(w, r.to.cardinality, *t, line);
                }
            }
        }
    }
    w.close();
}

fn draw_entity(
    w: &mut SvgWriter,
    er: &ErLayout<'_>,
    view: &EntityView<'_>,
    ctx: &RenderContext<'_>,
    paint: &Paints,
) {
    let Some(b) = er.model.nodes.get(&view.entity.id) else {
        return;
    };
    let slot = paint.palette.slot(view.order);
    let t = &paint.table;
    let class = format!("node{}", cls(&view.classes));
    let transform = translate(b.x, b.y);
    w.open(
        "g",
        &[
            ("class", Attr::Str(&class)),
            ("data-id", Attr::Str(&view.entity.name)),
            ("data-ast", Attr::Str(&view.entity.id)),
            ("data-color-id", slot.as_ref().map(|s| s.id.as_str()).into()),
            ("transform", Attr::Str(&transform)),
        ],
    );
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
    let left = -frame.width / 2.0;
    let top = -frame.height / 2.0;
    let mut outline: Attrs<'_> = vec![
        (
            "fill",
            Attr::Str(
                slot.as_ref()
                    .and_then(|s| s.fill.as_deref())
                    .unwrap_or(&t.fill),
            ),
        ),
        (
            "stroke",
            Attr::Str(
                slot.as_ref()
                    .map_or(t.stroke.as_str(), |s| s.stroke.as_str()),
            ),
        ),
        ("stroke-width", Attr::Str(&t.stroke_width)),
    ];
    spread_style(&mut outline, &view.style.shape);
    let mut rect: Attrs<'_> = vec![
        ("class", Attr::Str("outer-path")),
        ("x", Attr::Num(left)),
        ("y", Attr::Num(top)),
        ("width", Attr::Num(frame.width)),
        ("height", Attr::Num(frame.height)),
        ("filter", t.shadow.as_deref().into()),
    ];
    for (n, v) in &outline {
        set_attr(&mut rect, n, v.clone());
    }
    w.outline(OutlineRole::Node, OutlineTag::Rect, &rect);
    let shape_fill = view.style.shape_get("fill");
    let ink = shape_fill.and_then(|f| ctx.theme.ink(f));
    let mut text: Attrs<'_> = vec![("fill", ink.into())];
    spread_style(&mut text, &view.style.text);
    let mut name_attrs: Attrs<'_> = vec![("class", Attr::Str("name"))];
    for (n, v) in &text {
        set_attr(&mut name_attrs, n, v.clone());
    }
    if view.rows.is_empty() {
        w.label(&view.label, 0.0, 0.0, &name_attrs);
        w.close();
        return;
    }
    draw_rows(
        w,
        view,
        slot.as_ref(),
        t,
        er.pad_x,
        (left, top, frame.width),
        &text,
    );
    draw_dividers(w, view, &outline, left, top, frame.width, frame.height);
    let h = view.header;
    w.label(&view.label, 0.0, top + h.at + h.size / 2.0, &name_attrs);
    w.close();
}

#[allow(clippy::too_many_arguments)]
fn draw_rows(
    w: &mut SvgWriter,
    view: &EntityView<'_>,
    slot: Option<&PaletteTint>,
    t: &TablePaint,
    pad_x: f64,
    (left, top, width): (f64, f64, f64),
    text: &Attrs<'_>,
) {
    let own = view
        .style
        .shape_get("fill")
        .or_else(|| slot.and_then(|s| s.fill.as_deref()));
    for (i, row) in view.rows.iter().enumerate() {
        let even = (i + 1) % 2 == 0;
        let row_class = if even {
            "row-rect-even"
        } else {
            "row-rect-odd"
        };
        let (fill, ink) = match own {
            Some(o) => (Some(o), None),
            None if even => (t.row_even.as_deref(), t.row_even_text.as_deref()),
            None => (t.row_odd.as_deref(), t.row_odd_text.as_deref()),
        };
        let a = &view.entity.attributes[i];
        w.open(
            "g",
            &[
                ("class", Attr::Str(row_class)),
                ("data-id", Attr::Str(&a.name)),
                ("data-ast", Attr::Str(&a.id)),
                ("fill", ink.into()),
            ],
        );
        w.outline(
            OutlineRole::Part,
            OutlineTag::Rect,
            &[
                ("x", Attr::Num(left)),
                ("y", Attr::Num(top + row.band.at)),
                ("width", Attr::Num(width)),
                ("height", Attr::Num(row.band.size)),
                ("fill", fill.into()),
                ("stroke", Attr::Str("none")),
            ],
        );
        let cy = top + row.band.at + row.band.size / 2.0;
        for (c, &class) in CELL_CLASSES.iter().enumerate() {
            let col = view.columns[c];
            let cell: &MeasuredLabel = &row.cells[c];
            if col.size == 0.0 || cell.width == 0.0 {
                continue;
            }
            let mut attrs: Attrs<'_> = vec![("class", Attr::Str(class))];
            for (n, v) in text {
                set_attr(&mut attrs, n, v.clone());
            }
            w.label(cell, left + col.at + pad_x + cell.width / 2.0, cy, &attrs);
        }
        w.close();
    }
}

fn draw_dividers(
    w: &mut SvgWriter,
    view: &EntityView<'_>,
    outline: &Attrs<'_>,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
) {
    let right = left + width;
    let bottom = top + height;
    let under = top + view.header.at + view.header.size;
    let mut b = PathBuilder::new();
    b.move_to(left, top)
        .line_to(right, top)
        .line_to(right, bottom)
        .line_to(left, bottom)
        .close()
        .move_to(left, under)
        .line_to(right, under);
    for row in view.rows.iter().skip(1) {
        let y = top + row.band.at;
        b.move_to(left, y).line_to(right, y);
    }
    for col in view.columns.iter().skip(1) {
        if col.size == 0.0 {
            continue;
        }
        b.move_to(left + col.at, under)
            .line_to(left + col.at, bottom);
    }
    let d = b.done();
    let pick = |n: &str| get_attr(outline, n).cloned().unwrap_or(Attr::None);
    w.outline(
        OutlineRole::Divider,
        OutlineTag::Path,
        &[
            ("class", Attr::Str("divider")),
            ("d", Attr::Str(&d)),
            ("fill", Attr::Str("none")),
            ("stroke", pick("stroke")),
            ("stroke-width", pick("stroke-width")),
            ("stroke-dasharray", pick("stroke-dasharray")),
            ("stroke-opacity", pick("stroke-opacity")),
            ("opacity", pick("opacity")),
        ],
    );
}
