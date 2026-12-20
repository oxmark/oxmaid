//! Ports `src/render/{render,paint,colour}.ts`: paints the laid-out diagram.

use std::collections::HashSet;

use super::layout::{layout, Placed, VennLayout};
use super::solver::RegionPath;
use super::{VennModel, VENN_SLOTS};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::check_style;
use crate::v13::core::svg::escape::js_number;
use crate::v13::core::svg::style::{check_color, check_css_color};
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{translate, Attr, PathBuilder, SvgWriter};
use crate::v13::core::theme::color::{
    format_color, hsl_to_rgb, luminance, parse_color, rgb_to_hsl, shift_hsl, Rgba,
};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

const CIRCLE_FILL_OPACITY: &str = "0.1";
const CIRCLE_STROKE_OPACITY: f64 = 0.95;
const LABEL_SHIFT: f64 = 30.0;
const BACKGROUND: &str = "#f4f4f4";
const DEBUG_CIRCLE_DASH: [f64; 2] = [6.0, 4.0];
const DEBUG_CELL_DASH: [f64; 2] = [4.0, 3.0];

/// One style target's checked paints (`Styled`).
#[derive(Default)]
struct Styled {
    fill: Option<String>,
    fill_opacity: Option<String>,
    stroke: Option<String>,
    color: Option<String>,
}

/// `checkStyle` of the four declarations venn reads.
fn styled(style: Option<&Vec<(String, String)>>) -> Styled {
    let Some(props) = style else {
        return Styled::default();
    };
    // The merged properties: the last written value of a key wins.
    let decls: Vec<String> = ["fill", "fill-opacity", "stroke", "color"]
        .iter()
        .filter_map(|key| {
            props
                .iter()
                .rev()
                .find(|(k, _)| k == key)
                .map(|(_, v)| format!("{key}:{v}"))
        })
        .collect();
    let checked = check_style(&decls, false);
    let get = |list: &[(&'static str, String)], name: &str| {
        list.iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.clone())
    };
    Styled {
        fill: get(&checked.shape, "fill"),
        fill_opacity: get(&checked.shape, "fill-opacity"),
        stroke: get(&checked.shape, "stroke"),
        color: get(&checked.text, "fill"),
    }
}

/// A colour and its channels.
#[derive(Clone)]
struct Colour {
    paint: String,
    rgba: Option<Rgba>,
}

struct CirclePaint {
    fill: String,
    fill_opacity: String,
    stroke: String,
    label: String,
}

struct OverlapPaint {
    fill: Option<String>,
    label: String,
}

/// `vennPaints`.
struct Paints<'a, 'c> {
    ctx: &'a RenderContext<'c>,
    written: Vec<Colour>,
    primary: Option<Colour>,
    shift: f64,
    ink: Option<String>,
}

/// `authoredColours`.
fn authored_colours(ctx: &RenderContext<'_>) -> HashSet<String> {
    let mut names = HashSet::new();
    if let Some(vars) = ctx.config.at("themeVariables").and_then(Value::as_obj) {
        for (name, v) in vars.iter() {
            if let Value::Str(s) = v {
                if check_css_color(s).is_some() {
                    names.insert(name.to_string());
                }
            }
        }
    }
    names
}

impl<'a, 'c> Paints<'a, 'c> {
    fn new(ctx: &'a RenderContext<'c>) -> Self {
        let theme = &ctx.theme;
        let authored = authored_colours(ctx);
        let palette = theme.palette("borderColorArray");
        let mut written = Vec::new();
        for k in 0..VENN_SLOTS {
            let name = format!("venn{}", k % VENN_SLOTS + 1);
            if !palette.is_empty() && !authored.contains(&name) {
                let c = &palette[k % palette.len()];
                written.push(Colour {
                    paint: c.clone(),
                    rgba: parse_color(c),
                });
                continue;
            }
            if theme.value(&name) == "currentColor" {
                continue;
            }
            written.push(Colour {
                paint: theme.color(&name),
                rgba: theme.rgba(&name),
            });
        }
        let background = theme
            .rgba("background")
            .or_else(|| parse_color(BACKGROUND))
            .unwrap_or([244.0, 244.0, 244.0, 1.0]);
        let shift = if luminance(background) < 0.5 {
            LABEL_SHIFT
        } else {
            -LABEL_SHIFT
        };
        Paints {
            ctx,
            written,
            primary: None,
            shift,
            ink: None,
        }
    }

