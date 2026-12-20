//! The mindmap render: `src/render/{render,paint,shapes,edges,assets}.ts`. Edges under nodes,
//! each node one `g.mindmap-node` with its outline, the rule under a plain node, the icon (the
//! reference as written: no icon pack is registered) and the label. Coordinates are absolute.

use super::layout::{layout, root_font_weight, NodeView, FONT_WEIGHT_NORMAL};
use super::{MindmapModel, Shape};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::layout::types::{LayoutModelEdge, RoutePoint, Side};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::svg::path::PathBuilder;
use crate::v13::core::svg::writer::{Attr, OutlineRole, OutlineTag, SvgWriter};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

/// v12 `MAX_SECTIONS`: slot 0 is the root's, sections take 1–11.
const SLOTS: usize = 12;
const RULE_WIDTH: f64 = 3.0;
const EDGE_WIDTH: f64 = 3.0;
const LAST_DEPTH: usize = SLOTS - 2;
/// v12 `defaultMindmapNode.ts`: the plain node's corner.
const PLAIN_CORNER: f64 = 5.0;

/// `NodePaint`.
#[derive(Clone)]
struct NodePaint {
    fill: String,
    stroke: Option<String>,
    stroke_width: Option<String>,
    filter: Option<String>,
    text: String,
    rule: Option<String>,
    font_weight: Option<String>,
}

/// `Paints`.
struct Paints {
    nodes: Vec<Option<NodePaint>>,
    edges: Vec<String>,
    outlined: bool,
    radius: f64,
}

/// `edgeWidth`.
fn edge_width(outlined: bool, depth: usize) -> f64 {
    if depth > LAST_DEPTH {
        return EDGE_WIDTH;
    }
    let d = depth as f64;
    let w = if outlined {
        js_max(10.0 - 2.0 * d, 2.0)
    } else {
        14.0 - 3.0 * d
    };
    if w > 0.0 {
        w
    } else {
        EDGE_WIDTH
    }
}

/// The palette slot of the root (`None`) or a section.
fn slot_of(section: Option<usize>) -> usize {
    section.map_or(0, |s| ((s % (SLOTS - 1)) + 1) % SLOTS)
}

/// The theme reads of one render (`paints`), in TypeScript order.
struct Reader<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    refs: Vec<(String, String)>,
    lists: Vec<(&'static str, Vec<String>)>,
}

impl Reader<'_, '_> {
    fn named(&mut self, name: &str) -> String {
        if let Some((_, r)) = self.refs.iter().find(|(n, _)| n == name) {
            return r.clone();
        }
        let r = self.ctx.theme.color(name);
        self.refs.push((name.to_string(), r.clone()));
        r
    }

    fn slot(&mut self, name: &'static str, k: usize, fallback: &str) -> String {
        let i = match self.lists.iter().position(|(n, _)| *n == name) {
            Some(i) => i,
            None => {
                self.lists.push((name, self.ctx.theme.palette(name)));
                self.lists.len() - 1
            }
        };
        let list = &self.lists[i].1;
        if list.is_empty() {
            self.named(fallback)
        } else {
            list[k % list.len()].clone()
        }
    }
}

