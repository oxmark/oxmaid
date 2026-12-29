//! Draws a laid-out XY chart. Ports `src/render/{render,paint}.ts` of
//! `@mermaid-js/diagram-xychart`.

use super::layout::{layout, Anchor, AxisLayout, Baseline, PlotLayout, Position, Segment, XyText};
use super::XyChartModel;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::escape::num_into;
use crate::v13::core::svg::writer::{set_attr, Attr, Attrs};
use crate::v13::core::svg::{rotate, translate, SvgWriter};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};

const CURRENT_COLOR: &str = "currentColor";

/// One axis's colours: title, label, tick, line.
struct AxisPaints {
    title: String,
    label: String,
    tick: String,
    line: String,
}

fn axis_paints(ctx: &RenderContext<'_>, a: &AxisLayout, names: [&str; 4]) -> AxisPaints {
    let paint = |drawn: bool, name: &str| {
        if drawn {
            ctx.theme.color(name)
        } else {
            CURRENT_COLOR.to_string()
        }
    };
    AxisPaints {
        title: paint(a.title.is_some(), names[0]),
        label: paint(a.ticks.iter().any(|t| t.label.is_some()), names[1]),
        tick: paint(a.ticks.iter().any(|t| t.line.is_some()), names[2]),
        line: paint(a.line.is_some(), names[3]),
    }
}

fn is_outside(t: &XyText, plot_outside: bool) -> bool {
    t.outside.unwrap_or(plot_outside)
}

