//! Draws a laid-out sankey diagram. Ports `src/render/{render,paint}.ts` of
//! `@mermaid-js/diagram-sankey`, with the writer's user-space gradients (`linearGradient`
//! of `core/src/svg/writer.ts`, D391).

use std::collections::HashMap;

use super::layout::{layout, Label, LinkPaint, FONT_SIZE, OUTLINE_WIDTH};
use super::SankeyModel;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::{esc_attr, num};
use crate::v13::core::svg::style::{hash36, style_scope};
use crate::v13::core::svg::{translate, Attr, PathBuilder, SvgWriter};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

/// The render's user-space gradients (`UserGradients`).
struct Gradients {
    scope: String,
    ids: HashMap<String, String>,
    taken: std::collections::HashSet<String>,
    markup: String,
}

impl Gradients {
    fn reference(&mut self, x1: f64, x2: f64, from: &str, to: &str) -> String {
        let ends = format!(" x1=\"{}\" y1=\"0\" x2=\"{}\" y2=\"0\"", num(x1), num(x2));
        let key = format!("{ends}{from} {to}");
        if let Some(id) = self.ids.get(&key) {
            return format!("url(#{id})");
        }
        let mut k = key.clone();
        let mut id;
        loop {
            id = format!("{}-g-{}", self.scope, hash36(&k));
            if !self.taken.contains(&id) {
                break;
            }
            k.push(' ');
        }
        self.ids.insert(key, id.clone());
        self.taken.insert(id.clone());
        self.markup.push_str(&format!(
            "<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\"{ends}><stop offset=\"0\" stop-color=\"{}\"/><stop offset=\"1\" stop-color=\"{}\"/></linearGradient>",
            esc_attr(from),
            esc_attr(to)
        ));
        format!("url(#{id})")
    }
}

/// `layoutSankey`, then `renderSankey`.
pub(crate) fn render(model: &SankeyModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let text = ctx.theme.color("textColor");
    let halo = l.outlined.then(|| ctx.theme.color("mainBkg"));
    let mut w = SvgWriter::new();
    let font = ctx.theme.font("fontFamily");
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "sankey",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: l.use_max_width,
            title: model.title.as_deref().unwrap_or(""),
            desc: "",
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    w.open("g", &[("class", "nodes".into())]);
    for (n, node) in l.nodes.iter().zip(&model.nodes) {
        w.open(
            "g",
            &[
                ("class", "node".into()),
                ("data-id", node.ast.as_str().into()),
                ("data-ast", node.ast.as_str().into()),
                ("transform", translate(n.x0, n.y0).into()),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("width", (n.x1 - n.x0).into()),
                ("height", (n.y1 - n.y0).into()),
                ("fill", n.fill.as_str().into()),
            ],
        );
        w.close();
    }
    w.close();
    w.open(
        "g",
        &[
            ("class", "node-labels".into()),
            ("font-size", FONT_SIZE.into()),
            ("fill", text.as_str().into()),
        ],
    );
    if let Some(halo) = &halo {
        let attrs: [(&str, Attr<'_>); 4] = [
            ("class", "sankey-label-bg".into()),
            ("stroke", halo.as_str().into()),
            ("stroke-width", OUTLINE_WIDTH.into()),
            ("stroke-linejoin", "round".into()),
        ];
        for (n, node) in l.nodes.iter().zip(&model.nodes) {
            draw_label(&mut w, &node.ast, &n.label, &attrs);
        }
        for (n, node) in l.nodes.iter().zip(&model.nodes) {
            draw_label(
                &mut w,
                &node.ast,
                &n.label,
                &[("class", "sankey-label-fg".into())],
            );
        }
    } else {
        for (n, node) in l.nodes.iter().zip(&model.nodes) {
            draw_label(&mut w, &node.ast, &n.label, &[]);
        }
    }
    w.close();
    let mut gradients: Option<Gradients> = None;
    w.open(
        "g",
        &[
            ("class", "links".into()),
            ("fill", "none".into()),
            ("stroke-opacity", 0.5.into()),
        ],
    );
    for (link, m) in l.links.iter().zip(&model.links) {
        w.open(
            "g",
            &[
                ("class", "link".into()),
                ("data-id", m.ast.as_str().into()),
                ("data-ast", m.ast.as_str().into()),
                ("style", "mix-blend-mode:multiply".into()),
            ],
        );
        let d = PathBuilder::new()
            .move_to(link.from.0, link.from.1)
            .curve_to(
                link.mx,
                link.from.1,
                link.mx,
                link.to.1,
                link.to.0,
                link.to.1,
            )
            .done();
        let from = l.nodes[link.source].fill.as_str();
        let to = l.nodes[link.target].fill.as_str();
        let stroke = match &l.link_color {
            LinkPaint::Source => from.to_string(),
            LinkPaint::Target => to.to_string(),
            LinkPaint::Colour(c) => c.clone(),
            LinkPaint::Gradient => gradients
                .get_or_insert_with(|| Gradients {
                    scope: style_scope(ctx.id_prefix),
                    ids: HashMap::new(),
                    taken: Default::default(),
                    markup: String::new(),
                })
                .reference(link.from.0, link.to.0, from, to),
        };
        w.leaf(
            "path",
            &[
                ("d", d.into()),
                ("stroke", stroke.as_str().into()),
                ("stroke-width", link.stroke_width.into()),
            ],
        );
        w.close();
    }
    w.close();
    w.close();
    let svg = w.finish();
    match gradients {
        Some(g) => {
            let end = svg.find('>').map_or(0, |e| e + 1);
            let mut out = String::with_capacity(svg.len() + g.markup.len() + 13);
            out.push_str(&svg[..end]);
            out.push_str("<defs>");
            out.push_str(&g.markup);
            out.push_str("</defs>");
            out.push_str(&svg[end..]);
            out
        }
        None => svg,
    }
}

/// `drawLabel`.
fn draw_label(w: &mut SvgWriter, ast: &str, label: &Label, attrs: &[(&str, Attr<'_>)]) {
    let mut a: Vec<(&str, Attr<'_>)> = attrs.to_vec();
    a.push(("data-id", ast.into()));
    match &label.line {
        None => {
            let b = label.bx;
            w.label_with(
                &label.text,
                true,
                b.x + b.width / 2.0,
                b.y + label.text.height / 2.0,
                &a,
            );
        }
        Some(line) => {
            a.push(("x", label.x.into()));
            a.push(("y", label.y.into()));
            a.push(("dy", label.dy.into()));
            a.push((
                "text-anchor",
                if label.end { "end" } else { "start" }.into(),
            ));
            w.open("text", &a);
            w.text(line);
            w.close();
        }
    }
}
