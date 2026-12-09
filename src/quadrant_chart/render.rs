//! Mermaid 12.3's `quadrantRenderer` and `QuadrantBuilder`: the same DOM,
//! attribute order and number arithmetic.

use super::{PointStyle, Quadrant};
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom, NodeId};
use crate::styles::{stylesheet, user_styles, StyleOptions};
use crate::theme::{Theme, V};
use crate::RenderOptions;

/// A text of the chart, as the builder lays it out.
struct Text<'a> {
    text: &'a str,
    fill: String,
    x: f64,
    y: f64,
    font_size: f64,
    /// `verticalPos === 'left'`: anchored at the start rather than the middle.
    left: bool,
    /// `horizontalPos === 'top'`: hanging rather than middle baseline.
    top: bool,
    rotation: f64,
}

impl Text<'_> {
    fn draw(&self, dom: &mut Dom, parent: NodeId) {
        let t = dom.append(parent, "text");
        dom.attr(t, "x", "0")
            .attr(t, "y", "0")
            .attr(t, "fill", self.fill.clone())
            .num(t, "font-size", self.font_size)
            .attr(
                t,
                "dominant-baseline",
                if self.top { "hanging" } else { "middle" },
            )
            .attr(t, "text-anchor", if self.left { "start" } else { "middle" })
            .attr(
                t,
                "transform",
                format!(
                    "translate({}, {}) rotate({})",
                    js_num(self.x),
                    js_num(self.y),
                    js_num(self.rotation)
                ),
            )
            .text(t, self.text.to_string());
    }
}

