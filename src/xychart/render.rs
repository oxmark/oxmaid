use std::collections::HashMap;
use std::fmt::Write;

use super::{Axis, Domain, Orientation, PlotKind, Position, XYChart};
use crate::config::Value;
use crate::dom::{escape_text, js_num};
use crate::source::decode_entity_markers;
use crate::svg::{esc, safe_css_value, Decimal};
use crate::text::{arial_width, layout_units, FontStyle};
use crate::RenderOptions;

/// Renders a parsed XY chart as a standalone SVG.
pub fn render(chart: &XYChart, options: &RenderOptions) -> String {
    let get = |key| chart.config.lookup("xyChart", key);
    let number = |key, fallback| bounded(get(key).and_then(Value::as_f64), fallback, 0.0, 1e6);
    let width = bounded(get("width").and_then(Value::as_f64), 700.0, 1.0, 1e6);
    let enabled = |key, fallback| get(key).and_then(Value::as_bool).unwrap_or(fallback);
    let height = bounded(get("height").and_then(Value::as_f64), 500.0, 1.0, 1e6);
    let reserved = bounded(
        get("plotReservedSpacePercent").and_then(Value::as_f64),
        50.0,
        30.0,
        100.0,
    ) / 100.0;
    let theme = Theme::new(chart);
    let horizontal = chart.orientation == Orientation::Horizontal;
    let mut free_width = width - (width * reserved).floor();
    let mut free_height = height - (height * reserved).floor();
    let font_size = number("titleFontSize", 20.0);
    let title_padding = number("titlePadding", 10.0);
    let title_height = if enabled("showTitle", true)
        && !chart.title.is_empty()
        && text_height(font_size) + title_padding * 2.0 <= free_height
    {
        text_height(font_size) + title_padding * 2.0
    } else {
        0.0
    };
    free_height -= title_height;

    let mut x_axis = AxisLayout::new(
        &chart.x_axis,
        if horizontal { Side::Left } else { Side::Bottom },
        get("xAxis"),
    );
    let mut y_axis = AxisLayout::new(
        &chart.y_axis,
        if horizontal { Side::Top } else { Side::Left },
        get("yAxis"),
    );
    x_axis.reserve(&mut free_width, &mut free_height);
    y_axis.reserve(&mut free_width, &mut free_height);
    let legend_font = number("legendFontSize", 14.0);
    let legend_pad = number("legendPadding", 10.0);
    let mut named: Vec<_> = chart
        .plots
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.title.is_empty())
        .collect();
    let mut legend_width = 0.0;
    let mut legend_height = 0.0;
    if enabled("showLegend", true) && !named.is_empty() {
        legend_width = legend_pad * 2.0
            + legend_font * 1.1
            + named
                .iter()
                .map(|(_, p)| text_width(&p.title, legend_font))
                .fold(0.0, f64::max);
        legend_height = legend_pad * 2.0 + legend_font * (1.5 * named.len() as f64 - 0.5);
    }
    if legend_width > free_width
        || legend_height > (height * reserved).floor()
        || legend_width == 0.0
    {
        named.clear();
        legend_width = 0.0;
        legend_height = 0.0;
    }
    let plot = if horizontal {
        Box2 {
            x: x_axis.space,
            y: title_height + y_axis.space,
            w: width - x_axis.space - legend_width,
            h: height - title_height - y_axis.space,
        }
    } else {
        Box2 {
            x: y_axis.space,
            y: title_height,
            w: width - y_axis.space - legend_width,
            h: height - title_height - x_axis.space,
        }
    };
    let horizontal_range = (plot.x, plot.x + plot.w);
    let vertical_range = (plot.y, plot.y + plot.h);
    if horizontal {
        x_axis.range = vertical_range;
        y_axis.range = horizontal_range;
    } else {
        x_axis.range = horizontal_range;
        y_axis.range = vertical_range;
    }
    if chart.plots.iter().any(|p| p.kind == PlotKind::Bar)
        && x_axis.tick_distance() * 0.7 > x_axis.padding * 2.0
    {
        x_axis.padding = (x_axis.tick_distance() * 0.35).floor();
    }
    let bar_size = (x_axis.padding * 2.0).min(x_axis.tick_distance()) * 0.95;

    let id = esc(&options.id_prefix);
    let mut out = format!(
        r#"<svg id="{id}" width="100%" xmlns="http://www.w3.org/2000/svg" style="max-width: {width}px;" viewBox="0 0 {width} {height}" role="graphics-document document" aria-roledescription="xychart""#
    );
    if !chart.acc_descr.is_empty() {
        let _ = write!(out, r#" aria-describedby="chart-desc-{id}""#);
    }
    if !chart.acc_title.is_empty() {
        let _ = write!(out, r#" aria-labelledby="chart-title-{id}""#);
    }
    out.push('>');
    if !chart.acc_title.is_empty() {
        let _ = write!(out, r#"<title id="chart-title-{id}">"#);
        svg_text(&mut out, &chart.acc_title);
        out.push_str("</title>");
    }
    if !chart.acc_descr.is_empty() {
        let _ = write!(out, r#"<desc id="chart-desc-{id}">"#);
        svg_text(&mut out, &chart.acc_descr);
        out.push_str("</desc>");
    }
    let _ = write!(
        out,
        r#"<g class="main" font-family="{}"><rect width="{width}" height="{height}" class="background" fill="{}"></rect>"#,
        esc(theme.font),
        theme.color("backgroundColor", theme.background)
    );

    if title_height > 0.0 {
        let half = text_width(&chart.title, font_size).min(width) / 2.0;
        let x = (plot.x + plot.w / 2.0).clamp(half, width - half);
        out.push_str(r#"<g class="chart-title">"#);
        Text {
            x,
            y: title_height / 2.0,
            font_size,
            fill: theme.color("titleColor", theme.text),
            ..Text::default()
        }
        .write(&mut out, &chart.title);
        out.push_str("</g>");
    }
    if !chart.plots.is_empty() {
        out.push_str(r#"<g class="plot">"#);
    }
    for (idx, series) in chart.plots.iter().enumerate() {
        let points: Vec<_> = series
            .points
            .iter()
            .filter_map(|point| {
                let x = x_axis.scale(&point.x)?;
                let y = y_axis.scale(&Position::Number(point.y))?;
                Some((if horizontal { (y, x) } else { (x, y) }, point))
            })
            .collect();
        if points.is_empty() {
            continue;
        }
        let color = theme.palette[idx % theme.palette.len()];
        match series.kind {
            PlotKind::Line => {
                let _ = write!(out, r#"<g class="line-plot-{idx}">"#);
                let mut line = String::new();
                for (i, ((x, y), _)) in points.iter().enumerate() {
                    let _ = write!(
                        line,
                        "{}{},{}",
                        if i == 0 { 'M' } else { 'L' },
                        path_num(*x),
                        path_num(*y)
                    );
                }
                if points.len() == 1 {
                    line.push('Z');
                }
                path(&mut out, &line, color, 2.0);
                if points.iter().any(|(_, point)| !point.label.is_empty()) {
                    out.push_str(r#"<g class="labels">"#);
                    for ((x, y), point) in points.iter().filter(|(_, p)| !p.label.is_empty()) {
                        let item = if horizontal {
                            Text {
                                x: x + 10.0,
                                y: *y,
                                anchor: "start",
                                ..Text::default()
                            }
                        } else {
                            Text {
                                x: *x,
                                y: y - 10.0,
                                ..Text::default()
                            }
                        };
                        Text {
                            fill: color,
                            font_size: 12.0,
                            ..item
                        }
                        .write(&mut out, &point.label);
                    }
                    out.push_str("</g>");
                }
            }
            PlotKind::Bar => {
                let _ = write!(out, r#"<g class="bar-plot-{idx}">"#);
                let mut labels = Vec::new();
                for ((x, y), point) in points {
                    let rect = if horizontal {
                        Box2 {
                            x: plot.x,
                            y: y - bar_size / 2.0,
                            w: (x - plot.x).max(0.0),
                            h: bar_size,
                        }
                    } else {
                        Box2 {
                            x: x - bar_size / 2.0,
                            y,
                            w: bar_size,
                            h: (plot.y + plot.h - y).max(0.0),
                        }
                    };
                    rect.write(&mut out, color);
                    if enabled("showDataLabel", false) && rect.w > 0.0 && rect.h > 0.0 {
                        labels.push((rect, js_num(point.y)));
                    }
                }
                bar_labels(
                    &mut out,
                    &labels,
                    horizontal,
                    enabled("showDataLabelOutsideBar", false),
                    theme.color("dataLabelColor", theme.text),
                );
            }
        }
        out.push_str("</g>");
    }
    if !chart.plots.is_empty() {
        out.push_str("</g>");
    }
    let (x_axis_box, y_axis_box) = if horizontal {
        (
            Box2 {
                x: 0.0,
                y: plot.y,
                w: x_axis.space,
                h: plot.h,
            },
            Box2 {
                x: plot.x,
                y: title_height,
                w: plot.w,
                h: y_axis.space,
            },
        )
    } else {
        (
            Box2 {
                x: plot.x,
                y: plot.y + plot.h,
                w: plot.w,
                h: x_axis.space,
            },
            Box2 {
                x: 0.0,
                y: plot.y,
                w: y_axis.space,
                h: plot.h,
            },
        )
    };
    x_axis.write(&mut out, x_axis_box, "xAxis", &theme);
    y_axis.write(&mut out, y_axis_box, "yAxis", &theme);
    if !named.is_empty() {
        let start_x = plot.x + plot.w + legend_pad;
        let start_y = plot.y + ((plot.h - legend_height) / 2.0).max(0.0) + legend_pad;
        let marker = legend_font * 0.75;
        let row = legend_font * 1.5;
        out.push_str(r#"<g class="legend"><g class="markers">"#);
        for (i, (index, series)) in named.iter().enumerate() {
            let top = start_y + i as f64 * row;
            let color = theme.palette[index % theme.palette.len()];
            match series.kind {
                PlotKind::Bar => Box2 {
                    x: start_x,
                    y: top,
                    w: marker,
                    h: marker,
                }
                .write(&mut out, color),
                PlotKind::Line => segment(
                    &mut out,
                    (start_x, top + marker / 2.0),
                    (start_x + marker, top + marker / 2.0),
                    color,
                    2.0,
                ),
            }
        }
        out.push_str(r#"</g><g class="label">"#);
        for (i, (_, series)) in named.iter().enumerate() {
            Text {
                x: start_x + marker + legend_font * 0.35,
                y: start_y + i as f64 * row + marker / 2.0,
                font_size: legend_font,
                fill: theme.color("legendTextColor", theme.text),
                anchor: "start",
                ..Text::default()
            }
            .write(&mut out, &series.title);
        }
        out.push_str("</g></g>");
    }
    out.push_str("</g></svg>");
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Top,
    Bottom,
}

struct AxisLayout<'a> {
    data: &'a Axis,
    config: Option<&'a Value>,
    side: Side,
    range: (f64, f64),
    ticks: Vec<(Position, String)>,
    categories: HashMap<&'a str, usize>,
    space: f64,
    padding: f64,
    label_width: f64,
    show_line: bool,
    show_label: bool,
    show_tick: bool,
    show_title: bool,
}

impl<'a> AxisLayout<'a> {
    fn new(data: &'a Axis, side: Side, config: Option<&'a Value>) -> Self {
        let mut categories = HashMap::new();
        let ticks = match &data.domain {
            Domain::Categories(values) => values
                .iter()
                .map(|value| {
                    let next = categories.len();
                    categories.entry(value.as_str()).or_insert(next);
                    (Position::Category(value.clone()), value.clone())
                })
                .collect(),
            Domain::Range { min, max } => linear_ticks(side, *min, *max)
                .into_iter()
                .map(|n| (Position::Number(n), js_num(n)))
                .collect(),
        };
        Self {
            data,
            config,
            side,
            ticks,
            categories,
            range: (0.0, 0.0),
            space: 0.0,
            padding: 0.0,
            label_width: 0.0,
            show_line: false,
            show_label: false,
            show_tick: false,
            show_title: false,
        }
    }

    fn num(&self, key: &str, fallback: f64) -> f64 {
        bounded(
            self.config.and_then(|c| c.get(key)).and_then(Value::as_f64),
            fallback,
            0.0,
            1e6,
        )
    }

    fn enabled(&self, key: &str) -> bool {
        self.config
            .and_then(|c| c.get(key))
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    fn rotation(&self) -> f64 {
        if self.side == Side::Bottom {
            bounded(
                self.config
                    .and_then(|c| c.get("labelRotation"))
                    .and_then(Value::as_f64),
                0.0,
                -90.0,
                90.0,
            )
        } else {
            0.0
        }
    }

    fn reserve(&mut self, w: &mut f64, h: &mut f64) {
        let side = self.side;
        let label_size = self.num("labelFontSize", 14.0);
        let label_height = if self.ticks.is_empty() {
            0.0
        } else {
            text_height(label_size)
        };
        self.label_width = self
            .ticks
            .iter()
            .map(|(_, value)| text_width(value, label_size))
            .fold(0.0, f64::max);
        let angle = self.rotation().to_radians();
        let full_width = *w;
        let full_height = *h;
        let available = if side == Side::Left { w } else { h };
        let line = self.num("axisLineWidth", 2.0);
        let label_pad = self.num("labelPadding", 5.0);
        let tick = self.num("tickLength", 5.0);
        let title =
            text_height(self.num("titleFontSize", 16.0)) + self.num("titlePadding", 5.0) * 2.0;
        let initial = *available;
        if self.enabled("showAxisLine") && *available > line {
            self.show_line = true;
            *available -= line;
        }
        if self.enabled("showLabel") {
            let labels = if side == Side::Left {
                self.padding = (label_height / 2.0).min(full_height * 0.2);
                self.label_width
            } else {
                self.padding = (self.label_width / 2.0).min(full_width * 0.2);
                label_height.max(
                    (angle.sin() * self.label_width).abs() + (angle.cos() * label_height).abs(),
                )
            } + label_pad * 2.0;
            if *available >= labels {
                self.show_label = true;
                *available -= labels;
            }
        }
        if self.enabled("showTick") && *available >= tick {
            self.show_tick = true;
            *available -= tick;
        }
        if self.enabled("showTitle") && !self.data.title.is_empty() && *available >= title {
            self.show_title = true;
            *available -= title;
        }
        self.space = initial - *available;
    }

    fn tick_distance(&self) -> f64 {
        let (min, max) = self.padded_range();
        (max - min).abs() / self.ticks.len().max(1) as f64
    }

    fn padded_range(&self) -> (f64, f64) {
        (self.range.0 + self.padding, self.range.1 - self.padding)
    }

    fn scale(&self, value: &Position) -> Option<f64> {
        let (from, to) = self.padded_range();
        let pos = match (&self.data.domain, value) {
            (Domain::Categories(_), Position::Category(value)) => {
                self.categories.get(value.as_str()).map_or(from, |&index| {
                    if self.categories.len() < 2 {
                        (from + to) / 2.0
                    } else {
                        from + index as f64 * (to - from) / (self.categories.len() - 1) as f64
                    }
                })
            }
            (Domain::Range { min, max }, Position::Number(value)) => {
                let (min, max) = if self.side == Side::Left {
                    (*max, *min)
                } else {
                    (*min, *max)
                };
                let ratio = if min == max {
                    0.5
                } else {
                    (value - min) / (max - min)
                };
                from * (1.0 - ratio) + to * ratio
            }
            _ => return None,
        };
        pos.is_finite().then_some(pos)
    }

    fn write(&self, out: &mut String, rect: Box2, key: &str, theme: &Theme<'_>) {
        if !(self.show_line
            || self.show_title
            || self.show_label && !self.ticks.is_empty()
            || self.show_tick && !self.ticks.is_empty())
        {
            return;
        }
        let group = match self.side {
            Side::Left => "left-axis",
            Side::Top => "top-axis",
            Side::Bottom => "bottom-axis",
        };
        let color = |suffix: &str| theme.color(&format!("{key}{suffix}Color"), theme.text);
        let line = if self.show_line {
            self.num("axisLineWidth", 2.0)
        } else {
            0.0
        };
        let tick = if self.show_tick {
            self.num("tickLength", 5.0)
        } else {
            0.0
        };
        let label_pad = self.num("labelPadding", 5.0);
        let title_pad = self.num("titlePadding", 5.0);
        let title_size = self.num("titleFontSize", 16.0);
        let bottom = rect.y + rect.h;
        let right = rect.x + rect.w;
        let _ = write!(out, r#"<g class="{group}">"#);
        if self.show_line {
            let name = if self.side == Side::Left {
                "axisl-line"
            } else {
                "axis-line"
            };
            let (from, to) = match self.side {
                Side::Left => ((right - line / 2.0, rect.y), (right - line / 2.0, bottom)),
                Side::Bottom => ((rect.x, rect.y + line / 2.0), (right, rect.y + line / 2.0)),
                Side::Top => ((rect.x, bottom - line / 2.0), (right, bottom - line / 2.0)),
            };
            let _ = write!(out, r#"<g class="{name}">"#);
            segment(out, from, to, color("Line"), line);
            out.push_str("</g>");
        }
        if self.show_label && !self.ticks.is_empty() {
            out.push_str(r#"<g class="label">"#);
            let size = self.num("labelFontSize", 14.0);
            let rotation = self.rotation();
            let sin = rotation.to_radians().sin();
            for (value, label) in &self.ticks {
                let Some(pos) = self.scale(value) else {
                    continue;
                };
                let geometry = match self.side {
                    Side::Left => Text {
                        x: right - label_pad - tick - line,
                        y: pos,
                        anchor: "end",
                        ..Text::default()
                    },
                    Side::Top => Text {
                        x: pos,
                        y: rect.y
                            + label_pad
                            + if self.show_title {
                                text_height(title_size) + title_pad * 2.0
                            } else {
                                0.0
                            },
                        baseline: "text-before-edge",
                        ..Text::default()
                    },
                    Side::Bottom => Text {
                        x: pos + sin * text_height(size) / 2.0,
                        y: rect.y + label_pad + tick + line + (sin * self.label_width / 2.0).abs(),
                        baseline: "text-before-edge",
                        rotation,
                        ..Text::default()
                    },
                };
                Text {
                    font_size: size,
                    fill: color("Label"),
                    ..geometry
                }
                .write(out, label);
            }
            out.push_str("</g>");
        }
        if self.show_tick && !self.ticks.is_empty() {
            out.push_str(r#"<g class="ticks">"#);
            for (value, _) in &self.ticks {
                let Some(pos) = self.scale(value) else {
                    continue;
                };
                let (start, end) = match self.side {
                    Side::Left => ((right - line, pos), (right - line - tick, pos)),
                    Side::Bottom => ((pos, rect.y + line), (pos, rect.y + line + tick)),
                    Side::Top => ((pos, bottom - line), (pos, bottom - line - tick)),
                };
                segment(out, start, end, color("Tick"), self.num("tickWidth", 2.0));
            }
            out.push_str("</g>");
        }
        if self.show_title {
            let (x, y, rotation) = match self.side {
                Side::Left => (rect.x + title_pad, rect.y + rect.h / 2.0, 270.0),
                Side::Bottom => (
                    rect.x + rect.w / 2.0,
                    bottom - title_pad - text_height(title_size),
                    0.0,
                ),
                Side::Top => (rect.x + rect.w / 2.0, rect.y + title_pad, 0.0),
            };
            out.push_str(r#"<g class="title">"#);
            Text {
                x,
                y,
                rotation,
                font_size: title_size,
                fill: color("Title"),
                baseline: "text-before-edge",
                ..Text::default()
            }
            .write(out, &self.data.title);
            out.push_str("</g>");
        }
        out.push_str("</g>");
    }
}

fn linear_ticks(side: Side, min: f64, max: f64) -> Vec<f64> {
    if side == Side::Left {
        ticks(max, min)
    } else {
        ticks(min, max)
    }
}

// D3's ten-tick scale uses a step that is a power of ten times 1, 2, or 5.
fn ticks(start: f64, stop: f64) -> Vec<f64> {
    if !start.is_finite() || !stop.is_finite() {
        return Vec::new();
    }
    if start == stop {
        return vec![start];
    }
    let low = start.min(stop);
    let high = start.max(stop);
    let approximate = (high - low) / 10.0;
    let power = approximate.log10().floor();
    let magnitude = 10_f64.powf(power);
    if magnitude == 0.0 || !magnitude.is_finite() {
        return vec![start, stop];
    }
    let ratio = approximate / magnitude;
    let factor = if ratio >= 50.0_f64.sqrt() {
        10.0
    } else if ratio >= 10.0_f64.sqrt() {
        5.0
    } else if ratio >= 2.0_f64.sqrt() {
        2.0
    } else {
        1.0
    };
    let (first, last, increment, reciprocal) = if power < 0.0 {
        let inverse = 10_f64.powf(-power) / factor;
        (
            (low * inverse).ceil(),
            (high * inverse).floor(),
            inverse,
            true,
        )
    } else {
        let step = magnitude * factor;
        ((low / step).ceil(), (high / step).floor(), step, false)
    };
    if !first.is_finite() || !last.is_finite() || !increment.is_finite() {
        return vec![start, stop];
    }
    let count = ((last - first + 1.0) as usize).min(30);
    (0..count)
        .map(|i| {
            let step = if start <= stop {
                first + i as f64
            } else {
                last - i as f64
            };
            if reciprocal {
                step / increment
            } else {
                step * increment
            }
        })
        .collect()
}

fn bounded(value: Option<f64>, fallback: f64, min: f64, max: f64) -> f64 {
    value
        .filter(|n| (min..=max).contains(n))
        .unwrap_or(fallback)
}

#[derive(Clone, Copy)]
struct Box2 {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl Box2 {
    fn write(self, out: &mut String, color: &str) {
        let Self { x, y, w, h } = self;
        let _ = write!(
            out,
            r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{color}" stroke="{color}" stroke-width="0"></rect>"#
        );
    }
}

struct Text<'a> {
    x: f64,
    y: f64,
    fill: &'a str,
    font_size: f64,
    anchor: &'static str,
    baseline: &'static str,
    rotation: f64,
}
impl Default for Text<'_> {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            fill: "black",
            font_size: 14.0,
            anchor: "middle",
            baseline: "middle",
            rotation: 0.0,
        }
    }
}
impl Text<'_> {
    fn write(self, out: &mut String, text: &str) {
        let Self {
            x,
            y,
            fill,
            font_size,
            anchor,
            baseline,
            rotation,
        } = self;
        let _ = write!(
            out,
            r#"<text x="0" y="0" fill="{fill}" font-size="{font_size}" dominant-baseline="{baseline}" text-anchor="{anchor}" transform="translate({x}, {y}) rotate({rotation})">"#
        );
        svg_text(out, text);
        out.push_str("</text>");
    }
}

fn path(out: &mut String, data: &str, color: &str, width: f64) {
    let _ = write!(
        out,
        r#"<path d="{data}" fill="none" stroke="{color}" stroke-width="{width}"></path>"#
    );
}
fn segment(out: &mut String, (x1, y1): (f64, f64), (x2, y2): (f64, f64), color: &str, width: f64) {
    path(out, &format!("M {x1},{y1} L {x2},{y2}"), color, width);
}
fn path_num(n: f64) -> Decimal {
    Decimal(if n.abs() < f64::MAX / 1000.0 {
        (n * 1000.0 + 0.5).floor() / 1000.0
    } else {
        n
    })
}
fn svg_text(out: &mut String, text: &str) {
    escape_text(&decode_entity_markers(text), out);
}
fn text_width(text: &str, font_size: f64) -> f64 {
    layout_units(arial_width(
        &text.split_ascii_whitespace().collect::<Vec<_>>().join(" "),
        font_size,
        FontStyle::Regular,
    ))
}
fn text_height(font_size: f64) -> f64 {
    (font_size * 1.17).round()
}

fn bar_labels(
    out: &mut String,
    labels: &[(Box2, String)],
    horizontal: bool,
    outside: bool,
    color: &str,
) {
    let size = labels
        .iter()
        .map(|(rect, label)| {
            let estimate = label.len() as f64 * 0.7;
            let (initial, max) = if horizontal {
                (rect.h * 0.7, (rect.w - 10.0) / estimate)
            } else {
                (rect.w / estimate, rect.h - 10.0)
            };
            (initial - (initial - max).ceil().max(0.0)).floor()
        })
        .fold(f64::INFINITY, f64::min)
        .max(1.0);
    for (rect, label) in labels {
        let offset = if outside { -10.0 } else { 10.0 };
        let (x, y, anchor, baseline) = if horizontal {
            (
                rect.x + rect.w - offset,
                rect.y + rect.h / 2.0,
                if outside { "start" } else { "end" },
                "middle",
            )
        } else {
            (
                rect.x + rect.w / 2.0,
                rect.y + offset,
                "middle",
                if outside { "auto" } else { "hanging" },
            )
        };
        let _ = write!(
            out,
            r#"<text x="{x}" y="{y}" text-anchor="{anchor}" dominant-baseline="{baseline}" fill="{color}" font-size="{size}px">"#
        );
        svg_text(out, label);
        out.push_str("</text>");
    }
}

struct Theme<'a> {
    variables: Option<&'a Value>,
    background: &'static str,
    text: &'static str,
    palette: Vec<&'a str>,
    font: &'a str,
}

impl<'a> Theme<'a> {
    fn new(chart: &'a XYChart) -> Self {
        const FONT: &str = "\"trebuchet ms\", verdana, arial, sans-serif";
        const NEO: &str = "arial, sans-serif";
        const REDUX: &str = "\"Recursive Variable\", arial, sans-serif";
        const DEFAULT: &str =
            "#ECECFF,#8493A6,#FFC3A0,#DCDDE1,#B8E994,#D1A36F,#C3CDE6,#FFB6C1,#496078,#F8F3E3";
        const DARK: &str =
            "#3498db,#2ecc71,#e74c3c,#f1c40f,#bdc3c7,#ffffff,#34495e,#9b59b6,#1abc9c,#e67e22";
        const COMMON: &str =
            "#FFF4DD,#FFD8B1,#FFA07A,#ECEFF1,#D6DBDF,#C3E0A8,#FFB6A4,#FFD74D,#738FA7,#FFFFF0";
        const FOREST: &str =
            "#CDE498,#FF6B6B,#A0D2DB,#D7BDE2,#F0F0F0,#FFC3A0,#7FD8BE,#FF9A8B,#FAF3E0,#FFF176";
        const NEUTRAL: &str =
            "#EEE,#6BB8E4,#8ACB88,#C7ACD6,#E8DCC2,#FFB2A8,#FFF380,#7E8D91,#FFD8B1,#FAF3E0";
        let (font, background, text, palette) = match chart.config.theme.as_deref() {
            Some("dark") => (FONT, "#333", "#e0dfdf", DARK),
            Some("base") => (FONT, "#f4f4f4", "#333", COMMON),
            Some("forest") => (FONT, "white", "#321b67", FOREST),
            Some("neutral") => (FONT, "#ffffff", "#111111", NEUTRAL),
            Some("neo") => (NEO, "#ffffff", "#333", COMMON),
            Some("neo-dark") => (NEO, "#333", "#e0dfdf", COMMON),
            Some("redux" | "redux-color") => (REDUX, "#ffffff", "#28253D", COMMON),
            Some("redux-dark" | "redux-dark-color") => (REDUX, "#333", "#e0dfdf", COMMON),
            _ => (FONT, "white", "#131300", DEFAULT),
        };
        let global = chart.config.lookup("xyChart", "themeVariables");
        let variables = global.and_then(|v| v.get("xyChart"));
        let selected_palette = variables
            .and_then(|v| v.get("plotColorPalette"))
            .and_then(Value::as_str)
            .unwrap_or(palette);
        let mut available: Vec<_> = selected_palette
            .split(',')
            .filter_map(safe_css_value)
            .collect();
        if available.is_empty() {
            available = palette.split(',').collect();
        }
        Self {
            variables,
            background,
            text,
            palette: available,
            font: global
                .and_then(|v| v.get("fontFamily"))
                .and_then(Value::as_str)
                .unwrap_or(font),
        }
    }

    fn color(&self, key: &str, fallback: &'static str) -> &'a str {
        self.variables
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(fallback)
    }
}
