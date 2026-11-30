use std::fmt::Write;

use super::{Graticule, Radar};
use crate::config::{DiagramConfig, Value};
use crate::svg::{esc, num, safe_css_value};
use crate::RenderOptions;

const DEFAULT_FONT: &str = "\"trebuchet ms\", verdana, arial, sans-serif";
const REDUX_FONT: &str = "\"Recursive Variable\", arial, sans-serif";
const DEFAULT_PALETTE: [&str; 12] = [
    "#8686ff", "#ffff78", "#d7ff86", "#c286ff", "#ff86ff", "#ff86c2", "#ff8686", "#ffc286",
    "#c2ff86", "#86ffc2", "#86ffff", "#86c2ff",
];
const NEO_DARK_PALETTE: [&str; 12] = [
    "#000000", "#080909", "#000000", "#000000", "#000000", "#000000", "#000000", "#000000",
    "#c0bfbe", "#000000", "#000000", "#000000",
];
const REDUX_PALETTE: [&str; 12] = [
    "#f4a8ff", "#46ecd5", "#ffb86a", "#dab2ff", "#7bf1a8", "#c4b4ff", "#ffa2a2", "#ffdf20",
    "#a3b3ff", "#bbf451", "#74d4ff", "#ffa1ad",
];

struct Theme {
    font: &'static str,
    font_size: &'static str,
    text: &'static str,
    axes: &'static str,
    palette: [&'static str; 12],
}

impl Theme {
    fn for_name(name: Option<&str>) -> Self {
        let mut theme = Self {
            font: DEFAULT_FONT,
            font_size: "16px",
            text: "#333",
            axes: "#333333",
            palette: DEFAULT_PALETTE,
        };
        match name {
            Some("base") => {
                theme.axes = "#0b0b0b";
                theme.palette = [
                    "#ffcb5d", "#cb5dff", "#77a3ff", "#e3ff5d", "#92ff5d", "#5dff7a", "#5dffcb",
                    "#5de3ff", "#9680ff", "#ff5de3", "#ff5d92", "#ff7a5d",
                ];
            }
            Some("dark") => {
                theme.axes = "lightgrey";
                theme.text = "#ccc";
                theme.palette = [
                    "#1f2020", "#0b0000", "#4d1037", "#3f5258", "#4f2f1b", "#6e0a0a", "#3b0048",
                    "#995a01", "#154706", "#161722", "#00296f", "#01629c",
                ];
            }
            Some("forest") => {
                theme.axes = "#000000";
                theme.text = "#000000";
                theme.palette = [
                    "#b9d970", "#acff7f", "#cde498", "#84d970", "#70d990", "#70d9c5", "#70b9d9",
                    "#7084d9", "#c570d9", "#d97084", "#d99070", "#d9c570",
                ];
            }
            Some("neutral") => {
                theme.axes = "#666";
                theme.text = "#000000";
                theme.palette = [
                    "#555", "#f4f4f4", "#555", "#bbb", "#777", "#999", "#ddd", "#fff", "#ddd",
                    "#bbb", "#999", "#777",
                ];
            }
            Some("neo") => {
                theme.font = "arial, sans-serif";
                theme.font_size = "14px";
                theme.palette = [
                    "#7373f8", "#9b9bbf", "#f9f986", "#b573f8", "#f873f8", "#f873b5", "#f87373",
                    "#f8b573", "#bff986", "#73f8b5", "#73f8f8", "#73b5f8",
                ];
            }
            Some("neo-dark") => {
                theme.font = "arial, sans-serif";
                theme.font_size = "14px";
                theme.text = "#ccc";
                theme.palette = NEO_DARK_PALETTE;
            }
            Some("redux" | "redux-dark" | "redux-color" | "redux-dark-color") => {
                theme.font = REDUX_FONT;
                theme.font_size = "14px";
                (theme.text, theme.palette) = match name {
                    Some("redux") => ("#28253D", ["#bfbfbf"; 12]),
                    Some("redux-dark") => ("#ccc", NEO_DARK_PALETTE),
                    Some("redux-dark-color") => ("#ccc", REDUX_PALETTE),
                    _ => ("#28253D", REDUX_PALETTE),
                };
            }
            _ => {}
        }
        theme
    }
}

/// Renders a Radar chart to SVG.
pub fn render(chart: &Radar, options: &RenderOptions) -> String {
    let config = &chart.config;
    let setting = |key| config.lookup("radar", key);
    let dimension = |key, default, minimum| {
        setting(key)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n >= minimum)
            .unwrap_or(default)
    };
    let width = dimension("width", 600.0, 1.0);
    let height = dimension("height", 600.0, 1.0);
    let top = dimension("marginTop", 50.0, 0.0);
    let bottom = dimension("marginBottom", 50.0, 0.0);
    let left = dimension("marginLeft", 50.0, 0.0);
    let right = dimension("marginRight", 50.0, 0.0);
    let axis_factor = dimension("axisScaleFactor", 1.0, 0.0);
    let label_factor = dimension("axisLabelFactor", 1.05, 0.0);
    let tension = dimension("curveTension", 0.17, 0.0).min(1.0);
    let responsive = setting("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let (total_width, total_height) = (width + left + right, height + top + bottom);
    let (center_x, center_y) = (left + width / 2.0, top + height / 2.0);
    let radius = width.min(height) / 2.0;
    let id = esc(&options.id_prefix);
    let theme = Theme::for_name(config.theme.as_deref());
    let base_style = config.raw.as_ref().and_then(|v| v.get("themeVariables"));
    let radar_style = base_style.and_then(|v| v.get("radar"));
    let color = |key, default| style_color(radar_style, key).unwrap_or(default);
    let style_number = |key, default| {
        num(radar_style
            .and_then(|v| v.get(key))
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n >= 0.0)
            .unwrap_or(default))
    };
    let family = base_style
        .and_then(|v| v.get("fontFamily"))
        .or_else(|| config.lookup("radar", "fontFamily"))
        .and_then(Value::as_str)
        .unwrap_or(theme.font);
    let font_size = style_font_size(config, theme.font_size);
    let text_color = style_color(base_style, "textColor").unwrap_or(theme.text);