fn paints(ctx: &RenderContext<'_>, sections: &[Option<usize>]) -> Paints {
    let theme = &ctx.theme;
    let flag = |name: &str| theme.value(name) == "true";
    let rounded = flag("mindmapRoundedNodes");
    let outlined = flag("mindmapOutlinedNodes");
    let border_edges = outlined && flag("mindmapBorderEdges");
    let gradient = theme.gradient().is_some();
    let mono = outlined && rounded && theme.palette("borderColorArray").is_empty();
    let tinted = outlined && rounded && !mono && !gradient && flag("mindmapTintedNodes");
    let root_weight =
        (root_font_weight(ctx) != FONT_WEIGHT_NORMAL).then(|| theme.font("mindmapRootFontWeight"));
    let mut r = Reader {
        ctx,
        refs: Vec::new(),
        lists: Vec::new(),
    };
    let outline = (outlined && gradient).then(|| theme.outline("nodeBorder"));
    let stroke_width = outlined.then(|| theme.length("strokeWidth"));
    let filter =
        (outlined && theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    let node_of = |r: &mut Reader<'_, '_>, k: usize| -> NodePaint {
        let rule = if gradient {
            None
        } else {
            Some(r.slot("cScaleInv", k, "nodeBorder"))
        };
        let font_weight = if k == 0 { root_weight.clone() } else { None };
        if !outlined {
            let fill = if k == 0 {
                r.slot("git", 0, "mainBkg")
            } else {
                r.slot("cScale", k, "mainBkg")
            };
            let text = if k == 0 {
                r.slot("gitBranchLabel", 0, "nodeBorder")
            } else {
                r.slot("cScaleLabel", k, "nodeBorder")
            };
            return NodePaint {
                fill,
                stroke: None,
                stroke_width: None,
                filter: None,
                text,
                rule,
                font_weight,
            };
        }
        if tinted {
            let fill = r.named(&if k == 0 {
                "mainBkg".to_string()
            } else {
                format!("mindmapSectionFill{k}")
            });
            let stroke = r.named(&if k == 0 {
                "lineColor".to_string()
            } else {
                format!("mindmapSectionBorder{k}")
            });
            let sw = if k == 0 {
                Some(theme.length("mindmapRootStrokeWidth"))
            } else {
                stroke_width.clone()
            };
            let text = r.named("textColor");
            return NodePaint {
                fill,
                stroke: Some(stroke),
                stroke_width: sw,
                filter: filter.clone(),
                text,
                rule,
                font_weight,
            };
        }
        let plain = if k == 0 { rounded } else { mono };
        let fill = if gradient || plain {
            r.named("mainBkg")
        } else if k == 0 {
            r.slot("git", 0, "mainBkg")
        } else {
            r.slot("cScale", k, "mainBkg")
        };
        let stroke = match &outline {
            Some(o) => o.clone(),
            None if mono => r.named("nodeBorder"),
            None => r.slot("cScale", k, "mainBkg"),
        };
        let text = if plain {
            r.named("nodeBorder")
        } else {
            r.slot("cScaleLabel", k, "nodeBorder")
        };
        NodePaint {
            fill,
            stroke: Some(stroke),
            stroke_width: stroke_width.clone(),
            filter: filter.clone(),
            text,
            rule,
            font_weight,
        }
    };
    let used: Vec<usize> = sections.iter().map(|&s| slot_of(s)).collect();
    let mut nodes = Vec::with_capacity(SLOTS);
    for k in 0..SLOTS {
        nodes.push((!tinted || k == 0 || used.contains(&k)).then(|| node_of(&mut r, k)));
    }
    let mut edges = Vec::with_capacity(SLOTS);
    for k in 0..SLOTS {
        edges.push(if tinted {
            r.named("lineColor")
        } else if border_edges {
            r.named("nodeBorder")
        } else {
            r.slot("cScale", k, "mainBkg")
        });
    }
    Paints {
        nodes,
        edges,
        outlined,
        radius: theme.number("radius"),
    }
}

/// d3 `curveBasis` through `pts` (three or more).
fn basis(p: &mut PathBuilder, pts: &[RoutePoint]) {
    let (a, b) = (pts[0], pts[1]);
    p.move_to(a.x, a.y)
        .line_to((5.0 * a.x + b.x) / 6.0, (5.0 * a.y + b.y) / 6.0);
    for i in 2..=pts.len() {
        let p0 = pts[i - 2];
        let p1 = pts[i - 1];
        let p2 = pts[i.min(pts.len() - 1)];
        p.curve_to(
            (2.0 * p0.x + p1.x) / 3.0,
            (2.0 * p0.y + p1.y) / 3.0,
            (p0.x + 2.0 * p1.x) / 3.0,
            (p0.y + 2.0 * p1.y) / 3.0,
            (p0.x + 4.0 * p1.x + p2.x) / 6.0,
            (p0.y + 4.0 * p1.y + p2.y) / 6.0,
        );
    }
    let last = pts[pts.len() - 1];
    p.line_to(last.x, last.y);
}

/// `edgePath`.
fn edge_path(route: &LayoutModelEdge) -> String {
    let pts = &route.points;
    // The curve the engine asks for (grid, D878) draws the route as it is.
    if let Some(curve) = route.curve {
        return crate::v13::shared::svg::route::route_path(pts, curve, 0.0, 0.0, route.radius).d;
    }
    let mut p = PathBuilder::new();
    if pts.len() > 2 {
        basis(&mut p, pts);
        return p.done();
    }
    let a = pts[0];
    let b = pts[pts.len() - 1];
    let mx = (a.x + b.x) / 2.0;
    let my = (a.y + b.y) / 2.0;
    let across = |s: Side| matches!(s, Side::Left | Side::Right);
    let (c1x, c1y) = if across(route.ports.0) {
        (mx, a.y)
    } else {
        (a.x, my)
    };
    let (c2x, c2y) = if across(route.ports.1) {
        (mx, b.y)
    } else {
        (b.x, my)
    };
    p.move_to(a.x, a.y).curve_to(c1x, c1y, c2x, c2y, b.x, b.y);
    p.done()
}

/// The plain node: rounded corners, the bottom ones square when `flat`.
fn plain_path(x0: f64, y0: f64, x1: f64, y1: f64, flat: bool) -> String {
    let r = js_max(
        0.0,
        js_min(js_min(PLAIN_CORNER, (x1 - x0) / 2.0), (y1 - y0) / 2.0),
    );
    let mut p = PathBuilder::new();
    p.move_to(x0, y1 - r)
        .line_to(x0, y0 + r)
        .quad_to(x0, y0, x0 + r, y0)
        .line_to(x1 - r, y0)
        .quad_to(x1, y0, x1, y0 + r);
    if flat {
        p.line_to(x1, y1).line_to(x0, y1);
    } else {
        p.line_to(x1, y1 - r)
            .quad_to(x1, y1, x1 - r, y1)
            .line_to(x0 + r, y1)
            .quad_to(x0, y1, x0, y1 - r);
    }
    p.close().done()
}

/// `nodeOutline`.
fn node_outline(
    w: &mut SvgWriter,
    v: &NodeView,
    x: f64,
    y: f64,
    paint: &[(&str, Attr<'_>)],
    p: &Paints,
) {
    let (_, _, width, height) = v.frame;
    let x0 = x - width / 2.0;
    let y0 = y - height / 2.0;
    let with = |head: Vec<(&'static str, Attr<'static>)>| {
        let mut a: Vec<(&str, Attr<'_>)> = head;
        a.extend(paint.iter().cloned());
        a
    };
    match v.shape {
        Shape::Circle => {
            let a = with(vec![
                ("cx", x.into()),
                ("cy", y.into()),
                ("r", (width / 2.0).into()),
            ]);
            w.outline(OutlineRole::Node, OutlineTag::Circle, &a);
        }
        Shape::Rect | Shape::Rounded => {
            let mut head = vec![
                ("x", x0.into()),
                ("y", y0.into()),
                ("width", width.into()),
                ("height", height.into()),
            ];
            if v.shape == Shape::Rounded {
                head.push(("rx", p.radius.into()));
            }
            w.outline(OutlineRole::Node, OutlineTag::Rect, &with(head));
        }
        Shape::Hexagon => {
            let m = v.point.unwrap_or(0.0);
            let x1 = x0 + width;
            let y1 = y0 + height;
            let points = vec![x0 + m, y0, x1 - m, y0, x1, y, x1 - m, y1, x0 + m, y1, x0, y];
            w.outline(
                OutlineRole::Node,
                OutlineTag::Polygon,
                &with(vec![("points", Attr::Points(points))]),
            );
        }
        Shape::Cloud | Shape::Bang => {
            let mut d = PathBuilder::new();
            if let Some(o) = &v.outline {
                d.move_to(x + o.start.0, y + o.start.1);
                for a in &o.arcs {
                    d.arc_to(a.rx, a.ry, a.rotation, a.large, a.sweep, x + a.x, y + a.y);
                }
            }
            let d = d.close().done();
            w.outline(
                OutlineRole::Node,
                OutlineTag::Path,
                &with(vec![("d", Attr::Owned(d))]),
            );
        }
        Shape::Default => {
            let d = plain_path(x0, y0, x0 + width, y0 + height, p.outlined);
            w.outline(
                OutlineRole::Node,
                OutlineTag::Path,
                &with(vec![("d", Attr::Owned(d))]),
            );
        }
    }
}

/// `cls`: each class with the characters outside `[\w-]` dropped, empty ones left out.
fn cls(names: &[String]) -> String {
    let mut out = String::new();
    for n in names {
        let c: String = n
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !c.is_empty() {
            out.push(' ');
            out.push_str(&c);
        }
    }
    out
}

/// `renderMindmap`.
pub(crate) fn render(model: &MindmapModel, ctx: &RenderContext<'_>) -> String {
    let laid = layout(model, ctx);
    let mut w = ctx.writer("mindmap");
    let sections: Vec<Option<usize>> = model.nodes.iter().map(|n| n.section).collect();
    let paint = paints(ctx, &sections);
    let font = ctx.theme.font("fontFamily");
    let font_size = ctx.theme.length("fontSize");
    let attrs = [
        ("font-family", Attr::Str(&font)),
        ("font-size", Attr::Str(&font_size)),
    ];
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "mindmap",
            role_description: None,
            view_box: bounds_view_box(0.0, 0.0, laid.model.width, laid.model.height),
            max_width: ctx.config.at("mindmap.useMaxWidth") != Some(&Value::Bool(false)),
            title: "",
            desc: "",
            attrs: &attrs,
        },
    );
    if !laid.edges.is_empty() {
        w.open("g", &[("class", "mindmap-edges".into())]);
        for e in &laid.edges {
            let Some(placed) = laid.model.edges.get(&e.id) else {
                continue;
            };
            if placed.points.len() < 2 {
                continue;
            }
            let child = &model.nodes[e.child];
            let section = child.section.unwrap_or(0);
            let parent = child.parent.map_or(0, |p| model.nodes[p].level);
            let depth = parent + 1;
            let stroke = &paint.edges[slot_of(Some(section))];
            let d = edge_path(placed);
            w.outline(
                OutlineRole::Edge,
                OutlineTag::Path,
                &[
                    ("d", Attr::Owned(d)),
                    ("fill", "none".into()),
                    (
                        "class",
                        Attr::Owned(format!("edge section-edge-{section} edge-depth-{depth}")),
                    ),
                    ("data-id", Attr::Str(&e.id)),
                    ("stroke", Attr::Str(stroke)),
                    ("stroke-width", edge_width(paint.outlined, depth).into()),
                ],
            );
        }
        w.close();
    }
    w.open("g", &[("class", "mindmap-nodes".into())]);
    for v in &laid.nodes {
        let Some(at) = laid.model.nodes.get(&v.id) else {
            continue;
        };
        draw_node(&mut w, model, &paint, v, at.x + v.frame.0, at.y + v.frame.1);
    }
    w.close();
    w.close();
    w.finish()
}

fn draw_node(
    w: &mut SvgWriter,
    model: &MindmapModel,
    paint: &Paints,
    v: &NodeView,
    x: f64,
    y: f64,
) {
    let node = &model.nodes[v.index];
    let n: isize = node.section.map_or(-1, |s| s as isize);
    let slot = slot_of(node.section);
    let p = paint.nodes[slot]
        .as_ref()
        .expect("every slot in use is painted");
    w.open(
        "g",
        &[
            (
                "class",
                Attr::Owned(format!(
                    "mindmap-node {}section-{n}{}",
                    if node.section.is_none() {
                        "section-root "
                    } else {
                        ""
                    },
                    cls(&node.classes)
                )),
            ),
            ("data-id", Attr::Str(&v.id)),
            ("data-ast", Attr::Str(&node.ast)),
        ],
    );
    let outline = [
        (
            "class",
            Attr::Owned(format!("node-bkg node-{}", v.shape.name())),
        ),
        ("fill", Attr::Str(&p.fill)),
        ("stroke", p.stroke.as_deref().into()),
        ("stroke-width", p.stroke_width.as_deref().into()),
        ("filter", p.filter.as_deref().into()),
    ];
    node_outline(w, v, x, y, &outline, paint);
    if v.shape == Shape::Default {
        if let Some(rule) = &p.rule {
            let bottom = y + v.frame.3 / 2.0;
            w.outline(
                OutlineRole::Divider,
                OutlineTag::Line,
                &[
                    ("class", Attr::Owned(format!("node-line-{n}"))),
                    ("x1", (x - v.frame.2 / 2.0).into()),
                    ("y1", bottom.into()),
                    ("x2", (x + v.frame.2 / 2.0).into()),
                    ("y2", bottom.into()),
                    ("stroke", Attr::Str(rule)),
                    ("stroke-width", RULE_WIDTH.into()),
                ],
            );
        }
    }
    if let Some(icon) = &v.icon {
        w.label(
            &icon.text,
            x + icon.at.0,
            y + icon.at.1,
            &[
                ("class", "mindmap-icon".into()),
                ("fill", Attr::Str(&p.text)),
                ("font-size", icon.size.into()),
            ],
        );
    }
    w.label(
        &v.label,
        x + v.label_at.0,
        y + v.label_at.1,
        &[
            ("class", "mindmap-node-label".into()),
            ("fill", Attr::Str(&p.text)),
            ("font-weight", p.font_weight.as_deref().into()),
        ],
    );
    w.close();
}