    fn set_colour(&mut self, index: usize) -> Colour {
        if !self.written.is_empty() {
            return self.written[index % self.written.len()].clone();
        }
        let theme = &self.ctx.theme;
        self.primary
            .get_or_insert_with(|| Colour {
                paint: theme.color("primaryColor"),
                rgba: theme.rgba("primaryColor"),
            })
            .clone()
    }

    fn set_text(&mut self) -> String {
        if self.ink.is_none() {
            self.ink = Some(self.ctx.theme.color("vennSetTextColor"));
        }
        self.ink.clone().unwrap_or_default()
    }

    fn label_on(&mut self, rgba: Option<Rgba>) -> String {
        if let Some(c) = rgba {
            let shifted = hsl_to_rgb(shift_hsl(rgb_to_hsl(c), 0.0, self.shift), c[3]);
            let s = format_color(shifted);
            if let Some(ok) = check_color(&s) {
                return ok.to_string();
            }
        }
        self.set_text()
    }

    fn circle(&mut self, style: Option<&Vec<(String, String)>>, index: usize) -> CirclePaint {
        let st = styled(style);
        let base = match &st.fill {
            Some(f) => Colour {
                paint: f.clone(),
                rgba: parse_color(f),
            },
            None => self.set_colour(index),
        };
        let label = match st.color {
            Some(c) => c,
            None => self.label_on(base.rgba),
        };
        CirclePaint {
            fill: base.paint.clone(),
            fill_opacity: st
                .fill_opacity
                .unwrap_or_else(|| CIRCLE_FILL_OPACITY.to_string()),
            stroke: st.stroke.unwrap_or(base.paint),
            label,
        }
    }

    fn overlap(&mut self, style: Option<&Vec<(String, String)>>) -> OverlapPaint {
        let st = styled(style);
        let label = match st.color {
            Some(c) => c,
            None => self.set_text(),
        };
        OverlapPaint {
            fill: st.fill,
            label,
        }
    }

    fn text_node(&mut self, style: Option<&Vec<(String, String)>>) -> String {
        match styled(style).color {
            Some(c) => c,
            None => self.set_text(),
        }
    }
}

enum Paint {
    Circle(CirclePaint),
    Overlap(OverlapPaint),
}

/// `renderVenn`.
pub(crate) fn render(model: &VennModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let mut paints = Paints::new(ctx);
    let mut areas = Vec::new();
    for (i, a) in l.areas.iter().enumerate() {
        if a.path.is_none() {
            continue;
        }
        let p = match &a.circle {
            Some((_, _, index, _)) => Paint::Circle(paints.circle(a.style.as_ref(), *index)),
            None => Paint::Overlap(paints.overlap(a.style.as_ref())),
        };
        areas.push((i, p));
    }
    let text_inks: Vec<Vec<String>> = l
        .text_areas
        .iter()
        .map(|t| {
            t.nodes
                .iter()
                .map(|n| paints.text_node(n.style.as_ref()))
                .collect()
        })
        .collect();
    let title_ink = l
        .title
        .as_ref()
        .map(|_| ctx.theme.color("vennTitleTextColor"));

    let mut w = ctx.writer("venn");
    let font = ctx.theme.font("fontFamily");
    let b = &l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "venn",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: !matches!(ctx.config.at("venn.useMaxWidth"), Some(Value::Bool(false))),
            title: model.title.as_deref().unwrap_or(""),
            desc: "",
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    if let (Some(t), Some(ink)) = (&l.title, &title_ink) {
        label(
            &mut w,
            t,
            &[
                ("class", "venn-title".into()),
                ("data-id", "title".into()),
                ("font-size", l.title_size.into()),
                ("fill", ink.as_str().into()),
            ],
        );
    }
    w.open(
        "g",
        &[("transform", translate(l.offset.x, l.offset.y).into())],
    );
    for (i, p) in &areas {
        draw_area(&mut w, &l, *i, p);
    }
    if !model.text_nodes.is_empty() {
        draw_text_nodes(&mut w, &l, &text_inks);
    }
    w.close();
    w.close();
    w.finish()
}

fn path_data(p: &RegionPath) -> String {
    let mut b = PathBuilder::new();
    b.move_to(p.start.x, p.start.y);
    for a in &p.arcs {
        b.arc_to(a.radius, a.radius, 0.0, a.large, a.sweep, a.to.x, a.to.y);
    }
    b.done()
}

