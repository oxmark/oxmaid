//! Draws a laid-out quadrant chart. Ports `src/render/{render,paint}.ts` of
//! `@mermaid-js/diagram-quadrant`.

use super::layout::{config_of, layout, Anchor};
use super::QuadrantModel;
use crate::jsmath;
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::js_round;
use crate::v13::core::svg::style::check_color;
use crate::v13::core::svg::{rotate, translate, SvgWriter};
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::diagrams::chart_kit::{js_max, js_min};
use crate::v13::shared::svg::document::{open_svg_root, RootOptions};

const FONT_WEIGHT: f64 = 400.0;

/// `QUADRANT_VARS`.
const QUADRANT_VARS: [(&str, &str); 4] = [
    ("quadrant1Fill", "quadrant1TextFill"),
    ("quadrant2Fill", "quadrant2TextFill"),
    ("quadrant3Fill", "quadrant3TextFill"),
    ("quadrant4Fill", "quadrant4TextFill"),
];

/// A label measured for its anchor, and how far it is lifted (`lifts`).
struct Placed {
    label: MeasuredLabel,
    lift: f64,
}

/// `layoutQuadrant`, then `renderQuadrant`.
pub(crate) fn render(model: &QuadrantModel, ctx: &RenderContext<'_>) -> String {
    let config = config_of(ctx.config);
    let l = layout(model, &config);
    let theme = &ctx.theme;
    let family = theme.value("fontFamily");
    let always = matches!(ctx.config.at("markdownAlwaysOn"), Some(Value::Bool(true)));
    let measure = |at: &Anchor| -> Placed {
        let font = FontKey {
            family: family.clone(),
            size: at.font_size,
            weight: FONT_WEIGHT,
        };
        let source = label_source(&at.label.text, at.label.markdown, always);
        let label = layout_label(
            &source.text,
            &font,
            at.wrap_width,
            &ctx.measurer,
            LabelOptions {
                markup: source.markup,
                inline: Some(&ctx.inline),
                ..LabelOptions::default()
            },
        );
        Placed { label, lift: 0.0 }
    };
    let quadrant_text: Vec<Placed> = l.quadrants.iter().map(|q| measure(&q.text)).collect();
    let point_text: Vec<Placed> = l.points.iter().map(|p| measure(&p.text)).collect();
    let mut axis_text: Vec<Placed> = l.axis_labels.iter().map(|a| measure(&a.text)).collect();
    let mut title_text: Option<Placed> = l.title.as_ref().map(|t| measure(&t.1));

    // `lifts`
    let extra = |p: &Placed| {
        if p.label.lines.len() > 1 {
            p.label.height - p.label.line_height
        } else {
            0.0
        }
    };
    let mut top = 0.0f64;
    for (a, p) in l.axis_labels.iter().zip(axis_text.iter_mut()) {
        if !a.before {
            continue;
        }
        let e = extra(p);
        p.lift = e;
        if a.top {
            top = js_max(top, e);
        }
    }
    if let Some(p) = title_text.as_mut() {
        p.lift = extra(p) + top;
    }

    // `paints`
    let quadrant_paints: Vec<(String, Option<String>)> = l
        .quadrants
        .iter()
        .map(|q| {
            let (fill, text) = QUADRANT_VARS[q.quadrant - 1];
            let fill = theme.color(fill);
            let text = (!q.text.label.text.is_empty()).then(|| theme.color(text));
            (fill, text)
        })
        .collect();
    let external = theme.color("quadrantExternalBorderStrokeFill");
    let internal = theme.color("quadrantInternalBorderStrokeFill");
    let mut themed: Option<String> = None;
    let point_paints: Vec<(String, Option<String>)> = l
        .points
        .iter()
        .map(|p| {
            let author =
                |c: &Option<String>| c.as_deref().and_then(check_color).map(str::to_string);
            let stroke = author(&p.stroke);
            let fill = match author(&p.fill) {
                Some(f) => f,
                None => themed
                    .get_or_insert_with(|| theme.color("quadrantPointFill"))
                    .clone(),
            };
            (fill, stroke)
        })
        .collect();
    let point_ink = l
        .points
        .iter()
        .any(|p| !p.text.label.text.is_empty())
        .then(|| theme.color("quadrantPointTextFill"));
    let x_ink = l
        .axis_labels
        .iter()
        .any(|a| a.x)
        .then(|| theme.color("quadrantXAxisTextFill"));
    let y_ink = l
        .axis_labels
        .iter()
        .any(|a| !a.x)
        .then(|| theme.color("quadrantYAxisTextFill"));
    let title_ink = l.title.as_ref().map(|_| theme.color("quadrantTitleFill"));

    // `bounds`
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (0.0, 0.0, l.width, l.height);
    let mut put = |x: f64, y: f64| {
        min_x = js_min(min_x, x);
        min_y = js_min(min_y, y);
        max_x = js_max(max_x, x);
        max_y = js_max(max_y, y);
    };
    for (p, paint) in l.points.iter().zip(&point_paints) {
        let r = p.radius
            + if paint.1.is_some() {
                p.stroke_width / 2.0
            } else {
                0.0
            };
        put(p.cx - r, p.cy - r);
        put(p.cx + r, p.cy + r);
    }
    let mut anchors: Vec<(&Anchor, &Placed)> = Vec::new();
    anchors.extend(l.quadrants.iter().map(|q| &q.text).zip(&quadrant_text));
    anchors.extend(l.points.iter().map(|p| &p.text).zip(&point_text));
    anchors.extend(l.axis_labels.iter().map(|a| &a.text).zip(&axis_text));
    if let (Some(t), Some(p)) = (&l.title, &title_text) {
        anchors.push((&t.1, p));
    }
    for (at, p) in anchors {
        if at.label.text.is_empty() || p.label.lines.is_empty() {
            continue;
        }
        let label = &p.label;
        let x0 = if at.start { 0.0 } else { -label.width / 2.0 };
        let y0 = (if at.hanging { 0.0 } else { -label.height / 2.0 }) - p.lift;
        let rad = at.rotation * std::f64::consts::PI / 180.0;
        let cos = js_round(jsmath::cos(rad) * 1e9) / 1e9;
        let sin = js_round(jsmath::sin(rad) * 1e9) / 1e9;
        for (x, y) in [
            (x0, y0),
            (x0 + label.width, y0),
            (x0, y0 + label.height),
            (x0 + label.width, y0 + label.height),
        ] {
            put(at.x + x * cos - y * sin, at.y + x * sin + y * cos);
        }
    }
    let (min_x, min_y) = (min_x.floor(), min_y.floor());
    let (max_x, max_y) = (max_x.ceil(), max_y.ceil());

    // `openRoot`
    let mut w = SvgWriter::new();
    let font = theme.font("fontFamily");
    let font_size = theme.length("fontSize");
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "quadrant",
            role_description: Some("quadrantChart"),
            view_box: [
                min_x,
                min_y,
                js_max(1.0, max_x - min_x),
                js_max(1.0, max_y - min_y),
            ],
            max_width: ctx.config.flag("quadrantChart.useMaxWidth") != Some(false),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", font.as_str().into()),
                ("font-size", font_size.as_str().into()),
            ],
        },
    );
    w.open("g", &[("class", "main".into())]);

    // `drawQuadrants`
    w.open("g", &[("class", "quadrants".into())]);
    for ((q, paint), p) in l.quadrants.iter().zip(&quadrant_paints).zip(&quadrant_text) {
        let data_id = format!("quadrant-{}", q.quadrant);
        w.open(
            "g",
            &[
                ("class", "quadrant".into()),
                ("data-id", data_id.as_str().into()),
                ("data-ast", q.ast.as_deref().into()),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("x", q.x.into()),
                ("y", q.y.into()),
                ("width", q.width.into()),
                ("height", q.height.into()),
                ("fill", paint.0.as_str().into()),
            ],
        );
        draw_text(&mut w, &q.text, p, paint.1.as_deref());
        w.close();
    }
    w.close();

    // `drawBorders`
    w.open("g", &[("class", "border".into())]);
    for b in &l.borders {
        w.leaf(
            "line",
            &[
                ("x1", b.x1.into()),
                ("y1", b.y1.into()),
                ("x2", b.x2.into()),
                ("y2", b.y2.into()),
                (
                    "stroke",
                    if b.external { &external } else { &internal }
                        .as_str()
                        .into(),
                ),
                ("stroke-width", b.stroke_width.into()),
            ],
        );
    }
    w.close();

    // `drawPoints`: the last-declared point first.
    w.open("g", &[("class", "data-points".into())]);
    for i in (0..l.points.len()).rev() {
        let p = &l.points[i];
        let paint = &point_paints[i];
        let mp = &model.points[p.index];
        w.open(
            "g",
            &[
                ("class", "data-point".into()),
                ("data-id", mp.label.text.as_str().into()),
                ("data-ast", mp.ast.as_str().into()),
            ],
        );
        w.leaf(
            "circle",
            &[
                ("cx", p.cx.into()),
                ("cy", p.cy.into()),
                ("r", p.radius.into()),
                ("fill", paint.0.as_str().into()),
                ("stroke", paint.1.as_deref().into()),
                ("stroke-width", p.stroke_width.into()),
            ],
        );
        draw_text(&mut w, &p.text, &point_text[i], point_ink.as_deref());
        w.close();
    }
    w.close();

    // `drawAxisLabels`
    w.open("g", &[("class", "labels".into())]);
    for (a, p) in l.axis_labels.iter().zip(&axis_text) {
        let data_id = format!(
            "{}-axis-{}",
            if a.x { "x" } else { "y" },
            if a.end { "end" } else { "start" }
        );
        w.open(
            "g",
            &[
                ("class", "label".into()),
                ("data-id", data_id.as_str().into()),
                ("data-ast", a.ast.as_str().into()),
            ],
        );
        let ink = if a.x { &x_ink } else { &y_ink };
        draw_text(&mut w, &a.text, p, ink.as_deref());
        w.close();
    }
    w.close();

    // `drawTitle`
    match (&l.title, &title_text) {
        (Some((ast, at)), Some(p)) => {
            w.open(
                "g",
                &[
                    ("class", "title".into()),
                    ("data-id", "title".into()),
                    ("data-ast", ast.as_deref().into()),
                ],
            );
            draw_text(&mut w, at, p, title_ink.as_deref());
            w.close();
        }
        _ => {
            w.open("g", &[("class", "title".into())]);
            w.close();
        }
    }
    w.close();
    w.close();
    w.finish()
}

