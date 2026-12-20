//! Draws a laid-out treemap. Ports `src/render/{render,paint}.ts` of
//! `@mermaid-js/diagram-treemap`.

use std::collections::HashMap;

use super::layout::{layout, Item, Layout, Text, SECTION_HEADER};
use super::TreemapModel;
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::check_style;
use crate::v13::core::svg::style::check_color;
use crate::v13::core::svg::{set_attr, Attr, Attrs, SvgWriter};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

const CURRENT_COLOR: &str = "currentColor";
const PEER_SLOTS: usize = 12;
const HEADER_FILL_OPACITY: f64 = 0.6;
const HEADER_STROKE: f64 = 0.6;

/// A class's checked styles (`CompiledClassStyle`).
#[derive(Default)]
struct ClassStyle {
    shape: Vec<(&'static str, String)>,
    text: Vec<(&'static str, String)>,
    font_weight: Option<String>,
    font_style: Option<String>,
}

fn compile(raw: &[String]) -> ClassStyle {
    if raw.is_empty() {
        return ClassStyle::default();
    }
    let checked = check_style(raw, false);
    let get = |n: &str| {
        checked
            .text
            .iter()
            .find(|(k, _)| *k == n)
            .map(|(_, v)| v.clone())
    };
    ClassStyle {
        font_weight: get("font-weight"),
        font_style: get("font-style"),
        text: checked
            .text
            .iter()
            .filter(|(k, _)| *k != "opacity" && *k != "font-size")
            .cloned()
            .collect(),
        shape: checked.shape,
    }
}

/// The paints of one render (`Paints`).
struct Paints {
    tinted: bool,
    plain: Vec<String>,
    section_fill: HashMap<usize, String>,
    leaf_fill: HashMap<usize, String>,
    peers: HashMap<usize, String>,
    labels: Vec<String>,
    ink: Option<String>,
    inks: HashMap<usize, String>,
    section_fill_opacity: Option<f64>,
    section_stroke_opacity: Option<f64>,
    leaf_fill_opacity: Option<f64>,
    title: String,
}

fn slot_of(slots: &HashMap<usize, String>, slot: usize) -> &str {
    if slot == 0 {
        "transparent"
    } else {
        slots.get(&slot).map_or(CURRENT_COLOR, String::as_str)
    }
}

impl Paints {
    fn fill(&self, slot: usize) -> &str {
        if !self.tinted {
            return self.plain_fill(slot);
        }
        slot_of(&self.section_fill, slot)
    }

    fn leaf_fill(&self, slot: usize) -> &str {
        if !self.tinted {
            return self.plain_fill(slot);
        }
        slot_of(&self.leaf_fill, slot)
    }

    fn leaf_stroke(&self, slot: usize) -> &str {
        if !self.tinted {
            return self.plain_fill(slot);
        }
        slot_of(&self.peers, slot)
    }

    fn peer(&self, slot: usize) -> &str {
        slot_of(&self.peers, slot)
    }

    fn plain_fill(&self, slot: usize) -> &str {
        if slot == 0 {
            "transparent"
        } else {
            self.plain
                .get(slot - 1)
                .map_or(CURRENT_COLOR, String::as_str)
        }
    }

    fn label(&self, slot: usize) -> &str {
        match &self.ink {
            Some(i) => i,
            None => self.labels.get(slot).map_or(CURRENT_COLOR, String::as_str),
        }
    }

    fn leaf_label(&self, slot: usize) -> &str {
        self.inks.get(&slot).map_or(CURRENT_COLOR, String::as_str)
    }
}

fn opacity(o: f64) -> Option<f64> {
    (o != 1.0).then_some(o)
}

/// `paints`.
fn paints(ctx: &RenderContext<'_>, l: &Layout) -> Paints {
    let theme = &ctx.theme;
    let tinted = theme.value("treemapTinted") == "true";
    let per_slot = |items: &[Item], name: &str, into: &mut HashMap<usize, String>| {
        for it in items {
            if it.fill > 0 && !into.contains_key(&it.fill) {
                into.insert(it.fill, theme.color(&format!("{name}{}", it.fill - 1)));
            }
        }
    };
    let mut peers = HashMap::new();
    per_slot(&l.sections, "cScalePeer", &mut peers);
    let mut plain = Vec::new();
    let mut section_fill = HashMap::new();
    let mut leaf_fill = HashMap::new();
    if tinted {
        per_slot(&l.sections, "treemapSectionFill", &mut section_fill);
        per_slot(&l.leaves, "treemapLeafFill", &mut leaf_fill);
        per_slot(&l.leaves, "cScalePeer", &mut peers);
    } else {
        let scale = theme.palette("cScale");
        plain = if scale.len() < PEER_SLOTS {
            (0..PEER_SLOTS)
                .map(|i| {
                    scale.get(i).cloned().unwrap_or_else(|| {
                        check_color(&theme.value(&format!("cScale{i}")))
                            .map_or_else(|| CURRENT_COLOR.to_string(), str::to_string)
                    })
                })
                .collect()
        } else {
            scale
        };
    }
    let labels = if tinted {
        Vec::new()
    } else {
        theme.palette("cScaleLabel")
    };
    let ink = (tinted
        && l.sections
            .iter()
            .any(|s| s.label.is_some() || s.value_text.is_some()))
    .then(|| theme.color("treemapSectionLabelColor"));
    let mut inks = HashMap::new();
    for it in &l.leaves {
        if (it.label.is_some() || it.value_text.is_some()) && !inks.contains_key(&it.fill) {
            let c = if it.fill == 0 {
                theme.color("treemapLeafLabelColor")
            } else {
                theme.color(&format!("cScaleLeafLabel{}", it.fill - 1))
            };
            inks.insert(it.fill, c);
        }
    }
    Paints {
        tinted,
        plain,
        section_fill,
        leaf_fill,
        peers,
        labels,
        ink,
        inks,
        section_fill_opacity: opacity(theme.number("treemapSectionFillOpacity")),
        section_stroke_opacity: opacity(theme.number("treemapSectionStrokeOpacity")),
        leaf_fill_opacity: opacity(theme.number("treemapLeafFillOpacity")),
        title: if l.title.is_some() {
            theme.color("treemapTitleColor")
        } else {
            CURRENT_COLOR.to_string()
        },
    }
}

/// `layoutTreemap`, then `renderTreemap`.
pub(crate) fn render(model: &TreemapModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let paint = paints(ctx, &l);
    let styles: HashMap<&str, ClassStyle> = model
        .classes
        .iter()
        .map(|c| (c.name.as_str(), compile(&c.styles)))
        .collect();
    let mut w = SvgWriter::new();
    let font = ctx.theme.font("fontFamily");
    let max_width = !matches!(
        ctx.config.at("treemap.useMaxWidth"),
        Some(Value::Bool(false) | Value::Null)
    ) && !matches!(ctx.config.at("treemap.useMaxWidth"), Some(Value::Num(n)) if *n == 0.0 || n.is_nan())
        && !matches!(ctx.config.at("treemap.useMaxWidth"), Some(Value::Str(s)) if s.is_empty());
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "treemap",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    if let Some(t) = &l.title {
        let ast = model.title_ast_id.as_deref();
        text(
            &mut w,
            t,
            vec![
                ("class", "treemapTitle".into()),
                ("data-id", ast.into()),
                ("data-ast", ast.into()),
                ("fill", paint.title.as_str().into()),
            ],
        );
    }
    if !l.sections.is_empty() || !l.leaves.is_empty() {
        w.open("g", &[("class", "treemapContainer".into())]);
        for s in &l.sections {
            let node = &model.nodes[s.node];
            let style = node.class_selector.as_deref().and_then(|n| styles.get(n));
            draw_section(&mut w, s, &node.ast_id, &paint, &l, style);
        }
        for leaf in &l.leaves {
            let node = &model.nodes[leaf.node];
            let style = node.class_selector.as_deref().and_then(|n| styles.get(n));
            draw_leaf(
                &mut w,
                leaf,
                &node.ast_id,
                node.class_selector.as_deref(),
                &paint,
                &l,
                style,
            );
        }
        w.close();
    }
    w.close();
    w.finish()
}

/// `text`: one line at its point, or a label block centred on its box.
fn text(w: &mut SvgWriter, t: &Text, mut attrs: Attrs<'_>) {
    if let Some(block) = &t.block {
        set_attr(&mut attrs, "font-size", Attr::Num(t.font.size));
        w.label(
            block,
            t.bbox.x + t.bbox.width / 2.0,
            t.bbox.y + t.bbox.height / 2.0,
            &attrs,
        );
        return;
    }
    set_attr(&mut attrs, "x", Attr::Num(t.x));
    set_attr(&mut attrs, "y", Attr::Num(t.y));
    set_attr(&mut attrs, "text-anchor", Attr::Str(t.anchor.name()));
    set_attr(
        &mut attrs,
        "dominant-baseline",
        Attr::Str(if t.hanging { "hanging" } else { "middle" }),
    );
    set_attr(&mut attrs, "font-size", Attr::Num(t.font.size));
    w.open("text", &attrs);
    w.text(&t.text);
    w.close();
}

fn spread<'a>(attrs: &mut Attrs<'a>, decls: &'a [(&'static str, String)]) {
    for (k, v) in decls {
        set_attr(attrs, k, Attr::Str(v));
    }
}

