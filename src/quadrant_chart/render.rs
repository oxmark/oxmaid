use super::Quadrant;
use crate::svg::{esc, num, safe_css_value};
use crate::RenderOptions;
use std::fmt::Write;

struct Colors {
    backgrounds: [&'static str; 4],
    labels: [&'static str; 4],
    stroke: &'static str,
}

fn palette(name: Option<&str>) -> Colors {
    let (backgrounds, labels, stroke) = match name {
        Some("dark" | "neo-dark" | "redux-dark" | "redux-dark-color") => (
            ["#1f2020", "#242525", "#292a2a", "#2e2f2f"],
            ["#e0dfdf", "#dbdada", "#d6d5d5", "#d1d0d0"],
            "#cccccc",
        ),
        Some("forest") => (
            ["#cde498", "#d2e99d", "#d7eea2", "#dcf3a7"],
            ["#321b67", "#2d1662", "#28115d", "#230c58"],
            "hsl(78.1578947368, 18.4615384615%, 64.5098039216%)",
        ),
        Some("neutral") => (
            ["#eee", "#f3f3f3", "#f8f8f8", "#fdfdfd"],
            ["#111111", "#0c0c0c", "#070707", "#020202"],
            "#d5d5d5",
        ),
        Some("base") => (
            ["#fff4dd", "#fff9e2", "#fffee7", "#ffffec"],
            ["#333", "#2e2e2e", "#292929", "#242424"],
            "hsl(40.5882352941, 60%, 83.3333333333%)",
        ),
        Some("neo") => (
            ["#ECECFE", "#f1f1ff", "#f6f6ff", "#fbfbff"],
            ["#333", "#2e2e2e", "#292929", "#242424"],
            "#b3b3b3",
        ),
        Some("redux" | "redux-color") => (
            ["#ECECFE", "#f1f1ff", "#f6f6ff", "#fbfbff"],
            ["#28253D", "#232038", "#1e1b33", "#19162e"],
            "#171717",
        ),
        _ => (
            ["#ECECFF", "#f1f1ff", "#f6f6ff", "#fbfbff"],
            ["#131300", "#0e0e00", "#090900", "#040400"],
            "rgb(199, 199, 241)",
        ),
    };
    Colors {
        backgrounds,
        labels,
        stroke,
    }
}

/// Draws the chart using Mermaid's quadrant layout and point placement.
pub fn render(chart: &Quadrant, options: &RenderOptions) -> String {
    let config = &chart.config;
    let number = |key, fallback| {
        config
            .lookup("quadrantChart", key)
            .and_then(crate::config::Value::as_f64)
            .filter(|value| (0.0..=1_000_000.0).contains(value))
            .unwrap_or(fallback)
    };
    let word = |key| {
        config
            .lookup("quadrantChart", key)
            .and_then(crate::config::Value::as_str)
    };
    let flag = |key| {
        config
            .lookup("quadrantChart", key)
            .and_then(crate::config::Value::as_bool)
            .unwrap_or(true)
    };
    let color = |key: &str, fallback: &'static str| {
        config
            .raw
            .as_ref()
            .and_then(|raw| raw.get("themeVariables"))
            .and_then(|vars| vars.get(key))
            .and_then(crate::config::Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(fallback)
    };
    let colors = palette(config.theme.as_deref());
    let show_title = flag("showTitle") && !chart.title.is_empty();
    let show_x = flag("showXAxis") && chart.x_axis.iter().any(|label| !label.is_empty());
    let show_y = flag("showYAxis") && chart.y_axis.iter().any(|label| !label.is_empty());
    let has_points = !chart.points.is_empty();
    let x_at_bottom = has_points || word("xAxisPosition") == Some("bottom");
    let y_at_right = word("yAxisPosition") == Some("right");
    let padding = number("quadrantPadding", 5.0);
    let title_size = number("titleFontSize", 20.0);
    let title_padding = number("titlePadding", 10.0);
    let x_font = number("xAxisLabelFontSize", 16.0);
    let y_font = number("yAxisLabelFontSize", 16.0);
    let x_padding = number("xAxisLabelPadding", 5.0);
    let y_padding = number("yAxisLabelPadding", 5.0);
    let title_height = if show_title {
        title_size + 2.0 * title_padding
    } else {
        0.0
    };
    let x_height = if show_x {
        x_font + 2.0 * x_padding
    } else {
        0.0
    };
    let y_width = if show_y {
        y_font + 2.0 * y_padding
    } else {
        0.0
    };
    let width = number("chartWidth", 500.0).max(1.0);
    let height = number("chartHeight", 500.0).max(1.0);
    let left = padding + if y_at_right { 0.0 } else { y_width };
    let top = padding + title_height + if x_at_bottom { 0.0 } else { x_height };
    let plot_width = (width - 2.0 * padding - y_width).max(0.0);
    let plot_height = (height - 2.0 * padding - x_height - title_height).max(0.0);
    let center_x = left + plot_width / 2.0;
    let center_y = top + plot_height / 2.0;
    let right = left + plot_width;
    let bottom = top + plot_height;

    let font_family = config
        .raw
        .as_ref()
        .and_then(|raw| raw.get("themeVariables"))
        .and_then(|vars| vars.get("fontFamily"))
        .and_then(crate::config::Value::as_str)
        .or_else(|| word("fontFamily"))
        .unwrap_or("\"trebuchet ms\",verdana,arial,sans-serif");
    let mut svg = format!(
        r#"<svg id="{}" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" role="graphics-document document" aria-roledescription="quadrantChart" font-family="{}""#,
        esc(&options.id_prefix),
        num(width),
        num(height),
        esc(font_family),
    );
    if flag("useMaxWidth") {
        let _ = write!(svg, r#" width="100%" style="max-width: {}px;""#, num(width));
    } else {
        let _ = write!(svg, r#" width="{}" height="{}""#, num(width), num(height));
    }
    svg.push('>');
    if !chart.acc_title.is_empty() {
        let _ = write!(svg, "<title>{}</title>", esc(&chart.acc_title));
    }
    if !chart.acc_description.is_empty() {
        let _ = write!(svg, "<desc>{}</desc>", esc(&chart.acc_description));
    }
    svg.push_str(r#"<g class="main"><g class="quadrants">"#);
    for (index, (x, y)) in [
        (center_x, top),
        (left, top),
        (left, center_y),
        (center_x, center_y),
    ]
    .into_iter()
    .enumerate()
    {
        let quadrant = index + 1;
        let fill = color(
            &format!("quadrant{quadrant}Fill"),
            colors.backgrounds[index],
        );
        let _ = write!(
            svg,
            r#"<g class="quadrant"><rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
            num(x),
            num(y),
            num(plot_width / 2.0),
            num(plot_height / 2.0),
            esc(fill)
        );
        let y_offset = if has_points {
            number("quadrantTextTopPadding", 5.0)
        } else {
            plot_height / 4.0
        };
        let caption = Caption {
            value: &chart.quadrants[index],
            fill: color(&format!("quadrant{quadrant}TextFill"), colors.labels[index]),
            size: number("quadrantLabelFontSize", 16.0),
            position: [x + plot_width / 4.0, y + y_offset],
            centered: true,
            hanging: has_points,
            rotation: 0,
        };
        caption.draw(&mut svg);
        svg.push_str("</g>");
    }
    svg.push_str(r#"</g><g class="border">"#);
    let outer = number("quadrantExternalBorderStrokeWidth", 2.0);
    let inner = number("quadrantInternalBorderStrokeWidth", 1.0);
    let half_stroke = (outer / 2.0).min(plot_height / 2.0).min(plot_width / 2.0);
    for (index, [x1, y1, x2, y2]) in [
        [left - half_stroke, top, right + half_stroke, top],
        [right, top + half_stroke, right, bottom - half_stroke],
        [left - half_stroke, bottom, right + half_stroke, bottom],
        [left, top + half_stroke, left, bottom - half_stroke],
        [center_x, top + half_stroke, center_x, bottom - half_stroke],
        [left + half_stroke, center_y, right - half_stroke, center_y],
    ]
    .into_iter()
    .enumerate()
    {
        let (stroke_width, stroke) = if index < 4 {
            (
                outer,
                color("quadrantExternalBorderStrokeFill", colors.stroke),
            )
        } else {
            (
                inner,
                color("quadrantInternalBorderStrokeFill", colors.stroke),
            )
        };
        let _ = write!(
            svg,
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" style="stroke: {}; stroke-width: {};"/>"#,
            num(x1),
            num(y1),
            num(x2),
            num(y2),
            esc(stroke),
            num(stroke_width)
        );
    }
    svg.push_str(r#"</g><g class="data-points">"#);
    for point in &chart.points {
        let x = left + plot_width * point.x;
        let y = top + plot_height * (1.0 - point.y);
        let class = point
            .class
            .as_ref()
            .and_then(|class| chart.classes.get(class));
        let radius = point
            .style
            .radius
            .or(class.and_then(|style| style.radius))
            .map_or_else(|| number("pointRadius", 5.0), f64::from);
        let point_fill = color("quadrantPointFill", "black");
        let fill = point
            .style
            .color
            .as_deref()
            .or(class.and_then(|style| style.color.as_deref()))
            .and_then(safe_css_value)
            .unwrap_or(point_fill);
        let stroke = point
            .style
            .stroke_color
            .as_deref()
            .or(class.and_then(|style| style.stroke_color.as_deref()))
            .and_then(safe_css_value)
            .unwrap_or(point_fill);
        let stroke_width = point
            .style
            .stroke_width
            .or(class.and_then(|style| style.stroke_width))
            .unwrap_or(0);
        let _ = write!(
            svg,
            r#"<g class="data-point"><circle cx="{}" cy="{}" r="{}" fill="{}" stroke="{}" stroke-width="{}px"/>"#,
            num(x),
            num(y),
            num(radius),
            esc(fill),
            esc(stroke),
            stroke_width
        );
        Caption {
            value: &point.label,
            fill: color("quadrantPointTextFill", colors.labels[0]),
            size: number("pointLabelFontSize", 12.0),
            position: [x, y + number("pointTextPadding", 5.0)],
            centered: true,
            hanging: true,
            rotation: 0,
        }
        .draw(&mut svg);
        svg.push_str("</g>");
    }
    svg.push_str(r#"</g><g class="labels">"#);
    if show_x {
        let centered = !chart.x_axis[1].is_empty();
        let shift = if centered { plot_width / 4.0 } else { 0.0 };
        let y = x_padding
            + if x_at_bottom {
                bottom + padding
            } else {
                title_height
            };
        for (value, x) in chart.x_axis.iter().zip([left + shift, center_x + shift]) {
            if !value.is_empty() {
                Caption {
                    value,
                    fill: color("quadrantXAxisTextFill", colors.labels[0]),
                    size: x_font,
                    position: [x, y],
                    centered,
                    hanging: true,
                    rotation: 0,
                }
                .draw_axis(&mut svg);
            }
        }
    }
    if show_y {
        let centered = !chart.y_axis[1].is_empty();
        let shift = if centered { plot_height / 4.0 } else { 0.0 };
        let x = y_padding + if y_at_right { right + padding } else { 0.0 };
        for (value, y) in chart.y_axis.iter().zip([bottom - shift, center_y - shift]) {
            if !value.is_empty() {
                Caption {
                    value,
                    fill: color("quadrantYAxisTextFill", colors.labels[0]),
                    size: y_font,
                    position: [x, y],
                    centered,
                    hanging: true,
                    rotation: -90,
                }
                .draw_axis(&mut svg);
            }
        }
    }
    svg.push_str(r#"</g><g class="title">"#);
    if show_title {
        Caption {
            value: &chart.title,
            fill: color("quadrantTitleFill", colors.labels[0]),
            size: title_size,
            position: [width / 2.0, title_padding],
            centered: true,
            hanging: true,
            rotation: 0,
        }
        .draw(&mut svg);
    }
    svg.push_str("</g></g></svg>");
    svg
}

struct Caption<'a> {
    value: &'a str,
    fill: &'a str,
    size: f64,
    position: [f64; 2],
    centered: bool,
    hanging: bool,
    rotation: i32,
}

impl Caption<'_> {
    fn draw(&self, svg: &mut String) {
        let [x, y] = self.position;
        let anchor = if self.centered { "middle" } else { "start" };
        let baseline = if self.hanging { "hanging" } else { "middle" };
        let _ = write!(
            svg,
            r#"<text x="0" y="0" fill="{}" font-size="{}" dominant-baseline="{baseline}" text-anchor="{anchor}" transform="translate({}, {}) rotate({})">{}</text>"#,
            esc(self.fill),
            num(self.size),
            num(x),
            num(y),
            self.rotation,
            esc(self.value)
        );
    }

    fn draw_axis(&self, svg: &mut String) {
        svg.push_str(r#"<g class="label">"#);
        self.draw(svg);
        svg.push_str("</g>");
    }
}