/// `drawText`: a label at its anchor, `translate(x, y) rotate(r)`.
fn draw_text(w: &mut SvgWriter, at: &Anchor, p: &Placed, fill: Option<&str>) {
    let label = &p.label;
    if label.lines.is_empty() {
        return;
    }
    let transform = format!("{} {}", translate(at.x, at.y), rotate(at.rotation, None));
    let plain = (label.lines.len() == 1 && label.lines[0].len() == 1)
        .then(|| &label.lines[0][0])
        .filter(|r| r.is_plain());
    if let Some(run) = plain {
        w.open(
            "text",
            &[
                ("x", 0.0.into()),
                ("y", (0.0 - p.lift).into()),
                ("fill", fill.into()),
                ("font-size", at.font_size.into()),
                (
                    "dominant-baseline",
                    if at.hanging { "hanging" } else { "middle" }.into(),
                ),
                (
                    "text-anchor",
                    if at.start { "start" } else { "middle" }.into(),
                ),
                ("transform", transform.as_str().into()),
            ],
        );
        w.text(&run.text);
        w.close();
        return;
    }
    let attrs = [
        ("fill", fill.into()),
        ("font-size", at.font_size.into()),
        ("transform", transform.as_str().into()),
    ];
    let cy = (if at.hanging { label.height / 2.0 } else { 0.0 }) - p.lift;
    if at.start {
        w.label_with(label, true, label.width / 2.0, cy, &attrs);
    } else {
        w.label(label, 0.0, cy, &attrs);
    }
}
