//! The architecture render: `src/render/{render,edges,assets,paint}.ts`. Edges, then services
//! and junctions, then groups (drawn last with no fill), in v12's classes. Outlines are plain
//! leaves: v12 never sketched architecture.

use super::builtins::{ART_SIZE, BUILTINS, BUILTIN_PACK};
use super::layout::{layout, ArchitectureLayout, NodeView, Sizes};
use super::{read_label, ArchitectureModel, Edge, Side};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::layout::types::{LayoutModelEdge, LayoutModelNode, Point, Side as LSide};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::path::{rotate, scale, translate, PathBuilder};
use crate::v13::core::svg::writer::{Attr, SvgWriter};
use crate::v13::core::text::label::{layout_label, LabelOptions, MeasuredLabel};
use crate::v13::core::text::FontKey;
use crate::v13::shared::svg::document::{open_svg_root, RootOptions};
use crate::v13::shared::text::truncate_line_with_ellipsis;

/// `Paints`.
struct Paints {
    edge: String,
    edge_width: String,
    arrow: String,
    border: String,
    border_width: String,
    dash: String,
    text: String,
}

/// An axis-aligned box.
#[derive(Clone, Copy)]
struct Extent {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

/// `PlacedLabel`.
struct PlacedLabel {
    bx: MeasuredLabel,
    at: Point,
    angle: f64,
    about: Point,
    extent: Extent,
}

/// `EdgeScene`.
struct EdgeScene {
    points: Vec<Point>,
    heads: Vec<Vec<f64>>,
    label: Option<PlacedLabel>,
}

fn side_of(s: LSide) -> Side {
    match s {
        LSide::Left => Side::L,
        LSide::Right => Side::R,
        LSide::Top => Side::T,
        LSide::Bottom => Side::B,
    }
}

/// `arrowhead`.
fn arrowhead(side: Side, end: Point, size: f64, tip: f64) -> Vec<f64> {
    let h = size / 2.0;
    let (x, y, pts) = match side {
        Side::L => (
            end.x - size + tip,
            end.y - h,
            [size, h, 0.0, size, 0.0, 0.0],
        ),
        Side::R => (end.x - tip, end.y - h, [0.0, h, size, 0.0, size, size]),
        Side::T => (
            end.x - h,
            end.y - size + tip,
            [0.0, 0.0, size, 0.0, h, size],
        ),
        Side::B => (end.x - h, end.y - tip, [h, 0.0, size, size, 0.0, size]),
    };
    pts.iter()
        .enumerate()
        .map(|(i, v)| v + if i % 2 == 0 { x } else { y })
        .collect()
}

/// `endPoint`: `p` run on along its side's axis to where v12 ended the edge.
fn end_point(
    p: Point,
    side: Side,
    group: bool,
    end: Option<(&LayoutModelNode, bool)>,
    sizes: &Sizes,
) -> Point {
    let Some((b, junction)) = end else { return p };
    if group {
        return p;
    }
    if junction {
        return if side.horizontal() {
            Point { x: b.x, y: p.y }
        } else {
            Point { x: p.x, y: b.y }
        };
    }
    if side.horizontal() && b.width > sizes.icon_size {
        let half = sizes.icon_size / 2.0;
        return Point {
            x: if side == Side::L {
                b.x - half
            } else {
                b.x + half
            },
            y: p.y,
        };
    }
    p
}

/// `corners`.
fn corners(points: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for &p in points {
        if let Some(last) = out.last() {
            if last.x == p.x && last.y == p.y {
                continue;
            }
        }
        let n = out.len();
        if n >= 2 {
            let (before, last) = (out[n - 2], out[n - 1]);
            if (before.x == last.x && last.x == p.x) || (before.y == last.y && last.y == p.y) {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

fn distance(a: Point, b: Point) -> f64 {
    crate::fdlibm::hypot(b.x - a.x, b.y - a.y)
}

/// `turnedExtent`.
fn turned_extent(at: Point, width: f64, height: f64, angle: f64) -> Extent {
    let r = (angle * std::f64::consts::PI) / 180.0;
    let c = crate::fdlibm::cos(r).abs();
    let s = crate::fdlibm::sin(r).abs();
    let hw = (width * c + height * s) / 2.0;
    let hh = (width * s + height * c) / 2.0;
    Extent {
        x0: at.x - hw,
        y0: at.y - hh,
        x1: at.x + hw,
        y1: at.y + hh,
    }
}

/// `bendFactors`.
fn bend_factors(lhs: Side, rhs: Side) -> (f64, f64) {
    let has = |s: Side| lhs == s || rhs == s;
    if has(Side::L) {
        if has(Side::T) {
            (1.0, 1.0)
        } else {
            (1.0, -1.0)
        }
    } else if has(Side::B) {
        (-1.0, -1.0)
    } else {
        (-1.0, 1.0)
    }
}

/// `middleOf`: the point halfway along `points`.
fn middle_of(points: &[Point]) -> Point {
    let mut total = 0.0;
    for i in 1..points.len() {
        total += distance(points[i - 1], points[i]);
    }
    let half = total / 2.0;
    let mut walked = 0.0;
    for i in 1..points.len() {
        let (a, b) = (points[i - 1], points[i]);
        let step = distance(a, b);
        if walked + step >= half && step > 0.0 {
            let t = (half - walked) / step;
            return Point {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
            };
        }
        walked += step;
    }
    points[0]
}

struct Scene<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    laid: &'a ArchitectureLayout,
}

impl Scene<'_, '_> {
    /// `placeLabel`.
    fn place_label(
        &self,
        edge: &Edge,
        route: &LayoutModelEdge,
        measured: &MeasuredLabel,
        lhs: Side,
        rhs: Side,
        points: &[Point],
    ) -> Option<PlacedLabel> {
        let raw = &route.points;
        let bends = points.len() as isize - 2;
        if bends > 1 {
            let at = route.label.unwrap_or_else(|| middle_of(points));
            return Some(PlacedLabel {
                bx: measured.clone(),
                at,
                angle: 0.0,
                about: at,
                extent: turned_extent(at, measured.width, measured.height, 0.0),
            });
        }
        let start = points[0];
        let end = points[points.len() - 1];
        let mid = if bends == 1 {
            points[1]
        } else {
            route.label.unwrap_or(Point {
                x: (raw[0].x + raw[raw.len() - 1].x) / 2.0,
                y: (raw[0].y + raw[raw.len() - 1].y) / 2.0,
            })
        };
        let dx = (start.x - end.x).abs();
        let dy = (start.y - end.y).abs();
        let xy = lhs.horizontal() != rhs.horizontal();
        let wrap = if xy {
            dx / 2.0
        } else if lhs.horizontal() {
            dx
        } else {
            dy / 1.5
        };
        let (text, markdown) = edge.title.as_ref()?;
        let source = read_label(text, *markdown, self.laid.always);
        let font = &self.laid.font;
        let bx = layout_label(
            &source.text,
            font,
            if wrap > 0.0 { wrap } else { f64::INFINITY },
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                inline: Some(&self.ctx.inline),
                ..LabelOptions::default()
            },
        );
        if bx.lines.is_empty() {
            return None;
        }
        if xy {
            let (fx, fy) = bend_factors(lhs, rhs);
            let angle = -fx * fy * 45.0;
            let side = (bx.width + bx.height) / std::f64::consts::SQRT_2;
            let at = Point {
                x: mid.x + (fx * side) / 2.0,
                y: mid.y + (fy * side) / 2.0,
            };
            let extent = turned_extent(at, bx.width, bx.height, angle);
            return Some(PlacedLabel {
                bx,
                at,
                angle,
                about: at,
                extent,
            });
        }
        let drop = font.size + (bx.height - bx.line_height) / 2.0;
        let at = Point {
            x: mid.x,
            y: mid.y + drop,
        };
        if lhs.horizontal() {
            let extent = turned_extent(at, bx.width, bx.height, 0.0);
            return Some(PlacedLabel {
                bx,
                at,
                angle: 0.0,
                about: mid,
                extent,
            });
        }
        let centre = Point {
            x: mid.x + drop,
            y: mid.y,
        };
        let extent = turned_extent(centre, bx.width, bx.height, -90.0);
        Some(PlacedLabel {
            bx,
            at,
            angle: -90.0,
            about: mid,
            extent,
        })
    }

    /// `edgeScene`.
    fn edge_scene(
        &self,
        edge: &Edge,
        route: &LayoutModelEdge,
        label: Option<&MeasuredLabel>,
    ) -> EdgeScene {
        let sizes = &self.laid.sizes;
        let model = &self.laid.model;
        let end_of = |id: &str| {
            model.nodes.get(id).map(|b| {
                let junction = self.laid.nodes.iter().any(|n| n.junction && n.id == id);
                (b, junction)
            })
        };
        let raw = &route.points;
        let (lhs, rhs) = (side_of(route.ports.0), side_of(route.ports.1));
        let p0 = Point {
            x: raw[0].x,
            y: raw[0].y,
        };
        let pn = Point {
            x: raw[raw.len() - 1].x,
            y: raw[raw.len() - 1].y,
        };
        let start = end_point(p0, lhs, edge.lhs_group, end_of(&edge.lhs_id), sizes);
        let end = end_point(pn, rhs, edge.rhs_group, end_of(&edge.rhs_id), sizes);
        let mut all = Vec::with_capacity(raw.len());
        all.push(start);
        for p in &raw[1..raw.len() - 1] {
            all.push(Point { x: p.x, y: p.y });
        }
        all.push(end);
        let points = corners(&all);
        let line = if points.len() > 1 {
            points
        } else {
            vec![start, end]
        };
        // `headSizes`.
        let n = line.len();
        let first = distance(line[0], line[1]);
        let last = distance(line[n - 2], line[n - 1]);
        let shared = n == 2 && edge.lhs_into && edge.rhs_into;
        let fit = |leg: f64| {
            js_max(
                0.0,
                js_min(
                    sizes.arrow,
                    (if shared { leg / 2.0 } else { leg }) + sizes.arrow_tip,
                ),
            )
        };
        let mut heads = Vec::new();
        if edge.lhs_into {
            heads.push(arrowhead(lhs, start, fit(first), sizes.arrow_tip));
        }
        if edge.rhs_into {
            heads.push(arrowhead(rhs, end, fit(last), sizes.arrow_tip));
        }
        let placed = label.and_then(|l| self.place_label(edge, route, l, lhs, rhs, &line));
        EdgeScene {
            points: line,
            heads,
            label: placed,
        }
    }
}

/// `drawArt`: an icon's `g`, moved to `at` and scaled from v12's 80 px square to `size`.
fn draw_art(w: &mut SvgWriter, inner: &'static str, size: f64, at: (f64, f64)) {
    let k = size / ART_SIZE;
    let mut parts = Vec::new();
    if at.0 != 0.0 || at.1 != 0.0 {
        parts.push(translate(at.0, at.1));
    }
    if k != 1.0 {
        parts.push(scale(k, k));
    }
    if parts.is_empty() {
        w.open("g", &[]);
    } else {
        w.open("g", &[("transform", Attr::Owned(parts.join(" ")))]);
    }
    w.markup(inner);
    w.close();
}

fn builtin(name: &str) -> Option<&'static str> {
    let bare = name
        .strip_prefix(BUILTIN_PACK)
        .and_then(|r| r.strip_prefix(':'))
        .unwrap_or(name);
    BUILTINS.iter().find(|(n, _)| *n == bare).map(|(_, m)| *m)
}

fn named(name: &str) -> &'static str {
    builtin(name).unwrap_or("")
}

/// `drawIcon`: a built-in icon, else v12's `?` square (no icon pack is registered).
fn draw_icon(w: &mut SvgWriter, name: &str, size: f64, at: (f64, f64)) {
    let art = builtin(name).unwrap_or_else(|| named("unknown"));
    draw_art(w, art, size, at);
}

/// `fitTextIcon`: the text icon in the icon square, the lines that fit, the last one cut.
fn fit_text_icon(
    text: &str,
    markdown: bool,
    sizes: &Sizes,
    font: &FontKey,
    ctx: &RenderContext<'_>,
    always: bool,
) -> Option<MeasuredLabel> {
    let room = sizes.icon_size - 2.0 * sizes.icon_text_margin;
    if room.is_nan() || room <= 0.0 {
        return None;
    }
    let source = read_label(text, markdown, always);
    let label = layout_label(
        &source.text,
        font,
        room,
        &ctx.measurer,
        LabelOptions {
            markup: source.markup,
            inline: Some(&ctx.inline),
            ..LabelOptions::default()
        },
    );
    // `lineBottoms`.
    let bottoms: Vec<f64> = (0..label.lines.len())
        .map(|i| match &label.baselines {
            None => (i + 1) as f64 * label.line_height,
            Some(b) => b[i] + (label.line_height - label.baseline),
        })
        .collect();
    let mut most = 0;
    while most < bottoms.len() && bottoms[most] <= room {
        most += 1;
    }
    if most < 1 {
        return None;
    }
    let cut = label.lines.len() > most;
    if !cut && label.width <= room {
        return Some(label);
    }
    let mut lines = Vec::with_capacity(most);
    let mut widths = Vec::with_capacity(most);
    let mut indents = Vec::with_capacity(most);
    for i in 0..most {
        let mut runs = label.lines[i].clone();
        let mut width = label.widths[i];
        if width > room || (cut && i == most - 1) {
            (runs, width) = truncate_line_with_ellipsis(&runs, room, font, &ctx.measurer, false);
        }
        lines.push(runs);
        widths.push(width);
        indents.push(label.indents.get(i).copied().unwrap_or(0.0));
    }
    let width = widths.iter().fold(0.0, |m: f64, &w| js_max(m, w));
    Some(MeasuredLabel {
        lines,
        widths,
        indents,
        width,
        height: bottoms[most - 1],
        baselines: label.baselines.as_ref().map(|b| b[..most].to_vec()),
        ..label
    })
}

/// A label in v12's `architecture-service-label` group.
#[allow(clippy::too_many_arguments)]
fn draw_label(
    w: &mut SvgWriter,
    paint: &Paints,
    owner: &str,
    bx: &MeasuredLabel,
    left: bool,
    x: f64,
    y: f64,
    turn: Option<(f64, Point)>,
) {
    let transform = turn
        .filter(|(a, _)| *a != 0.0)
        .map(|(a, about)| rotate(a, Some((about.x, about.y))));
    w.open(
        "g",
        &[
            ("class", "architecture-service-label".into()),
            ("data-id", Attr::Str(owner)),
            ("transform", transform.into()),
        ],
    );
    w.label_with(bx, left, x, y, &[("fill", Attr::Str(&paint.text))]);
    w.close();
}

/// `renderArchitecture`.
pub(crate) fn render(model: &ArchitectureModel, ctx: &RenderContext<'_>) -> String {
    let laid = layout(model, ctx);
    let mut w = ctx.writer("architecture");
    let sizes = &laid.sizes;
    let theme = &ctx.theme;
    let paint = Paints {
        edge: theme.color("archEdgeColor"),
        edge_width: theme.length("archEdgeWidth"),
        arrow: theme.color("archEdgeArrowColor"),
        border: theme.color("archGroupBorderColor"),
        border_width: theme.length("archGroupBorderWidth"),
        dash: crate::v13::core::layout::js_number(sizes.group_dash),
        text: theme.color("textColor"),
    };
    let scene = Scene { ctx, laid: &laid };
    // `planEdges`.
    let edges: Vec<Option<EdgeScene>> = laid
        .edges
        .iter()
        .map(|v| {
            let edge = &model.edges[v.index];
            let route = laid.model.edges.get(&v.id)?;
            if route.points.len() < 2 {
                return None;
            }
            Some(scene.edge_scene(edge, route, v.label.as_ref()))
        })
        .collect();
    // `boundsOf`.
    let (mut x0, mut y0, mut x1, mut y1) = (0.0, 0.0, laid.model.width, laid.model.height);
    let mut take = |x: f64, y: f64| {
        x0 = js_min(x0, x);
        y0 = js_min(y0, y);
        x1 = js_max(x1, x);
        y1 = js_max(y1, y);
    };
    for e in edges.iter().flatten() {
        for head in &e.heads {
            for p in head.chunks(2) {
                if let [x, y] = p {
                    take(*x, *y);
                }
            }
        }
        if let Some(l) = &e.label {
            take(l.extent.x0, l.extent.y0);
            take(l.extent.x1, l.extent.y1);
        }
    }
    let (x0, y0, x1, y1) = (x0.floor(), y0.floor(), x1.ceil(), y1.ceil());
    let font = theme.font("fontFamily");
    let font_size = theme.length("fontSize");
    let attrs = [
        ("font-family", Attr::Str(&font)),
        ("font-size", Attr::Str(&font_size)),
    ];
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "architecture",
            role_description: None,
            view_box: [x0, y0, js_max(1.0, x1 - x0), js_max(1.0, y1 - y0)],
            max_width: ctx.config.at("architecture.useMaxWidth") != Some(&Value::Bool(false)),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &attrs,
        },
    );
    // `drawEdges`.
    w.open("g", &[("class", "architecture-edges".into())]);
    for (v, e) in laid.edges.iter().zip(&edges) {
        let ast = &model.edges[v.index].ast;
        w.open("g", &[]);
        let Some(e) = e else {
            w.leaf(
                "path",
                &[
                    ("class", "edge".into()),
                    ("data-id", Attr::Str(ast)),
                    ("data-ast", Attr::Str(ast)),
                ],
            );
            w.close();
            continue;
        };
        let mut d = PathBuilder::new();
        for (k, p) in e.points.iter().enumerate() {
            if k == 0 {
                d.move_to(p.x, p.y);
            } else {
                d.line_to(p.x, p.y);
            }
        }
        w.plain_edge(&[
            ("class", "edge".into()),
            ("data-id", Attr::Str(ast)),
            ("data-ast", Attr::Str(ast)),
            ("d", Attr::Owned(d.done())),
            ("fill", "none".into()),
            ("stroke", Attr::Str(&paint.edge)),
            ("stroke-width", Attr::Str(&paint.edge_width)),
        ]);
        for head in &e.heads {
            w.leaf(
                "polygon",
                &[
                    ("class", "arrow".into()),
                    ("data-id", Attr::Str(ast)),
                    ("points", Attr::Points(head.clone())),
                    ("fill", Attr::Str(&paint.arrow)),
                ],
            );
        }
        if let Some(l) = &e.label {
            draw_label(
                &mut w,
                &paint,
                ast,
                &l.bx,
                l.bx.left,
                l.at.x,
                l.at.y,
                Some((l.angle, l.about)),
            );
        }
        w.close();
    }
    w.close();
    // `drawNodes`.
    w.open("g", &[("class", "architecture-services".into())]);
    for v in laid.nodes.iter().filter(|v| !v.junction) {
        draw_service(&mut w, ctx, model, &laid, &paint, v);
    }
    for v in laid.nodes.iter().filter(|v| v.junction) {
        let Some(b) = laid.model.nodes.get(&v.id) else {
            continue;
        };
        let j = &model.junctions[v.index];
        let size = sizes.icon_size;
        w.open(
            "g",
            &[
                ("class", "architecture-junction".into()),
                ("data-id", Attr::Str(&j.ast)),
                ("data-ast", Attr::Str(&j.ast)),
                (
                    "transform",
                    Attr::Owned(translate(b.x - size / 2.0, b.y - size / 2.0)),
                ),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("width", size.into()),
                ("height", size.into()),
                ("fill-opacity", 0.into()),
            ],
        );
        w.close();
    }
    w.close();
    // `drawGroups`.
    w.open("g", &[("class", "architecture-groups".into())]);
    for v in &laid.groups {
        let Some(b) = laid.model.groups.get(&v.id) else {
            continue;
        };
        let group = &model.groups[v.index];
        w.open(
            "g",
            &[
                ("class", "architecture-group".into()),
                ("data-id", Attr::Str(&group.ast)),
                ("data-ast", Attr::Str(&group.ast)),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("class", "node-bkg".into()),
                ("x", (b.x - b.width / 2.0).into()),
                ("y", (b.y - b.height / 2.0).into()),
                ("width", b.width.into()),
                ("height", b.height.into()),
                ("fill", "none".into()),
                ("stroke", Attr::Str(&paint.border)),
                ("stroke-width", Attr::Str(&paint.border_width)),
                ("stroke-dasharray", Attr::Str(&paint.dash)),
            ],
        );
        if let Some(title) = &v.title {
            let left = b.title.x - title.width / 2.0;
            let middle = b.title.y;
            let icon = if group.icon.is_some() {
                sizes.group_icon
            } else {
                0.0
            };
            if let Some(name) = &group.icon {
                draw_icon(&mut w, name, icon, (left, middle - icon / 2.0));
            }
            if let Some(label) = &v.label {
                let x = left + icon + sizes.group_label_gap;
                draw_label(
                    &mut w,
                    &paint,
                    &group.ast,
                    label,
                    true,
                    x + label.width / 2.0,
                    middle,
                    None,
                );
            }
        }
        w.close();
    }
    w.close();
    w.close();
    w.finish()
}

