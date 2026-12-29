//! The quadrant layout. Ports `src/layout/{layout,types}.ts` and `src/config.ts` of
//! `@mermaid-js/diagram-quadrant`: v12's `quadrantBuilder.ts` `build()` over the checked
//! `quadrantChart` options.

use super::{QuadrantModel, QuadrantText, Styles};
use crate::v13::core::config::value::Value;
use crate::v13::core::config::{ConfigExt, Map};
use crate::v13::diagrams::chart_kit::{config_range, js_number_of};

/// `QuadrantLayoutConfig`.
pub(super) struct Config {
    pub chart_width: f64,
    pub chart_height: f64,
    pub title_font_size: f64,
    pub title_padding: f64,
    pub quadrant_padding: f64,
    pub x_axis_label_padding: f64,
    pub y_axis_label_padding: f64,
    pub x_axis_label_font_size: f64,
    pub y_axis_label_font_size: f64,
    pub quadrant_label_font_size: f64,
    pub quadrant_text_top_padding: f64,
    pub point_text_padding: f64,
    pub point_label_font_size: f64,
    pub point_radius: f64,
    pub quadrant_internal_border_stroke_width: f64,
    pub quadrant_external_border_stroke_width: f64,
    /// `xAxisPosition` is `top`.
    pub x_top: bool,
    /// `yAxisPosition` is `left`.
    pub y_left: bool,
}

/// `quadrantLayoutConfig`.
pub(super) fn config_of(c: &Map) -> Config {
    let n =
        |key: &str, d: f64| config_range(c, &format!("quadrantChart.{key}"), d, 0.0, f64::INFINITY);
    let side = |key: &str, a: &str, b: &str, d: bool| match c.at(&format!("quadrantChart.{key}")) {
        Some(Value::Str(s)) if s == a => true,
        Some(Value::Str(s)) if s == b => false,
        _ => d,
    };
    Config {
        chart_width: n("chartWidth", 500.0),
        chart_height: n("chartHeight", 500.0),
        title_font_size: n("titleFontSize", 20.0),
        title_padding: n("titlePadding", 10.0),
        quadrant_padding: n("quadrantPadding", 5.0),
        x_axis_label_padding: n("xAxisLabelPadding", 5.0),
        y_axis_label_padding: n("yAxisLabelPadding", 5.0),
        x_axis_label_font_size: n("xAxisLabelFontSize", 16.0),
        y_axis_label_font_size: n("yAxisLabelFontSize", 16.0),
        quadrant_label_font_size: n("quadrantLabelFontSize", 16.0),
        quadrant_text_top_padding: n("quadrantTextTopPadding", 5.0),
        point_text_padding: n("pointTextPadding", 5.0),
        point_label_font_size: n("pointLabelFontSize", 12.0),
        point_radius: n("pointRadius", 5.0),
        quadrant_internal_border_stroke_width: n("quadrantInternalBorderStrokeWidth", 1.0),
        quadrant_external_border_stroke_width: n("quadrantExternalBorderStrokeWidth", 2.0),
        x_top: side("xAxisPosition", "top", "bottom", true),
        y_left: side("yAxisPosition", "left", "right", true),
    }
}

/// `QuadrantTextAnchor`.
#[derive(Debug, Clone)]
pub(super) struct Anchor {
    pub label: QuadrantText,
    pub x: f64,
    pub y: f64,
    pub font_size: f64,
    /// `text-anchor` is `start` (else `middle`).
    pub start: bool,
    /// `dominant-baseline` is `hanging` (else `middle`).
    pub hanging: bool,
    pub rotation: f64,
    pub wrap_width: f64,
}

/// `QuadrantRect`.
pub(super) struct Rect {
    pub quadrant: usize,
    pub ast: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: Anchor,
}

/// `QuadrantBorder`.
pub(super) struct Border {
    pub external: bool,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub stroke_width: f64,
}

/// `QuadrantAxisLabel`.
pub(super) struct AxisLabel {
    pub x: bool,
    pub end: bool,
    /// Above or left of the square.
    pub before: bool,
    /// Above the square (an x-axis label on top).
    pub top: bool,
    pub ast: String,
    pub text: Anchor,
}

/// `QuadrantLayoutPoint`.
pub(super) struct Point {
    /// Index in the model's points.
    pub index: usize,
    pub cx: f64,
    pub cy: f64,
    pub radius: f64,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub stroke_width: f64,
    pub text: Anchor,
}