/// `layoutXyChart`, then `renderXyChart`.
pub(crate) fn render(model: &XyChartModel, ctx: &RenderContext<'_>) -> String {
    let theme = &ctx.theme;
    let family = theme.value("fontFamily");
    let line_width = theme.number("xyChartLineWidth");
    let l = layout(
        model,
        ctx.config,
        &ctx.measurer,
        &ctx.inline,
        family,
        line_width,
    );

    // `paints`, in its read order.
    let palette = theme.palette("xyChartPlotColorPalette");
    let labelled = |outside: bool| {
        l.plots.iter().any(|p| match p {
            PlotLayout::Bar {
                data_labels,
                outside: o,
                ..
            } => data_labels.iter().any(|t| is_outside(t, *o) == outside),
            PlotLayout::Line { .. } => false,
        })
    };
    let bar_stroke_width = if l.plots.iter().any(|p| matches!(p, PlotLayout::Bar { .. })) {
        theme.number("xyChartBarStrokeWidth")
    } else {
        0.0
    };
    let bar_stroke =
        (bar_stroke_width > 0.0).then(|| (theme.color("xyChartBarStrokeColor"), bar_stroke_width));
    let background = theme.color("xyChartBackgroundColor");
    let title_paint = if l.title.is_some() {
        theme.color("xyChartTitleColor")
    } else {
        CURRENT_COLOR.to_string()
    };
    let data_label = if labelled(false) {
        theme.color("xyChartDataLabelColor")
    } else {
        CURRENT_COLOR.to_string()
    };
    let data_label_outside = if labelled(true) {
        theme.color("xyChartDataLabelOutsideColor")
    } else {
        CURRENT_COLOR.to_string()
    };
    let legend_text = if l.legend.is_some() {
        theme.color("xyChartLegendTextColor")
    } else {
        CURRENT_COLOR.to_string()
    };
    let x_paints = axis_paints(
        ctx,
        &l.x_axis,
        [
            "xyChartXAxisTitleColor",
            "xyChartXAxisLabelColor",
            "xyChartXAxisTickColor",
            "xyChartXAxisLineColor",
        ],
    );
    let y_paints = axis_paints(
        ctx,
        &l.y_axis,
        [
            "xyChartYAxisTitleColor",
            "xyChartYAxisLabelColor",
            "xyChartYAxisTickColor",
            "xyChartYAxisLineColor",
        ],
    );
    let plot_color = |index: usize| -> String {
        if palette.is_empty() {
            CURRENT_COLOR.to_string()
        } else {
            palette[index % palette.len()].clone()
        }
    };

    // `openRoot`.
    let font = theme.font("fontFamily");
    let mut w = SvgWriter::new();
    let b = l.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "xychart",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: l.use_max_width,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[("font-family", font.as_str().into())],
        },
    );
    w.open("g", &[("class", "main".into())]);
    w.leaf(
        "rect",
        &[
            ("width", l.width.into()),
            ("height", l.height.into()),
            ("class", "background".into()),
            ("fill", background.as_str().into()),
        ],
    );
    if let Some(t) = &l.title {
        w.open(
            "g",
            &[
                ("class", "chart-title".into()),
                ("data-ast", model.title_ast.as_deref().into()),
            ],
        );
        draw_text(&mut w, t, &[("fill", title_paint.as_str().into())]);
        w.close();
    }

    // `drawPlots`.
    if !l.plots.is_empty() {
        w.open("g", &[("class", "plot".into())]);
        for p in &l.plots {
            match p {
                PlotLayout::Bar {
                    index,
                    ast,
                    bars,
                    data_labels,
                    outside,
                } => {
                    let fill = plot_color(*index);
                    let class = format!("bar-plot-{index}");
                    w.open(
                        "g",
                        &[
                            ("class", class.as_str().into()),
                            ("data-ast", ast.as_str().into()),
                        ],
                    );
                    for bar in bars {
                        let mut attrs: Attrs<'_> = vec![
                            ("x", bar.x.into()),
                            ("y", bar.y.into()),
                            ("width", bar.width.into()),
                            ("height", bar.height.into()),
                            ("fill", fill.as_str().into()),
                            ("stroke", fill.as_str().into()),
                            ("stroke-width", 0.0.into()),
                        ];
                        if let Some((s, sw)) = &bar_stroke {
                            set_attr(&mut attrs, "stroke", s.as_str().into());
                            set_attr(&mut attrs, "stroke-width", (*sw).into());
                        }
                        attrs.push(("data-id", ast.as_str().into()));
                        w.leaf("rect", &attrs);
                    }
                    for t in data_labels {
                        let ink = if is_outside(t, *outside) {
                            &data_label_outside
                        } else {
                            &data_label
                        };
                        draw_text(
                            &mut w,
                            t,
                            &[
                                ("fill", ink.as_str().into()),
                                ("data-id", ast.as_str().into()),
                            ],
                        );
                    }
                    w.close();
                }
                PlotLayout::Line {
                    index,
                    ast,
                    path,
                    stroke_width,
                    point_labels,
                    ..
                } => {
                    let stroke = plot_color(*index);
                    let class = format!("line-plot-{index}");
                    w.open(
                        "g",
                        &[
                            ("class", class.as_str().into()),
                            ("data-ast", ast.as_str().into()),
                        ],
                    );
                    if !path.is_empty() {
                        w.leaf(
                            "path",
                            &[
                                ("d", path.as_str().into()),
                                ("fill", "none".into()),
                                ("stroke", stroke.as_str().into()),
                                ("stroke-width", (*stroke_width).into()),
                                ("data-id", ast.as_str().into()),
                            ],
                        );
                    }
                    if !point_labels.is_empty() {
                        w.open("g", &[("class", "labels".into())]);
                        for t in point_labels {
                            draw_text(
                                &mut w,
                                t,
                                &[
                                    ("fill", stroke.as_str().into()),
                                    ("data-id", ast.as_str().into()),
                                ],
                            );
                        }
                        w.close();
                    }
                    w.close();
                }
            }
        }
        w.close();
    }

    // `drawLegend`.
    if let Some(rows) = &l.legend {
        w.open("g", &[("class", "legend".into())]);
        w.open("g", &[("class", "markers".into())]);
        for row in rows {
            let Some(s) = row.swatch else { continue };
            let fill = plot_color(row.index);
            let mut attrs: Attrs<'_> = vec![
                ("x", s.x.into()),
                ("y", s.y.into()),
                ("width", s.width.into()),
                ("height", s.height.into()),
                ("fill", fill.as_str().into()),
                ("stroke", fill.as_str().into()),
                ("stroke-width", 0.0.into()),
            ];
            if let Some((st, sw)) = &bar_stroke {
                set_attr(&mut attrs, "stroke", st.as_str().into());
                set_attr(&mut attrs, "stroke-width", (*sw).into());
            }
            attrs.push(("data-id", row.ast.as_str().into()));
            w.leaf("rect", &attrs);
        }
        for row in rows {
            let Some(s) = row.stroke else { continue };
            let d = segment_path(&s);
            let stroke = plot_color(row.index);
            w.leaf(
                "path",
                &[
                    ("d", d.as_str().into()),
                    ("fill", "none".into()),
                    ("stroke", stroke.as_str().into()),
                    ("stroke-width", row.stroke_width.into()),
                    ("data-id", row.ast.as_str().into()),
                ],
            );
        }
        w.close();
        w.open("g", &[("class", "label".into())]);
        for row in rows {
            draw_text(
                &mut w,
                &row.label,
                &[
                    ("fill", legend_text.as_str().into()),
                    ("data-id", row.ast.as_str().into()),
                ],
            );
        }
        w.close();
        w.close();
    }
    draw_axis(&mut w, &l.x_axis, &x_paints);
    draw_axis(&mut w, &l.y_axis, &y_paints);
    w.close();
    w.close();
    w.finish()
}