/// d3's `scaleLinear().domain([0, 1]).range([a, b])`.
fn scale(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

/// Renders a quadrant chart to a standalone SVG, as Mermaid 12.3.
pub fn render(chart: &Quadrant, options: &RenderOptions) -> String {
    let config = &chart.config;
    let raw = config.raw.as_ref();
    let setting = |name: &str| raw.and_then(|r| r.path(&format!("quadrantChart.{name}")));
    let number =
        |name: &str, default: f64| setting(name).and_then(Value::as_f64).unwrap_or(default);
    let theme = Theme::resolve(config, "quadrantChart");
    let tv = |name: &str| match theme.get(name) {
        V::Undef => "undefined".to_string(),
        v => v.to_js_string(),
    };
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    let css = stylesheet(&style_options, "", &user_styles(config));

    let width = number("chartWidth", 500.0);
    let height = number("chartHeight", 500.0);
    let title_padding = number("titlePadding", 10.0);
    let title_font_size = number("titleFontSize", 20.0);
    let quadrant_padding = number("quadrantPadding", 5.0);
    let x_label_padding = number("xAxisLabelPadding", 5.0);
    let y_label_padding = number("yAxisLabelPadding", 5.0);
    let x_label_font_size = number("xAxisLabelFontSize", 16.0);
    let y_label_font_size = number("yAxisLabelFontSize", 16.0);
    let quadrant_label_font_size = number("quadrantLabelFontSize", 16.0);
    let quadrant_text_top_padding = number("quadrantTextTopPadding", 5.0);
    let point_text_padding = number("pointTextPadding", 5.0);
    let point_label_font_size = number("pointLabelFontSize", 12.0);
    let point_radius = number("pointRadius", 5.0);
    let internal_border = number("quadrantInternalBorderStrokeWidth", 1.0);
    let external_border = number("quadrantExternalBorderStrokeWidth", 2.0);
    let y_axis_position = setting("yAxisPosition")
        .and_then(Value::as_str)
        .unwrap_or("left");
    let x_axis_config = setting("xAxisPosition")
        .and_then(Value::as_str)
        .unwrap_or("top");

    let mut dom = doc::root(id);
    let group = dom.append(Dom::ROOT, "g");
    dom.attr(group, "class", "main");
    let use_max_width = setting("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    doc::configure_size(&mut dom, js_num(height), js_num(width), use_max_width);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("0 0 {} {}", js_num(width), js_num(height)),
    );

    // `build()`
    let [x_left, x_right] = &chart.x_axis;
    let [y_bottom, y_top] = &chart.y_axis;
    let show_x = !x_left.is_empty() || !x_right.is_empty();
    let show_y = !y_top.is_empty() || !y_bottom.is_empty();
    let show_title = !chart.title.is_empty();
    let x_axis_position = if chart.points.is_empty() {
        x_axis_config
    } else {
        "bottom"
    };

    // `calculateSpace`
    let x_space = x_label_padding * 2.0 + x_label_font_size;
    let x_top = if x_axis_position == "top" && show_x {
        x_space
    } else {
        0.0
    };
    let x_bottom = if x_axis_position == "bottom" && show_x {
        x_space
    } else {
        0.0
    };
    let y_space = y_label_padding * 2.0 + y_label_font_size;
    let y_left = if y_axis_position == "left" && show_y {
        y_space
    } else {
        0.0
    };
    let y_right = if y_axis_position == "right" && show_y {
        y_space
    } else {
        0.0
    };
    let title_top = if show_title {
        title_font_size + title_padding * 2.0
    } else {
        0.0
    };
    let q_left = quadrant_padding + y_left;
    let q_top = quadrant_padding + x_top + title_top;
    let q_width = width - quadrant_padding * 2.0 - y_left - y_right;
    let q_height = height - quadrant_padding * 2.0 - x_top - x_bottom - title_top;
    let q_half_width = q_width / 2.0;
    let q_half_height = q_height / 2.0;

    let quadrants_group = dom.append(group, "g");
    dom.attr(quadrants_group, "class", "quadrants");
    let border_group = dom.append(group, "g");
    dom.attr(border_group, "class", "border");
    let points_group = dom.append(group, "g");
    dom.attr(points_group, "class", "data-points");
    let labels_group = dom.append(group, "g");
    dom.attr(labels_group, "class", "labels");
    let title_group = dom.append(group, "g");
    dom.attr(title_group, "class", "title");

    if show_title {
        Text {
            text: &chart.title,
            fill: tv("quadrantTitleFill"),
            x: width / 2.0,
            y: title_padding,
            font_size: title_font_size,
            left: false,
            top: true,
            rotation: 0.0,
        }
        .draw(&mut dom, title_group);
    }

    // `getBorders`
    let half = external_border / 2.0;
    let external = tv("quadrantExternalBorderStrokeFill");
    let internal = tv("quadrantInternalBorderStrokeFill");
    let q_right = q_left + q_width;
    let q_bottom = q_top + q_height;
    for (stroke, stroke_width, [x1, y1, x2, y2]) in [
        (
            &external,
            external_border,
            [q_left - half, q_top, q_right + half, q_top],
        ),
        (
            &external,
            external_border,
            [q_right, q_top + half, q_right, q_bottom - half],
        ),
        (
            &external,
            external_border,
            [q_left - half, q_bottom, q_right + half, q_bottom],
        ),
        (
            &external,
            external_border,
            [q_left, q_top + half, q_left, q_bottom - half],
        ),
        (
            &internal,
            internal_border,
            [
                q_left + q_half_width,
                q_top + half,
                q_left + q_half_width,
                q_bottom - half,
            ],
        ),
        (
            &internal,
            internal_border,
            [
                q_left + half,
                q_top + q_half_height,
                q_right - half,
                q_top + q_half_height,
            ],
        ),
    ] {
        let line = dom.append(border_group, "line");
        dom.num(line, "x1", x1)
            .num(line, "y1", y1)
            .num(line, "x2", x2)
            .num(line, "y2", y2)
            .style(line, "stroke", stroke)
            .style(line, "stroke-width", &js_num(stroke_width));
    }

    // `getQuadrants`
    for (i, (x, y)) in [
        (q_left + q_half_width, q_top),
        (q_left, q_top),
        (q_left, q_top + q_half_height),
        (q_left + q_half_width, q_top + q_half_height),
    ]
    .into_iter()
    .enumerate()
    {
        let n = i + 1;
        let g = dom.append(quadrants_group, "g");
        dom.attr(g, "class", "quadrant");
        let rect = dom.append(g, "rect");
        dom.num(rect, "x", x)
            .num(rect, "y", y)
            .num(rect, "width", q_half_width)
            .num(rect, "height", q_half_height)
            .attr(rect, "fill", tv(&format!("quadrant{n}Fill")));
        let (text_y, top) = if chart.points.is_empty() {
            (y + q_half_height / 2.0, false)
        } else {
            (y + quadrant_text_top_padding, true)
        };
        Text {
            text: &chart.quadrants[i],
            fill: tv(&format!("quadrant{n}TextFill")),
            x: x + q_half_width / 2.0,
            y: text_y,
            font_size: quadrant_label_font_size,
            left: false,
            top,
            rotation: 0.0,
        }
        .draw(&mut dom, g);
    }

    // `getAxisLabels`
    let x_middle = !x_right.is_empty();
    let y_middle = !y_top.is_empty();
    let x_label_y = if x_axis_position == "top" {
        x_label_padding + title_top
    } else {
        x_label_padding + q_top + q_height + quadrant_padding
    };
    let y_label_x = if y_axis_position == "left" {
        y_label_padding
    } else {
        y_label_padding + q_left + q_width + quadrant_padding
    };
    let x_shift = if x_middle { q_half_width / 2.0 } else { 0.0 };
    let y_shift = if y_middle { q_half_height / 2.0 } else { 0.0 };
    let x_fill = tv("quadrantXAxisTextFill");
    let y_fill = tv("quadrantYAxisTextFill");
    let mut labels = Vec::new();
    if show_x {
        for (text, x) in [
            (x_left, q_left + x_shift),
            (x_right, q_left + q_half_width + x_shift),
        ] {
            if !text.is_empty() {
                labels.push(Text {
                    text,
                    fill: x_fill.clone(),
                    x,
                    y: x_label_y,
                    font_size: x_label_font_size,
                    left: !x_middle,
                    top: true,
                    rotation: 0.0,
                });
            }
        }
    }
    if show_y {
        for (text, y) in [
            (y_bottom, q_top + q_height - y_shift),
            (y_top, q_top + q_half_height - y_shift),
        ] {
            if !text.is_empty() {
                labels.push(Text {
                    text,
                    fill: y_fill.clone(),
                    x: y_label_x,
                    y,
                    font_size: y_label_font_size,
                    left: !y_middle,
                    top: true,
                    rotation: -90.0,
                });
            }
        }
    }
    for label in &labels {
        let g = dom.append(labels_group, "g");
        dom.attr(g, "class", "label");
        label.draw(&mut dom, g);
    }

    // `getQuadrantPoints`
    let point_fill = tv("quadrantPointFill");
    let point_text_fill = tv("quadrantPointTextFill");
    for point in &chart.points {
        let class = point.class.as_ref().and_then(|c| chart.classes.get(c));
        let pick =
            |f: fn(&PointStyle) -> Option<String>| f(&point.style).or_else(|| class.and_then(f));
        let x = scale(q_left, q_width + q_left, point.x);
        let y = scale(q_height + q_top, q_top, point.y);
        let fill = pick(|s| s.color.clone()).unwrap_or_else(|| point_fill.clone());
        let radius = point
            .style
            .radius
            .or_else(|| class.and_then(|s| s.radius))
            .map_or(point_radius, f64::from);
        let stroke = pick(|s| s.stroke_color.clone()).unwrap_or_else(|| point_fill.clone());
        let stroke_width = point
            .style
            .stroke_width
            .or_else(|| class.and_then(|s| s.stroke_width))
            .map_or_else(|| "0px".to_string(), |w| format!("{w}px"));
        let g = dom.append(points_group, "g");
        dom.attr(g, "class", "data-point");
        let circle = dom.append(g, "circle");
        dom.num(circle, "cx", x)
            .num(circle, "cy", y)
            .num(circle, "r", radius)
            .attr(circle, "fill", fill)
            .attr(circle, "stroke", stroke)
            .attr(circle, "stroke-width", stroke_width);
        Text {
            text: &point.label,
            fill: point_text_fill.clone(),
            x,
            y: y + point_text_padding,
            font_size: point_label_font_size,
            left: false,
            top: true,
            rotation: 0.0,
        }
        .draw(&mut dom, g);
    }

    let acc_title = Some(chart.acc_title.as_str());
    let acc_descr = Some(chart.acc_description.as_str());
    doc::finish(dom, id, "quadrantChart", acc_title, acc_descr, css)
}