/// `QuadrantLayout`.
pub(super) struct Layout {
    pub width: f64,
    pub height: f64,
    pub quadrants: Vec<Rect>,
    pub borders: Vec<Border>,
    pub axis_labels: Vec<AxisLabel>,
    pub points: Vec<Point>,
    pub title: Option<(Option<String>, Anchor)>,
}

const WRAP_RATIO: f64 = 0.9;
const Y_LABEL_ROTATION: f64 = -90.0;

struct Square {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    title_space: f64,
}

fn shown(t: Option<&QuadrantText>) -> Option<&QuadrantText> {
    t.filter(|t| !t.text.is_empty())
}

fn anchor(label: QuadrantText, x: f64, y: f64, font_size: f64) -> Anchor {
    Anchor {
        label,
        x,
        y,
        font_size,
        start: false,
        hanging: true,
        rotation: 0.0,
        wrap_width: f64::INFINITY,
    }
}

/// `coordinate`: the lexed text as `+text`, when in [0, 1].
fn coordinate(text: &str) -> f64 {
    let v = js_number_of(text);
    if (0.0..=1.0).contains(&v) {
        v
    } else {
        f64::NAN
    }
}

fn scale(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

fn hex(c: &str) -> String {
    if c.starts_with('#') {
        c.to_string()
    } else {
        format!("#{c}")
    }
}

/// `layoutQuadrant`.
pub(super) fn layout(model: &QuadrantModel, c: &Config) -> Layout {
    let has_points = !model.points.is_empty();
    let axis_shown = |a: Option<&super::QuadrantAxis>| {
        a.is_some_and(|a| shown(a.start.as_ref()).is_some() || shown(a.end.as_ref()).is_some())
    };
    let show_x = axis_shown(model.x_axis.as_ref());
    let show_y = axis_shown(model.y_axis.as_ref());
    let title = model.title.as_deref().unwrap_or("");
    let show_title = !title.is_empty();
    let x_top = !has_points && c.x_top;

    // `square`
    let x_space = if show_x {
        c.x_axis_label_padding * 2.0 + c.x_axis_label_font_size
    } else {
        0.0
    };
    let y_space = if show_y {
        c.y_axis_label_padding * 2.0 + c.y_axis_label_font_size
    } else {
        0.0
    };
    let (x_top_space, x_bottom_space) = if x_top {
        (x_space, 0.0)
    } else {
        (0.0, x_space)
    };
    let (y_left_space, y_right_space) = if c.y_left {
        (y_space, 0.0)
    } else {
        (0.0, y_space)
    };
    let title_space = if show_title {
        c.title_font_size + c.title_padding * 2.0
    } else {
        0.0
    };
    let s = Square {
        left: c.quadrant_padding + y_left_space,
        top: c.quadrant_padding + x_top_space + title_space,
        width: (c.chart_width - c.quadrant_padding * 2.0 - y_left_space - y_right_space).max(0.0),
        height: (c.chart_height
            - c.quadrant_padding * 2.0
            - x_top_space
            - x_bottom_space
            - title_space)
            .max(0.0),
        title_space,
    };

    // `quadrants`
    let half_w = s.width / 2.0;
    let half_h = s.height / 2.0;
    let corners = [
        (s.left + half_w, s.top),
        (s.left, s.top),
        (s.left, s.top + half_h),
        (s.left + half_w, s.top + half_h),
    ];
    let quadrants = corners
        .iter()
        .enumerate()
        .map(|(i, &(x, y))| {
            let label = model.quadrants[i].as_ref();
            Rect {
                quadrant: i + 1,
                ast: label.map(|l| l.0.clone()),
                x,
                y,
                width: half_w,
                height: half_h,
                text: Anchor {
                    hanging: has_points,
                    wrap_width: half_w * WRAP_RATIO,
                    ..anchor(
                        label.map(|l| l.1.clone()).unwrap_or_default(),
                        x + half_w / 2.0,
                        if has_points {
                            y + c.quadrant_text_top_padding
                        } else {
                            y + half_h / 2.0
                        },
                        c.quadrant_label_font_size,
                    )
                },
            }
        })
        .collect();

    // `borders`
    let half = c.quadrant_external_border_stroke_width / 2.0;
    let right = s.left + s.width;
    let bottom = s.top + s.height;
    let mid_x = s.left + s.width / 2.0;
    let mid_y = s.top + s.height / 2.0;
    let line = |external: bool, x1: f64, y1: f64, x2: f64, y2: f64| Border {
        external,
        x1,
        y1,
        x2,
        y2,
        stroke_width: if external {
            c.quadrant_external_border_stroke_width
        } else {
            c.quadrant_internal_border_stroke_width
        },
    };
    let borders = vec![
        line(true, s.left - half, s.top, right + half, s.top),
        line(true, right, s.top + half, right, bottom - half),
        line(true, s.left - half, bottom, right + half, bottom),
        line(true, s.left, s.top + half, s.left, bottom - half),
        line(false, mid_x, s.top + half, mid_x, bottom - half),
        line(false, s.left + half, mid_y, right - half, mid_y),
    ];

    // `axisLabels`
    let mut axis_labels = Vec::new();
    if let Some(x) = &model.x_axis {
        let middle = shown(x.end.as_ref()).is_some();
        let wrap_width = if middle { half_w } else { s.width } * WRAP_RATIO;
        let y = if x_top {
            c.x_axis_label_padding + s.title_space
        } else {
            c.x_axis_label_padding + s.top + s.height + c.quadrant_padding
        };
        let mut at = |label: &QuadrantText, end: bool, from: f64| {
            axis_labels.push(AxisLabel {
                x: true,
                end,
                before: x_top,
                top: x_top,
                ast: if end {
                    format!("{}/end", x.ast)
                } else {
                    x.ast.clone()
                },
                text: Anchor {
                    start: !middle,
                    wrap_width,
                    ..anchor(
                        label.clone(),
                        from + if middle { half_w / 2.0 } else { 0.0 },
                        y,
                        c.x_axis_label_font_size,
                    )
                },
            });
        };
        if let Some(t) = shown(x.start.as_ref()) {
            at(t, false, s.left);
        }
        if let Some(t) = shown(x.end.as_ref()) {
            at(t, true, s.left + half_w);
        }
    }
    if let Some(y) = &model.y_axis {
        let middle = shown(y.end.as_ref()).is_some();
        let wrap_width = if middle { half_h } else { s.height } * WRAP_RATIO;
        let x_at = if c.y_left {
            c.y_axis_label_padding
        } else {
            c.y_axis_label_padding + s.left + s.width + c.quadrant_padding
        };
        let mut at = |label: &QuadrantText, end: bool, from: f64| {
            axis_labels.push(AxisLabel {
                x: false,
                end,
                before: c.y_left,
                top: false,
                ast: if end {
                    format!("{}/end", y.ast)
                } else {
                    y.ast.clone()
                },
                text: Anchor {
                    start: !middle,
                    rotation: Y_LABEL_ROTATION,
                    wrap_width,
                    ..anchor(
                        label.clone(),
                        x_at,
                        from - if middle { half_h / 2.0 } else { 0.0 },
                        c.y_axis_label_font_size,
                    )
                },
            });
        };
        if let Some(t) = shown(y.start.as_ref()) {
            at(t, false, s.top + s.height);
        }
        if let Some(t) = shown(y.end.as_ref()) {
            at(t, true, s.top + half_h);
        }
    }

    // `points`
    let mut points = Vec::new();
    for (index, p) in model.points.iter().enumerate() {
        let tx = coordinate(&p.x);
        let ty = coordinate(&p.y);
        if tx.is_nan() || ty.is_nan() {
            continue;
        }
        let cls = p.class_name.as_ref().and_then(|n| model.classes.get(n));
        let pick = |f: fn(&Styles) -> Option<f64>| f(&p.styles).or_else(|| cls.and_then(f));
        let pick_s = |f: fn(&Styles) -> Option<&String>| {
            f(&p.styles).or_else(|| cls.and_then(f)).map(|c| hex(c))
        };
        let cx = scale(s.left, s.left + s.width, tx);
        let cy = scale(s.top + s.height, s.top, ty);
        points.push(Point {
            index,
            cx,
            cy,
            radius: pick(|s| s.radius).unwrap_or(c.point_radius),
            fill: pick_s(|s| s.color.as_ref()),
            stroke: pick_s(|s| s.stroke_color.as_ref()),
            stroke_width: pick(|s| s.stroke_width).unwrap_or(0.0),
            text: anchor(
                p.label.clone(),
                cx,
                cy + c.point_text_padding,
                c.point_label_font_size,
            ),
        });
    }

    let title = show_title.then(|| {
        (
            model.title_ast.clone(),
            anchor(
                QuadrantText {
                    text: title.to_string(),
                    markdown: false,
                    trailing_arrow: false,
                },
                c.chart_width / 2.0,
                c.title_padding,
                c.title_font_size,
            ),
        )
    });
    Layout {
        width: c.chart_width,
        height: c.chart_height,
        quadrants,
        borders,
        axis_labels,
        points,
        title,
    }
}