/// `M x1,y1 L x2,y2`.
fn segment_path(s: &Segment) -> String {
    let mut d = String::from("M");
    num_into(&mut d, s.x1);
    d.push(',');
    num_into(&mut d, s.y1);
    d.push('L');
    num_into(&mut d, s.x2);
    d.push(',');
    num_into(&mut d, s.y2);
    d
}

fn draw_axis(w: &mut SvgWriter, a: &AxisLayout, paint: &AxisPaints) {
    let labels: Vec<&XyText> = a.ticks.iter().filter_map(|t| t.label.as_ref()).collect();
    let ticks: Vec<&Segment> = a.ticks.iter().filter_map(|t| t.line.as_ref()).collect();
    if a.line.is_none() && labels.is_empty() && ticks.is_empty() && a.title.is_none() {
        return;
    }
    let position = match a.position {
        Position::Bottom => "bottom",
        Position::Left => "left",
        Position::Top => "top",
    };
    let class = format!("{position}-axis");
    w.open(
        "g",
        &[
            ("class", class.as_str().into()),
            ("data-ast", a.ast.as_deref().into()),
        ],
    );
    if let Some(s) = &a.line {
        let class = if a.position == Position::Left {
            "axisl-line"
        } else {
            "axis-line"
        };
        w.open("g", &[("class", class.into())]);
        let d = segment_path(s);
        w.leaf(
            "path",
            &[
                ("d", d.as_str().into()),
                ("fill", "none".into()),
                ("stroke", paint.line.as_str().into()),
                ("stroke-width", a.line_width.into()),
            ],
        );
        w.close();
    }
    if !labels.is_empty() {
        w.open("g", &[("class", "label".into())]);
        for t in labels {
            draw_text(w, t, &[("fill", paint.label.as_str().into())]);
        }
        w.close();
    }
    if !ticks.is_empty() {
        w.open("g", &[("class", "ticks".into())]);
        for s in ticks {
            let d = segment_path(s);
            w.leaf(
                "path",
                &[
                    ("d", d.as_str().into()),
                    ("fill", "none".into()),
                    ("stroke", paint.tick.as_str().into()),
                    ("stroke-width", a.tick_width.into()),
                ],
            );
        }
        w.close();
    }
    if let Some(t) = &a.title {
        w.open("g", &[("class", "title".into())]);
        draw_text(w, t, &[("fill", paint.title.as_str().into())]);
        w.close();
    }
    w.close();
}

/// `drawText`: one `<text>` for a plain text, else core's label writer.
fn draw_text(w: &mut SvgWriter, t: &XyText, attrs: &[(&str, Attr<'_>)]) {
    let transform = format!("{} {}", translate(t.x, t.y), rotate(t.rotation, None));
    let plain: Option<&str> = match &t.label {
        None => Some(&t.text),
        Some(label) => {
            if label.lines.is_empty() || (label.lines.len() == 1 && label.lines[0].is_empty()) {
                Some("")
            } else if label.lines.len() == 1
                && label.lines[0].len() == 1
                && label.lines[0][0].is_plain()
                && !label.lines[0][0].is_box()
            {
                Some(&label.lines[0][0].text)
            } else {
                None
            }
        }
    };
    if let Some(text) = plain {
        let baseline = match t.baseline {
            Baseline::Top => "text-before-edge",
            Baseline::Hanging => "hanging",
            Baseline::Middle => "middle",
            Baseline::Alphabetic => "auto",
        };
        let mut a: Attrs<'_> = vec![("x", 0.0.into()), ("y", 0.0.into())];
        for (k, v) in attrs {
            a.push((k, v.clone()));
        }
        a.push(("font-size", t.size.into()));
        a.push(("dominant-baseline", baseline.into()));
        a.push(("text-anchor", anchor_name(t.anchor).into()));
        a.push(("transform", transform.as_str().into()));
        w.open("text", &a);
        w.text(text);
        w.close();
    } else if let Some(label) = &t.label {
        let b = t.bx;
        let cx = b.x - t.x + b.width / 2.0;
        let cy = b.y - t.y + b.height / 2.0;
        let mut a: Attrs<'_> = attrs.iter().map(|(k, v)| (*k, v.clone())).collect();
        a.push(("font-size", t.size.into()));
        a.push(("transform", transform.as_str().into()));
        let left = t.anchor == Anchor::Start || label.left;
        w.label_with(label, left, cx, cy, &a);
    }
}

fn anchor_name(a: Anchor) -> &'static str {
    match a {
        Anchor::Start => "start",
        Anchor::Middle => "middle",
        Anchor::End => "end",
    }
}