/// `drawService`.
fn draw_service(
    w: &mut SvgWriter,
    ctx: &RenderContext<'_>,
    model: &ArchitectureModel,
    laid: &ArchitectureLayout,
    paint: &Paints,
    v: &NodeView,
) {
    let Some(b) = laid.model.nodes.get(&v.id) else {
        return;
    };
    let sizes = &laid.sizes;
    let service = &model.services[v.index];
    let size = sizes.icon_size;
    w.open(
        "g",
        &[
            ("class", "architecture-service".into()),
            ("data-id", Attr::Str(&service.ast)),
            ("data-ast", Attr::Str(&service.ast)),
            (
                "transform",
                Attr::Owned(translate(b.x - size / 2.0, b.y - b.height / 2.0)),
            ),
        ],
    );
    if let Some(label) = &v.label {
        draw_label(
            w,
            paint,
            &service.ast,
            label,
            label.left,
            sizes.label_at.0,
            sizes.label_at.1 + label.height / 2.0,
            None,
        );
    }
    if let Some(icon) = &service.icon {
        draw_icon(w, icon, size, (0.0, 0.0));
    } else if let Some((text, markdown)) = &service.icon_text {
        let fitted = fit_text_icon(text, *markdown, sizes, &laid.font, ctx, laid.always);
        draw_art(w, named("blank"), size, (0.0, 0.0));
        if let Some(label) = fitted {
            w.label(
                &label,
                size / 2.0,
                size / 2.0,
                &[("class", "node-icon-text".into()), ("fill", "#fff".into())],
            );
        }
    } else {
        let r = sizes.service_corner;
        let mut d = PathBuilder::new();
        d.move_to(0.0, size)
            .line_to(0.0, r)
            .quad_to(0.0, 0.0, r, 0.0)
            .line_to(size - r, 0.0)
            .quad_to(size, 0.0, size, r)
            .line_to(size, size)
            .close();
        w.leaf(
            "path",
            &[
                ("class", "node-bkg".into()),
                ("d", Attr::Owned(d.done())),
                ("fill", "none".into()),
                ("stroke", Attr::Str(&paint.border)),
                ("stroke-width", Attr::Str(&paint.border_width)),
                ("stroke-dasharray", Attr::Str(&paint.dash)),
            ],
        );
    }
    w.close();
}