    let mut out = String::new();
    let _ = write!(out, r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg""#);
    if responsive {
        let _ = write!(
            out,
            r#" width="100%" style="max-width: {}px;""#,
            num(total_width)
        );
    } else {
        let _ = write!(
            out,
            r#" width="{}" height="{}""#,
            num(total_width),
            num(total_height)
        );
    }
    let _ = write!(
        out,
        r#" viewBox="0 0 {} {}" overflow="visible" role="graphics-document document" aria-roledescription="radar" font-family="{}" font-size="{}" fill="{text_color}""#,
        num(total_width),
        num(total_height),
        esc(family),
        esc(&font_size)
    );

    let title = chart.acc_title.as_deref().filter(|t| !t.is_empty());
    let desc = chart.acc_descr.as_deref().filter(|d| !d.is_empty());
    if title.is_some() {
        let _ = write!(out, r#" aria-labelledby="chart-title-{id}""#);
    }
    if desc.is_some() {
        let _ = write!(out, r#" aria-describedby="chart-desc-{id}""#);
    }
    out.push('>');
    if let Some(title) = title {
        let _ = write!(
            out,
            r#"<title id="chart-title-{id}">{}</title>"#,
            esc(title)
        );
    }
    if let Some(desc) = desc {
        let _ = write!(out, r#"<desc id="chart-desc-{id}">{}</desc>"#, esc(desc));
    }
    let _ = write!(
        out,
        r#"<g transform="translate({}, {})">"#,
        num(center_x),
        num(center_y)
    );

    let axes = chart.axes.len();
    let vectors: Vec<_> = (0..axes)
        .map(|i| {
            let angle =
                std::f64::consts::TAU * i as f64 / axes as f64 - std::f64::consts::FRAC_PI_2;
            let (y, x) = angle.sin_cos();
            (x, y)
        })
        .collect();

    let polygon = chart.options.graticule == Graticule::Polygon;
    let ticks = chart.options.ticks.min(32.0);
    let graticule_color = color("graticuleColor", "#DEDEDE");
    let graticule_style = format!(
        r#"class="radarGraticule" fill="{graticule_color}" fill-opacity="{}" stroke="{graticule_color}" stroke-width="{}"/>"#,
        style_number("graticuleOpacity", 0.3),
        style_number("graticuleStrokeWidth", 1.0)
    );
    for i in 1..=ticks.ceil() as usize {
        let r = radius * (i as f64 / ticks);
        if polygon {
            polygon_start(&mut out, vectors.iter().map(|&v| scale(v, r)));
        } else {
            let _ = write!(out, r#"<circle r="{}" "#, num(r));
        }
        out.push_str(&graticule_style);
    }

    let axis_color = color("axisColor", theme.axes);
    let axis_width = style_number("axisStrokeWidth", 2.0);
    let axis_font_size = style_number("axisLabelFontSize", 12.0);
    for (&(x, y), axis) in vectors.iter().zip(&chart.axes) {
        let anchor = align(x, "start", "end", "middle");
        let baseline = align(y, "hanging", "auto", "central");
        let (x2, y2) = scale((x, y), radius * axis_factor);
        let (lx, ly) = scale((x, y), radius * label_factor + 4.0);
        let _ = write!(
            out,
            r#"<line x1="0" y1="0" x2="{}" y2="{}" class="radarAxisLine" stroke="{axis_color}" stroke-width="{axis_width}"/><text x="{}" y="{}" text-anchor="{anchor}" dominant-baseline="{baseline}" class="radarAxisLabel" font-size="{axis_font_size}">{}</text>"#,
            num(x2),
            num(y2),
            num(lx),
            num(ly),
            esc(&axis.label)
        );
    }

    let min = chart.options.min;
    let max = chart.options.max.unwrap_or_else(|| {
        chart
            .curves
            .iter()
            .flat_map(|c| c.entries.iter().copied())
            .fold(0.0, f64::max)
    });
    let palette: Vec<_> = theme
        .palette
        .into_iter()
        .enumerate()
        .map(|(i, fallback)| style_color(base_style, &format!("cScale{i}")).unwrap_or(fallback))
        .collect();
    let curve_opacity = style_number("curveOpacity", 0.5);
    let curve_width = style_number("curveStrokeWidth", 2.0);
    for (i, curve) in chart.curves.iter().enumerate() {
        if axes == 0 || curve.entries.len() != axes {
            continue;
        }
        let points = vectors.iter().zip(&curve.entries).map(|(&v, &value)| {
            // Equal bounds collapse to the center and keep the SVG path valid.
            let ratio = if max == min {
                0.0
            } else {
                (value.max(min).min(max) - min) / (max - min)
            };
            scale(v, radius * ratio)
        });
        if polygon {
            polygon_start(&mut out, points);
        } else {
            spline_start(&mut out, &points.collect::<Vec<_>>(), tension);
        }
        let _ = write!(out, r#"class="radarCurve-{i}""#);
        if let Some(curve_color) = palette.get(i) {
            let _ = write!(
                out,
                r#" fill="{curve_color}" fill-opacity="{curve_opacity}" stroke="{curve_color}" stroke-width="{curve_width}""#
            );
        }
        out.push_str("/>");
    }

    if chart.options.show_legend {
        let lx = (width / 2.0 + right) * 0.75;
        let ly = -center_y * 0.75;
        let legend_font_size = style_number("legendFontSize", 12.0);
        for (i, curve) in chart.curves.iter().enumerate() {
            let _ = write!(
                out,
                r#"<g transform="translate({}, {})"><rect width="12" height="12" class="radarLegendBox-{i}""#,
                num(lx),
                num(ly + i as f64 * 20.0)
            );
            if let Some(curve_color) = palette.get(i) {
                let _ = write!(
                    out,
                    r#" fill="{curve_color}" fill-opacity="{curve_opacity}" stroke="{curve_color}""#
                );
            }
            let _ = write!(
                out,
                r#"/><text x="16" y="0" class="radarLegendText" font-size="{legend_font_size}" text-anchor="start" dominant-baseline="hanging">{}</text></g>"#,
                esc(&curve.label)
            );
        }
    }
    let _ = write!(
        out,
        r#"<text class="radarTitle" x="0" y="{}" text-anchor="middle" dominant-baseline="hanging">{}</text></g></svg>"#,
        num(-center_y),
        esc(chart.title.as_deref().unwrap_or_default())
    );
    out
}

fn style_color<'a>(style: Option<&'a Value>, key: &str) -> Option<&'a str> {
    style?.get(key)?.as_str().and_then(safe_css_value)
}

fn style_font_size(config: &DiagramConfig, default: &str) -> String {
    match config
        .raw
        .as_ref()
        .and_then(|v| v.path("themeVariables.fontSize"))
    {
        Some(Value::Str(size)) => safe_css_value(size).unwrap_or(default).to_string(),
        Some(Value::Num(n)) if n.is_finite() && *n >= 0.0 => format!("{}px", num(*n)),
        _ => default.to_string(),
    }
}

fn align(
    value: f64,
    positive: &'static str,
    negative: &'static str,
    center: &'static str,
) -> &'static str {
    if value > 0.01 {
        positive
    } else if value < -0.01 {
        negative
    } else {
        center
    }
}

fn scale((x, y): (f64, f64), r: f64) -> (f64, f64) {
    (x * r, y * r)
}

fn polygon_start(out: &mut String, points: impl Iterator<Item = (f64, f64)>) {
    out.push_str(r#"<polygon points=""#);
    for (i, (x, y)) in points.enumerate() {
        if i != 0 {
            out.push(' ');
        }
        let _ = write!(out, "{},{}", num(x), num(y));
    }
    out.push_str("\" ");
}

fn spline_start(out: &mut String, points: &[(f64, f64)], tension: f64) {
    let n = points.len();
    let _ = write!(
        out,
        r#"<path d="M{},{}"#,
        num(points[0].0),
        num(points[0].1)
    );
    for (i, &(x1, y1)) in points.iter().enumerate() {
        let (x0, y0) = points[(i + n - 1) % n];
        let (x2, y2) = points[(i + 1) % n];
        let (x3, y3) = points[(i + 2) % n];
        let _ = write!(
            out,
            " C{},{} {},{} {},{}",
            num(x1 + (x2 - x0) * tension),
            num(y1 + (y2 - y0) * tension),
            num(x2 - (x3 - x1) * tension),
            num(y2 - (y3 - y1) * tension),
            num(x2),
            num(y2)
        );
    }
    out.push_str(" Z\" ");
}