fn draw_section(
    w: &mut SvgWriter,
    s: &Item,
    id: &str,
    paint: &Paints,
    l: &Layout,
    style: Option<&ClassStyle>,
) {
    let b = s.bbox;
    w.open(
        "g",
        &[
            ("class", "treemapSection".into()),
            ("data-id", id.into()),
            ("data-ast", id.into()),
        ],
    );
    w.leaf(
        "rect",
        &[
            ("class", "treemapSectionHeader".into()),
            ("data-id", id.into()),
            ("x", b.x.into()),
            ("y", b.y.into()),
            ("width", b.width.into()),
            ("height", SECTION_HEADER.into()),
            ("fill", "none".into()),
            ("fill-opacity", HEADER_FILL_OPACITY.into()),
            ("stroke-width", HEADER_STROKE.into()),
        ],
    );
    let class = format!("treemapSection section{}", s.index);
    let mut rect: Attrs<'_> = vec![
        ("class", class.as_str().into()),
        ("data-id", id.into()),
        ("x", b.x.into()),
        ("y", b.y.into()),
        ("width", b.width.into()),
        ("height", b.height.into()),
        ("fill", paint.fill(s.fill).into()),
        ("fill-opacity", paint.section_fill_opacity.into()),
        ("stroke", paint.peer(s.fill).into()),
        ("stroke-width", l.section_stroke.into()),
        ("stroke-opacity", paint.section_stroke_opacity.into()),
    ];
    if let Some(st) = style {
        spread(&mut rect, &st.shape);
    }
    w.leaf("rect", &rect);
    let fill = paint.label(s.label_color);
    let has_text = style.is_some_and(|st| !st.text.is_empty());
    if let Some(t) = &s.label {
        let mut a: Attrs<'_> = vec![
            ("class", "treemapSectionLabel".into()),
            ("data-id", id.into()),
            ("fill", fill.into()),
        ];
        if !has_text && t.block.is_none() {
            a.push(("font-weight", "bold".into()));
        } else {
            if let Some(st) = style {
                spread(&mut a, &st.text);
            }
            let weight = style
                .and_then(|st| st.font_weight.as_deref())
                .unwrap_or("bold");
            set_attr(&mut a, "font-weight", Attr::Str(weight));
        }
        text(w, t, a);
    }
    if let Some(t) = &s.value_text {
        let mut a: Attrs<'_> = vec![
            ("class", "treemapSectionValue".into()),
            ("data-id", id.into()),
            ("fill", fill.into()),
        ];
        if !has_text && t.block.is_none() {
            a.push(("font-style", "italic".into()));
        } else {
            if let Some(st) = style {
                spread(&mut a, &st.text);
            }
            let it = style
                .and_then(|st| st.font_style.as_deref())
                .unwrap_or("italic");
            set_attr(&mut a, "font-style", Attr::Str(it));
        }
        text(w, t, a);
    }
    w.close();
}