fn draw_area(w: &mut SvgWriter, l: &VennLayout, i: usize, p: &Paint) {
    let area = &l.areas[i];
    let Some(region) = &area.path else { return };
    let id = area.sets.join("_");
    let class = match &area.circle {
        Some((_, _, _, slot)) => format!("venn-area venn-circle venn-set-{slot}"),
        None => "venn-area venn-intersection".to_string(),
    };
    w.open(
        "g",
        &[
            ("class", class.into()),
            ("data-venn-sets", id.as_str().into()),
            ("data-id", id.as_str().into()),
            ("data-ast", area.ast.as_deref().into()),
        ],
    );
    let d = path_data(region);
    let ink = match p {
        Paint::Circle(c) => {
            let stroke_width = area.circle.as_ref().map_or(0.0, |c| c.1);
            w.outline(
                OutlineRole::Node,
                OutlineTag::Path,
                &[
                    ("d", d.as_str().into()),
                    ("fill", c.fill.as_str().into()),
                    ("fill-opacity", c.fill_opacity.as_str().into()),
                    ("stroke", c.stroke.as_str().into()),
                    ("stroke-width", stroke_width.into()),
                    ("stroke-opacity", CIRCLE_STROKE_OPACITY.into()),
                ],
            );
            &c.label
        }
        Paint::Overlap(o) => {
            match &o.fill {
                Some(f) => w.outline(
                    OutlineRole::Node,
                    OutlineTag::Path,
                    &[
                        ("d", d.as_str().into()),
                        ("fill", f.as_str().into()),
                        ("fill-opacity", 1.0.into()),
                    ],
                ),
                None => w.leaf(
                    "path",
                    &[
                        ("d", d.as_str().into()),
                        ("fill", "transparent".into()),
                        ("fill-opacity", 0.0.into()),
                    ],
                ),
            }
            &o.label
        }
    };
    if let Some(lab) = &area.label {
        label(
            w,
            lab,
            &[
                ("class", "label".into()),
                ("data-id", id.as_str().into()),
                ("font-size", l.label_size.into()),
                ("fill", ink.as_str().into()),
            ],
        );
    }
    w.close();
}

fn dash(d: [f64; 2], scale: f64) -> String {
    format!("{} {}", js_number(d[0] * scale), js_number(d[1] * scale))
}

fn draw_text_nodes(w: &mut SvgWriter, l: &VennLayout, inks: &[Vec<String>]) {
    w.open("g", &[("class", "venn-text-nodes".into())]);
    for (k, t) in l.text_areas.iter().enumerate() {
        w.open(
            "g",
            &[
                ("class", "venn-text-area".into()),
                ("font-size", l.text_size.into()),
            ],
        );
        if let Some(dbg) = &l.debug {
            w.leaf(
                "circle",
                &[
                    ("class", "venn-text-debug-circle".into()),
                    ("cx", t.inner.x.into()),
                    ("cy", t.inner.y.into()),
                    ("r", t.inner.radius.into()),
                    ("fill", "none".into()),
                    ("stroke", "purple".into()),
                    ("stroke-width", dbg.circle_stroke.into()),
                    ("stroke-dasharray", dash(DEBUG_CIRCLE_DASH, l.scale).into()),
                ],
            );
        }
        for (i, n) in t.nodes.iter().enumerate() {
            if let Some(dbg) = &l.debug {
                w.leaf(
                    "rect",
                    &[
                        ("class", "venn-text-debug-cell".into()),
                        ("x", n.cell.x.into()),
                        ("y", n.cell.y.into()),
                        ("width", n.cell.width.into()),
                        ("height", n.cell.height.into()),
                        ("fill", "none".into()),
                        ("stroke", "teal".into()),
                        ("stroke-width", dbg.cell_stroke.into()),
                        ("stroke-dasharray", dash(DEBUG_CELL_DASH, l.scale).into()),
                    ],
                );
            }
            label(
                w,
                &n.label,
                &[
                    ("class", "venn-text-node".into()),
                    ("data-id", n.id.as_str().into()),
                    ("data-ast", n.ast.as_str().into()),
                    ("fill", inks[k][i].as_str().into()),
                ],
            );
        }
        w.close();
    }
    w.close();
}

/// A placed label, centred in its box.
fn label(w: &mut SvgWriter, p: &Placed, attrs: &[(&str, Attr<'_>)]) {
    w.label(
        &p.text,
        p.r.x + p.r.width / 2.0,
        p.r.y + p.r.height / 2.0,
        attrs,
    );
}
