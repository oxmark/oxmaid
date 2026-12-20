//! Draws a laid-out pie chart: the outer circle, the slices and their percentages, the title,
//! then one legend row per section. Ports `src/render/{render,paint}.ts` of
//! `@mermaid-js/diagram-pie`.

use super::layout::{layout, slice_path, PieLayout, COLOURS, HIGHLIGHT_SCALE};
use super::PieModel;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::{scale, translate, Attr, SvgWriter};
use crate::v13::core::theme::Theme;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

const UNSET: &str = "currentColor";

/// A slot's paint: its fill, and its own outline where the theme gives one.
struct SlotPaint {
    fill: String,
    stroke: Option<String>,
}

/// `Paints`.
struct Paints {
    slots: Vec<Option<SlotPaint>>,
    stroke: String,
    legend_stroke_width: Option<String>,
    outer_stroke: String,
    opacity: f64,
    title: String,
    section: String,
    legend: String,
}

/// `paints`: read in v12's order, so the root style declares the aliases in it.
fn paints(theme: &Theme, slots: impl Iterator<Item = usize>, title: bool, empty: bool) -> Paints {
    let mut fills: Vec<Option<SlotPaint>> = (0..COLOURS).map(|_| None).collect();
    for s in slots {
        if fills[s].is_some() {
            continue;
        }
        let at = s % COLOURS;
        let fill = theme.color(&format!("pie{}", at + 1));
        let name = format!("pieStroke{}", at + 1);
        let stroke = (theme.value(&name) != UNSET).then(|| theme.color(&name));
        fills[s] = Some(SlotPaint { fill, stroke });
    }
    let outlined = fills.iter().flatten().any(|f| f.stroke.is_some());
    let legend_stroke_width = outlined.then(|| theme.length("pieLegendStrokeWidth"));
    let stroke = theme.color("pieStrokeColor");
    let outer_stroke = if empty && theme.value("pieEmptyStrokeColor") != UNSET {
        theme.color("pieEmptyStrokeColor")
    } else {
        theme.color("pieOuterStrokeColor")
    };
    Paints {
        slots: fills,
        legend_stroke_width,
        stroke,
        outer_stroke,
        opacity: theme.number("pieOpacity"),
        title: if title {
            theme.color("pieTitleTextColor")
        } else {
            UNSET.to_string()
        },
        section: theme.color("pieSectionTextColor"),
        legend: theme.color("pieLegendTextColor"),
    }
}

impl Paints {
    fn slot(&self, colour: usize) -> &SlotPaint {
        self.slots[colour].as_ref().expect("a painted slot")
    }
}

/// `layoutPie`, then `renderPie`.
pub(crate) fn render(model: &PieModel, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let paint = paints(
        &ctx.theme,
        l.legend.iter().map(|r| r.colour),
        l.title.is_some(),
        l.slices.is_empty(),
    );
    let mut w = SvgWriter::new();
    let font = ctx.theme.font("fontFamily");
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "pie",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: ctx.config.flag("pie.useMaxWidth") != Some(false),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    draw_pie(&l, &paint, &mut w);
    if let Some(t) = &l.title {
        w.label(
            &t.text,
            t.centre_x(),
            t.centre_y(),
            &[
                ("class", "pieTitleText".into()),
                ("fill", paint.title.as_str().into()),
                ("font-size", l.font_sizes[0].into()),
            ],
        );
    }
    for row in &l.legend {
        w.open(
            "g",
            &[
                ("class", "legend".into()),
                ("data-id", row.ast.as_str().into()),
                ("data-ast", row.ast.as_str().into()),
            ],
        );
        let slot = paint.slot(row.colour);
        let r = row.swatch;
        w.leaf(
            "rect",
            &[
                ("x", r.x.into()),
                ("y", r.y.into()),
                ("width", r.width.into()),
                ("height", r.height.into()),
                ("fill", slot.fill.as_str().into()),
                (
                    "stroke",
                    slot.stroke.as_deref().unwrap_or(&slot.fill).into(),
                ),
                (
                    "stroke-width",
                    match slot.stroke {
                        None => Attr::None,
                        Some(_) => paint.legend_stroke_width.as_deref().into(),
                    },
                ),
            ],
        );
        w.label_with(
            &row.label.text,
            true,
            row.label.centre_x(),
            row.label.centre_y(),
            &[
                ("fill", paint.legend.as_str().into()),
                ("font-size", l.font_sizes[2].into()),
            ],
        );
        w.close();
    }
    w.close();
    w.finish()
}

fn draw_pie(l: &PieLayout, paint: &Paints, w: &mut SvgWriter) {
    let (cx, cy) = l.center;
    w.open("g", &[("transform", translate(cx, cy).into())]);
    w.leaf(
        "circle",
        &[
            ("class", "pieOuterCircle".into()),
            ("cx", 0.0.into()),
            ("cy", 0.0.into()),
            ("r", l.outer_radius.into()),
            ("fill", "none".into()),
            ("stroke", paint.outer_stroke.as_str().into()),
            ("stroke-width", l.outer_stroke_width.into()),
        ],
    );
    let marked = if l.hover {
        "pieCircle highlightedOnHover"
    } else {
        "pieCircle highlighted"
    };
    for s in &l.slices {
        let slot = paint.slot(s.colour);
        w.leaf(
            "path",
            &[
                (
                    "class",
                    if l.hover || s.highlighted {
                        marked
                    } else {
                        "pieCircle"
                    }
                    .into(),
                ),
                ("data-id", s.ast.as_str().into()),
                (
                    "d",
                    slice_path(s.start_angle, s.end_angle, l.inner_radius, l.radius).into(),
                ),
                (
                    "transform",
                    if s.highlighted {
                        scale(HIGHLIGHT_SCALE, HIGHLIGHT_SCALE).into()
                    } else {
                        Attr::None
                    },
                ),
                ("fill", slot.fill.as_str().into()),
                (
                    "stroke",
                    slot.stroke.as_deref().unwrap_or(&paint.stroke).into(),
                ),
                ("stroke-width", l.stroke_width.into()),
                (
                    "opacity",
                    if s.highlighted { 1.0 } else { paint.opacity }.into(),
                ),
            ],
        );
    }
    for s in &l.slices {
        w.label(
            &s.percent.text,
            s.percent.centre_x() - cx,
            s.percent.centre_y() - cy,
            &[
                ("class", "slice".into()),
                ("data-id", s.ast.as_str().into()),
                ("fill", paint.section.as_str().into()),
                ("font-size", l.font_sizes[1].into()),
            ],
        );
    }
    w.close();
}