fn draw_leaf(
    w: &mut SvgWriter,
    leaf: &Item,
    id: &str,
    cls: Option<&str>,
    paint: &Paints,
    l: &Layout,
    style: Option<&ClassStyle>,
) {
    let b = leaf.bbox;
    let class = match cls {
        Some(c) if !c.is_empty() => format!("treemapNode treemapLeafGroup leaf{} {c}", leaf.index),
        _ => format!("treemapNode treemapLeafGroup leaf{}", leaf.index),
    };
    w.open(
        "g",
        &[
            ("class", class.as_str().into()),
            ("data-id", id.into()),
            ("data-ast", id.into()),
        ],
    );
    let mut rect: Attrs<'_> = vec![
        ("class", "treemapLeaf".into()),
        ("data-id", id.into()),
        ("x", b.x.into()),
        ("y", b.y.into()),
        ("width", b.width.into()),
        ("height", b.height.into()),
        ("fill", paint.leaf_fill(leaf.fill).into()),
        ("fill-opacity", paint.leaf_fill_opacity.into()),
        ("stroke", paint.leaf_stroke(leaf.fill).into()),
        ("stroke-width", l.leaf_stroke.into()),
    ];
    if let Some(st) = style {
        spread(&mut rect, &st.shape);
    }
    w.leaf("rect", &rect);
    let fill = paint.leaf_label(leaf.fill);
    for (t, class) in [
        (&leaf.label, "treemapLabel"),
        (&leaf.value_text, "treemapValue"),
    ] {
        let Some(t) = t else { continue };
        let mut a: Attrs<'_> = vec![
            ("class", class.into()),
            ("data-id", id.into()),
            ("fill", fill.into()),
        ];
        if let Some(st) = style {
            spread(&mut a, &st.text);
        }
        text(w, t, a);
    }
    w.close();
}
